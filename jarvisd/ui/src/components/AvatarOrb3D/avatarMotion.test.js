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
import { MIXAMO_TO_VRM, stripMixamoPrefix } from "./mixamoVrm.js";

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
