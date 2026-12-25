import assert from "node:assert/strict";
import test from "node:test";
import {
  computeActionWindow,
  computeAudioLipSync,
  createPresenceReflex,
  createQuatDamper,
} from "./avatarMotion.js";
import {
  applyMixamoToVrm,
  smoothWeight,
} from "./mixamoVrm.js";

class MockQuat {
  constructor(x = 0, y = 0, z = 0, w = 1) {
    this.x = x;
    this.y = y;
    this.z = z;
    this.w = w;
  }
  copy(q) {
    this.x = q.x;
    this.y = q.y;
    this.z = q.z;
    this.w = q.w;
    return this;
  }
  set(x, y, z, w) {
    this.x = x;
    this.y = y;
    this.z = z;
    this.w = w;
    return this;
  }
  multiply(q) {
    const ax = this.x, ay = this.y, az = this.z, aw = this.w;
    const bx = q.x, by = q.y, bz = q.z, bw = q.w;
    this.x = aw * bx + ax * bw + ay * bz - az * by;
    this.y = aw * by - ax * bz + ay * bw + az * bx;
    this.z = aw * bz + ax * by - ay * bx + az * bw;
    this.w = aw * bw - ax * bx - ay * by - az * bz;
    return this;
  }
  slerp(qb, t) {
    if (t <= 0) return this;
    if (t >= 1) return this.copy(qb);
    let bx = qb.x, by = qb.y, bz = qb.z, bw = qb.w;
    let cosHalf = this.w * bw + this.x * bx + this.y * by + this.z * bz;
    if (cosHalf < 0) {
      bx = -bx; by = -by; bz = -bz; bw = -bw; cosHalf = -cosHalf;
    }
    if (cosHalf >= 1) return this;
    const sinHalf = Math.sqrt(Math.max(0, 1 - cosHalf * cosHalf));
    if (sinHalf < 0.001) {
      this.x = this.x * 0.5 + bx * 0.5;
      this.y = this.y * 0.5 + by * 0.5;
      this.z = this.z * 0.5 + bz * 0.5;
      this.w = this.w * 0.5 + bw * 0.5;
      return this;
    }
    const half = Math.atan2(sinHalf, cosHalf);
    const ra = Math.sin((1 - t) * half) / sinHalf;
    const rb = Math.sin(t * half) / sinHalf;
    this.x = this.x * ra + bx * rb;
    this.y = this.y * ra + by * rb;
    this.z = this.z * ra + bz * rb;
    this.w = this.w * ra + bw * rb;
    return this;
  }
}

test("createPresenceReflex fires instant micro-impulses and decays smoothly", () => {
  const reflex = createPresenceReflex();
  const r0 = reflex.update("idle", 0.016);
  assert.equal(r0.chestPitch, 0);
  assert.equal(r0.headRoll, 0);

  const rListen = reflex.update("listening", 0.016);
  assert.ok(rListen.chestPitch > 0.05, "listening should perk chest up immediately");
  assert.ok(rListen.surprisedBoost > 0.18, "listening should raise brows briefly");
  assert.ok(rListen.turnSpeedBoost > 1.8, "listening should boost turn speed");

  const rListenDecay = reflex.update("listening", 0.5);
  assert.ok(rListenDecay.chestPitch < rListen.chestPitch, "listening impulse should decay");

  const rThink = reflex.update("thinking", 0.016);
  assert.ok(rThink.headRoll > 0.05, "thinking should tilt head");
  assert.ok(rThink.headPitch < -0.02, "thinking should glance slightly up");

  const rSpeak = reflex.update("speaking", 0.016);
  assert.ok(rSpeak.spinePitch > 0.03, "speaking should add forward lean");
});

test("createQuatDamper smooths abrupt jumps and sync preserves exact exit pose", () => {
  const damper = createQuatDamper(14);
  const out = new MockQuat();
  damper.step("rUpperArm", { x: 0, y: 0, z: 0, w: 1 }, 0.016, out);
  assert.ok(Math.abs(out.w - 1) < 1e-6);

  // 90-degree abrupt target jump around Z axis
  const target90 = { x: 0, y: 0, z: Math.SQRT1_2, w: Math.SQRT1_2 };
  damper.step("rUpperArm", target90, 0.016, out);
  assert.ok(out.z > 0.05 && out.z < 0.30, `expected bounded step, got z=${out.z}`);

  // sync() jumps internal state to Mixamo exit pose so next frame starts with zero snap
  const mixamoExit = { x: 0.5, y: 0.5, z: 0.5, w: 0.5 };
  damper.sync("rUpperArm", mixamoExit);
  damper.step("rUpperArm", mixamoExit, 0.016, out);
  assert.ok(Math.abs(out.x - 0.5) < 1e-6);
  assert.ok(Math.abs(out.w - 0.5) < 1e-6);
});

test("computeAudioLipSync closes mouth during live pauses and scales during speech", () => {
  const sample = { aa: 0.8, ih: 0.2, ou: 0.1, ee: 0.0, oh: 0.3 };
  const silent = computeAudioLipSync(sample, 0.0, true, 1.0);
  assert.equal(silent.aa, 0);
  assert.equal(silent.ih, 0);
  assert.equal(silent.oh, 0);

  const quiet = computeAudioLipSync(sample, 0.2, true, 1.0);
  const loud = computeAudioLipSync(sample, 0.8, true, 1.0);
  assert.ok(loud.aa > quiet.aa, "louder speaker RMS should open mouth wider");
  assert.ok(loud.aa <= 1 && quiet.aa >= 0);

  // Without live audio, still produces non-zero text-driven viseme values
  const fallback = computeAudioLipSync(sample, 0.0, false, 1.0);
  assert.ok(fallback.aa > 0.5);
});

test("smoothWeight and applyMixamoToVrm crossfade loop seam smoothly", () => {
  assert.equal(smoothWeight(-0.5), 0);
  assert.equal(smoothWeight(0.5), 0.5);
  assert.equal(smoothWeight(1.5), 1);
  assert.ok(smoothWeight(0.25) < 0.25, "smoothstep eases in");
  assert.ok(smoothWeight(0.75) > 0.75, "smoothstep eases out");

  // Build a mock Mixamo clip where t=0..0.2 has hips.y=100 and t=1.7..2.0 has hips.y=140
  const mixHips = { quaternion: new MockQuat(), position: { y: 100 } };
  const vrmHips = { quaternion: new MockQuat(), position: { y: 1.0 } };
  const action = { time: 0 };
  const clipState = {
    duration: 2.0,
    action,
    mixer: {
      update() {
        mixHips.position.y = action.time > 1.0 ? 140 : 100;
      },
    },
    bones: new Map([["Hips", mixHips]]),
    restData: new Map([["Hips", { parentRestWorld: new MockQuat(), restRotInv: new MockQuat() }]]),
    mixHipsRestY: 100,
  };
  const vrm = {
    meta: { metaVersion: "1" },
    humanoid: { getNormalizedBoneNode: (name) => (name === "hips" ? vrmHips : null) },
  };
  const mockTHREE = { Quaternion: MockQuat };

  const endFrame = applyMixamoToVrm(clipState, vrm, 1.99, 1.0, mockTHREE, 1.0);
  const wrapFrame = applyMixamoToVrm(clipState, vrm, 2.01, 1.0, mockTHREE, 1.0);
  assert.ok(Math.abs(endFrame.hipsDeltaY - 0.4) < 0.02);
  // Right after wrap, loop crossfade keeps hipsDeltaY near the tail (~0.4) instead of snapping to 0!
  assert.ok(wrapFrame.hipsDeltaY > 0.35, `expected smooth loop wrap near 0.4, got ${wrapFrame.hipsDeltaY}`);
});

test("computeActionWindow extends sustained actions while speaking and respects ceiling", () => {
  const maxUntilMs = 30000;
  // Sustained dance extends smoothly while speaking
  const ext = computeActionWindow({ action: "dance", nowMs: 5000, activeUntilMs: 5200, maxUntilMs, orbState: "speaking" });
  assert.equal(ext, 6150);
  // Stops extending once speaking ends
  const idle = computeActionWindow({ action: "dance", nowMs: 5000, activeUntilMs: 5200, maxUntilMs, orbState: "listening" });
  assert.equal(idle, 5200);
  // Respects 30s ceiling
  const capped = computeActionWindow({ action: "fight", nowMs: 29800, activeUntilMs: 29900, maxUntilMs, orbState: "speaking" });
  assert.equal(capped, 30000);
  // Impulse jump is NOT extended forever
  const jump = computeActionWindow({ action: "jump", nowMs: 5000, activeUntilMs: 5200, maxUntilMs, orbState: "speaking" });
  assert.equal(jump, 5200);
});

import { buildCuratedAnimMap, pickNextClip } from "./clipCatalog.js";

test("buildCuratedAnimMap curates fight, jump (no Backflip), and wave (no dance)", () => {
  const map = buildCuratedAnimMap({
    by_tag: {
      jump: ["Backflip.fbx", "Joyful_Jump.fbx"],
      wave: ["Wave_Hip_Hop_Dance.fbx", "Waving.fbx"],
      fight: ["Combo_Punch.fbx", "Boxing.fbx"],
    },
    items: [
      { name: "Backflip.fbx" },
      { name: "Joyful_Jump.fbx" },
      { name: "Big_Jump.fbx" },
      { name: "Wave_Hip_Hop_Dance.fbx" },
      { name: "Waving.fbx" },
      { name: "Standing_Greeting.fbx" },
      { name: "Combo_Punch.fbx" },
      { name: "Boxing.fbx" },
    ],
  });
  assert.deepEqual(map.jump, ["Joyful_Jump.fbx", "Big_Jump.fbx"]);
  assert.ok(!map.jump.includes("Backflip.fbx"));
  assert.deepEqual(map.wave, ["Waving.fbx", "Standing_Greeting.fbx"]);
  assert.ok(!map.wave.includes("Wave_Hip_Hop_Dance.fbx"));
  assert.equal(map.fight[0], "Combo_Punch.fbx");
});

test("pickNextClip rotates away from last clip and suggests uncached preload", () => {
  const cache = new Map([["Combo_Punch.fbx", {}], ["Boxing.fbx", {}]]);
  const res = pickNextClip(
    "fight",
    ["Combo_Punch.fbx", "Boxing.fbx", "Capoeira.fbx"],
    cache,
    { fight: "Combo_Punch.fbx" },
  );
  assert.equal(res.picked, "Boxing.fbx");
  assert.equal(res.nextPreload, "Capoeira.fbx");
});
