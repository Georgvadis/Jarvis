// Browser-side Mixamo FBX -> VRM normalized humanoid bone retargeter.
// Adapted from /srv/storage-1/projects/poser/src/three/library/mixamoLoader.ts.
// Pure helpers have zero DOM/Three imports so they stay unit-testable in Node.

export const MIXAMO_TO_VRM = {
  Hips: "hips",
  Spine: "spine",
  Spine1: "chest",
  Spine2: "upperChest",
  Neck: "neck",
  Head: "head",
  LeftShoulder: "leftShoulder",
  LeftArm: "leftUpperArm",
  LeftForeArm: "leftLowerArm",
  LeftHand: "leftHand",
  RightShoulder: "rightShoulder",
  RightArm: "rightUpperArm",
  RightForeArm: "rightLowerArm",
  RightHand: "rightHand",
  LeftUpLeg: "leftUpperLeg",
  LeftLeg: "leftLowerLeg",
  LeftFoot: "leftFoot",
  LeftToeBase: "leftToes",
  RightUpLeg: "rightUpperLeg",
  RightLeg: "rightLowerLeg",
  RightFoot: "rightFoot",
  RightToeBase: "rightToes",
  LeftHandThumb1: "leftThumbMetacarpal",
  LeftHandThumb2: "leftThumbProximal",
  LeftHandThumb3: "leftThumbDistal",
  LeftHandIndex1: "leftIndexProximal",
  LeftHandIndex2: "leftIndexIntermediate",
  LeftHandIndex3: "leftIndexDistal",
  LeftHandMiddle1: "leftMiddleProximal",
  LeftHandMiddle2: "leftMiddleIntermediate",
  LeftHandMiddle3: "leftMiddleDistal",
  LeftHandRing1: "leftRingProximal",
  LeftHandRing2: "leftRingIntermediate",
  LeftHandRing3: "leftRingDistal",
  LeftHandPinky1: "leftLittleProximal",
  LeftHandPinky2: "leftLittleIntermediate",
  LeftHandPinky3: "leftLittleDistal",
  RightHandThumb1: "rightThumbMetacarpal",
  RightHandThumb2: "rightThumbProximal",
  RightHandThumb3: "rightThumbDistal",
  RightHandIndex1: "rightIndexProximal",
  RightHandIndex2: "rightIndexIntermediate",
  RightHandIndex3: "rightIndexDistal",
  RightHandMiddle1: "rightMiddleProximal",
  RightHandMiddle2: "rightMiddleIntermediate",
  RightHandMiddle3: "rightMiddleDistal",
  RightHandRing1: "rightRingProximal",
  RightHandRing2: "rightRingIntermediate",
  RightHandRing3: "rightRingDistal",
  RightHandPinky1: "rightLittleProximal",
  RightHandPinky2: "rightLittleIntermediate",
  RightHandPinky3: "rightLittleDistal",
};

export function stripMixamoPrefix(name) {
  return String(name || "").replace(/^mixamorig\d*:?/i, "").replace(/^_+/, "");
}

/**
 * Parse a Mixamo .fbx ArrayBuffer into a reusable retargeting handle.
 * @param {ArrayBuffer} buffer
 * @param {any} THREE
 * @param {any} FBXLoader
 */
export async function loadMixamoClip(buffer, THREE, FBXLoader) {
  const loader = new FBXLoader();
  const scene = loader.parse(buffer, "");
  const clip = scene.animations?.[0] || null;
  if (!clip) {
    throw new Error("FBX не содержит анимации");
  }

  const bones = new Map();
  scene.updateMatrixWorld(true);
  scene.traverse((obj) => {
    if (!obj?.isBone) return;
    const norm = stripMixamoPrefix(obj.name);
    if (!bones.has(norm)) bones.set(norm, obj);
  });

  // Snapshot rest world rotations BEFORE evaluating the animation
  const restWorld = new Map();
  for (const [key, bone] of bones) {
    restWorld.set(key, bone.getWorldQuaternion(new THREE.Quaternion()));
  }

  const mixer = new THREE.AnimationMixer(scene);
  const action = mixer.clipAction(clip);
  action.play();

  const dispose = () => {
    mixer.stopAllAction();
    scene.traverse((obj) => {
      if (obj.geometry?.dispose) obj.geometry.dispose();
      const mats = Array.isArray(obj.material) ? obj.material : obj.material ? [obj.material] : [];
      for (const m of mats) m?.dispose?.();
    });
  };

  return {
    scene,
    mixer,
    action,
    duration: Math.max(0.1, Number(clip.duration) || 1),
    bones,
    restWorld,
    dispose,
  };
}

/**
 * Evaluate a loaded Mixamo clip at timeSec and slerp onto VRM normalized bones.
 * @param {any} clipState
 * @param {any} vrm
 * @param {number} timeSec
 * @param {number} weight
 * @param {any} THREE
 */
export function applyMixamoToVrm(clipState, vrm, timeSec, weight, THREE) {
  if (!clipState || !vrm?.humanoid || weight <= 0.001) return;
  const clampedW = Math.max(0, Math.min(1, weight));
  clipState.action.time = ((timeSec % clipState.duration) + clipState.duration) % clipState.duration;
  clipState.mixer.update(0);
  clipState.scene.updateMatrixWorld(true);

  vrm.scene.updateMatrixWorld(true);
  const rootInv = vrm.scene.getWorldQuaternion(new THREE.Quaternion()).invert();
  const mixCur = new THREE.Quaternion();
  const delta = new THREE.Quaternion();
  const parentWorld = new THREE.Quaternion();
  const parentInRoot = new THREE.Quaternion();
  const targetLocal = new THREE.Quaternion();

  for (const [mixKey, vrmBoneName] of Object.entries(MIXAMO_TO_VRM)) {
    const mixBone = clipState.bones.get(mixKey);
    const mixRest = clipState.restWorld.get(mixKey);
    const vrmBone = vrm.humanoid.getNormalizedBoneNode?.(vrmBoneName);
    if (!mixBone || !mixRest || !vrmBone || !vrmBone.parent) continue;

    mixBone.getWorldQuaternion(mixCur);
    delta.copy(mixCur).multiply(mixRest.clone().invert());

    vrmBone.parent.updateMatrixWorld(true);
    vrmBone.parent.getWorldQuaternion(parentWorld);
    parentInRoot.copy(rootInv).multiply(parentWorld);
    targetLocal.copy(parentInRoot).invert().multiply(delta);

    vrmBone.quaternion.slerp(targetLocal, clampedW);
  }
}
