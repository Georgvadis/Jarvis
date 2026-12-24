import test from "node:test";
import assert from "node:assert/strict";
import {
  FINGER_RELAX_CURVES,
  buildSpeechTrack,
  sampleSpeechTrack,
  computeStrideFreq,
  computeContrapposto,
  createSaccadeController,
} from "./avatarMotion.js";
import { MIXAMO_TO_VRM, retargetMixamoQuaternion, stripMixamoPrefix } from "./mixamoVrm.js";

test("buildSpeechTrack maps Russian/Latin vowels and detects punctuation mood", () => {
  const q = buildSpeechTrack("Привет, как дела?");
  assert.equal(q.question, true);
  assert.equal(q.excited, false);
  assert.equal(q.ellipsis, false);
  assert.ok(q.frames.length > 8);
  assert.ok(q.totalDur > 0.5);

  const sample = sampleSpeechTrack(q, 0.25);
  assert.ok(sample.headTilt > 0);
  assert.ok(sample.browRaise > 0);

  const ex = buildSpeechTrack("Ура! Получилось!");
  assert.equal(ex.excited, true);
  const el = buildSpeechTrack("Подожди… думаю...");
  assert.equal(el.ellipsis, true);
});

test("computeStrideFreq scales linearly with horizontal velocity", () => {
  assert.equal(computeStrideFreq(0), 0);
  const slow = computeStrideFreq(0.35);
  const fast = computeStrideFreq(0.70);
  assert.ok(slow > 0);
  assert.ok(Math.abs(fast - slow * 2) < 1e-6);
});

test("computeContrapposto produces balanced idle sway and calm night mode", () => {
  const day = computeContrapposto(1.2, 0, false, false);
  const walking = computeContrapposto(1.2, 1, false, false);
  const music = computeContrapposto(0.4, 0, true, false);
  assert.ok(Math.abs(day.hipRoll) > 0);
  assert.equal(walking.hipRoll, 0);
  assert.ok(Math.abs(day.armSwayZ) > 0);
  assert.equal(walking.armSwayZ, 0);
  assert.ok(day.kneeL > 0 || day.kneeR > 0);
  assert.equal(walking.kneeL, 0);
  assert.equal(walking.kneeR, 0);
  assert.ok(Math.sign(day.spineRoll) === -Math.sign(day.hipRoll) || day.hipRoll === 0);
  assert.ok(Math.abs(music.headBob) > 0);
});

test("createSaccadeController reacts to glanceDir and lags head behind eyes", () => {
  const ctrl = createSaccadeController();
  const r1 = ctrl.update(100, 0.016, { glanceDir: 1 });
  assert.ok(r1.eyeX > 0);
  assert.ok(Math.abs(r1.headYaw) < Math.abs(r1.eyeX));
  const reduced = ctrl.update(200, 0.016, { glanceDir: -1, reduceMotion: true });
  assert.equal(reduced.eyeX, 0);
  assert.equal(reduced.blink, 0);
});

test("FINGER_RELAX_CURVES curl monotonically from index to pinky", () => {
  assert.equal(FINGER_RELAX_CURVES.length, 4);
  for (let i = 1; i < FINGER_RELAX_CURVES.length; i += 1) {
    assert.ok(FINGER_RELAX_CURVES[i].proximal > FINGER_RELAX_CURVES[i - 1].proximal);
  }
});

test("mixamoVrm strips Mixamo prefixes and maps full humanoid skeleton", () => {
  assert.equal(stripMixamoPrefix("mixamorig:LeftArm"), "LeftArm");
  assert.equal(stripMixamoPrefix("mixamorig1:Hips"), "Hips");
  assert.equal(stripMixamoPrefix("mixamorigRightForeArm"), "RightForeArm");
  assert.equal(MIXAMO_TO_VRM.Hips, "hips");
  assert.equal(MIXAMO_TO_VRM.LeftArm, "leftUpperArm");
  assert.equal(MIXAMO_TO_VRM.RightHandIndex1, "rightIndexProximal");
  assert.ok(Object.keys(MIXAMO_TO_VRM).length >= 50);
});

test("retargetMixamoQuaternion maps rest to identity and flips X/Z for VRM0", () => {
  const mkQ = (x = 0, y = 0, z = 0, w = 1) => ({
    x, y, z, w,
    copy(q) { this.x = q.x; this.y = q.y; this.z = q.z; this.w = q.w; return this; },
    set(nx, ny, nz, nw) { this.x = nx; this.y = ny; this.z = nz; this.w = nw; return this; },
    multiply(b) {
      const ax = this.x, ay = this.y, az = this.z, aw = this.w;
      const bx = b.x, by = b.y, bz = b.z, bw = b.w;
      this.x = ax * bw + aw * bx + ay * bz - az * by;
      this.y = ay * bw + aw * by + az * bx - ax * bz;
      this.z = az * bw + aw * bz + ax * by - ay * bx;
      this.w = aw * bw - ax * bx - ay * by - az * bz;
      return this;
    },
  });

  // Identity rest -> identity output for both VRM1 and VRM0
  const id1 = retargetMixamoQuaternion(mkQ(), mkQ(), mkQ(), false, mkQ());
  const id0 = retargetMixamoQuaternion(mkQ(), mkQ(), mkQ(), true, mkQ());
  assert.deepEqual([id1.x, id1.y, id1.z, id1.w], [0, 0, 0, 1]);
  assert.deepEqual([id0.x, id0.y, id0.z, id0.w], [-0, 0, -0, 1]);

  // Non-identity rotation -> VRM0 negates X and Z while preserving Y and W
  const r1 = retargetMixamoQuaternion(mkQ(), mkQ(0.2, 0.3, 0.4, 0.8), mkQ(), false, mkQ());
  const r0 = retargetMixamoQuaternion(mkQ(), mkQ(0.2, 0.3, 0.4, 0.8), mkQ(), true, mkQ());
  assert.equal(r0.x, -r1.x);
  assert.equal(r0.y, r1.y);
  assert.equal(r0.z, -r1.z);
  assert.equal(r0.w, r1.w);
});
