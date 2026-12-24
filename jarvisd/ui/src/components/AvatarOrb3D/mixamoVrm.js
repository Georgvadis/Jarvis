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

  // Snapshot rest world rotations & parent rest world rotations BEFORE evaluating the animation
  const restData = new Map();
  for (const [key, bone] of bones) {
    const restRotInv = bone.getWorldQuaternion(new THREE.Quaternion()).invert();
    const parentRestWorld = bone.parent
      ? bone.parent.getWorldQuaternion(new THREE.Quaternion())
      : new THREE.Quaternion();
    restData.set(key, { restRotInv, parentRestWorld });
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

  const mixHipsRestY = bones.get("Hips")?.position?.y || 100;
  let mappedCount = 0;
  for (const mixKey of Object.keys(MIXAMO_TO_VRM)) {
    if (bones.has(mixKey)) mappedCount += 1;
  }

  return {
    scene,
    mixer,
    action,
    duration: Math.max(0.1, Number(clip.duration) || 1),
    bones,
    restData,
    mixHipsRestY,
    mappedCount,
    dispose,
  };
}

/**
 * Official Pixiv Mixamo -> VRM normalized bone quaternion formula.
 * @param {any} parentRestWorld
 * @param {any} mixLocalQuat
 * @param {any} restRotInv
 * @param {boolean} isVrm0
 * @param {any} outQuat
 */
export function retargetMixamoQuaternion(parentRestWorld, mixLocalQuat, restRotInv, isVrm0, outQuat) {
  outQuat.copy(parentRestWorld).multiply(mixLocalQuat).multiply(restRotInv);
  if (isVrm0) {
    outQuat.set(-outQuat.x, outQuat.y, -outQuat.z, outQuat.w);
  }
  return outQuat;
}

/**
 * Evaluate a loaded Mixamo clip at timeSec and slerp onto VRM normalized bones,
 * including scaled vertical hips motion for squats, jumps, and sitting.
 * @param {any} clipState
 * @param {any} vrm
 * @param {number} timeSec
 * @param {number} weight
 * @param {any} THREE
 * @param {number} [baseVrmHipsY]
 */
export function applyMixamoToVrm(clipState, vrm, timeSec, weight, THREE, baseVrmHipsY) {
  if (!clipState || !vrm?.humanoid || weight <= 0.001) return;
  const clampedW = Math.max(0, Math.min(1, weight));
  const isVrm0 = vrm?.meta?.metaVersion === "0";
  clipState.action.time = ((timeSec % clipState.duration) + clipState.duration) % clipState.duration;
  clipState.mixer.update(0);

  const targetLocal = new THREE.Quaternion();

  for (const [mixKey, vrmBoneName] of Object.entries(MIXAMO_TO_VRM)) {
    const mixBone = clipState.bones.get(mixKey);
    const rest = clipState.restData.get(mixKey);
    const vrmBone = vrm.humanoid.getNormalizedBoneNode?.(vrmBoneName);
    if (!mixBone || !rest || !vrmBone) continue;

    retargetMixamoQuaternion(rest.parentRestWorld, mixBone.quaternion, rest.restRotInv, isVrm0, targetLocal);
    vrmBone.quaternion.slerp(targetLocal, clampedW);
  }

  const mixHips = clipState.bones.get("Hips");
  const vrmHips = vrm.humanoid.getNormalizedBoneNode?.("hips");
  let hipsDeltaY = 0;
  if (mixHips && vrmHips && clipState.mixHipsRestY > 0.01) {
    const refY = Number(baseVrmHipsY) > 0.1 ? Number(baseVrmHipsY) : 0.9;
    const hipsScale = refY / clipState.mixHipsRestY;
    const rawDeltaY = (mixHips.position.y - clipState.mixHipsRestY) * hipsScale;
    hipsDeltaY = Math.max(-0.65, Math.min(0.85, rawDeltaY));
    vrmHips.position.y = refY + hipsDeltaY * clampedW;
  }
  return { hipsDeltaY };
}
