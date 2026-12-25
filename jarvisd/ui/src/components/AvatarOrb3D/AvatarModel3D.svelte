<script>
  import { onMount } from "svelte";
  import { loadAvatar3DBuffer, loadVrmaBuffers } from "#helpers/avatar3d.js";
  import { applyMixamoToVrm, loadMixamoClip } from "./mixamoVrm.js";
  import {
    FINGER_RELAX_CURVES,
    SUSTAINED_ACTIONS,
    THUMB_RELAX,
    buildSpeechTrack,
    computeActionWindow,
    computeAudioLipSync,
    computeContrapposto,
    computeStrideFreq,
    createPresenceReflex,
    createQuatDamper,
    createSaccadeController,
    sampleSpeechTrack,
  } from "./avatarMotion.js";

  /** @type {{ profile?: any, orbState?: string, size?: number, meta?: any, roam?: boolean, fullStage?: boolean, roamBounds?: { min: number, max: number }, avatarAction?: any, speechText?: string, mouthLevel?: number, speakerEmotion?: string, musicPlaying?: boolean, promptFocused?: boolean, isNight?: boolean, glanceDir?: number, onclick?: (() => void) | null, onstageclick?: ((event: MouseEvent) => void) | null, oncontextmenu?: ((event: MouseEvent) => void) | null, onheadpos?: ((x: number, y: number) => void) | null, title?: string, onerror?: ((err: any) => void) | null }} */
  let {
    profile = null,
    orbState = "idle",
    size = 248,
    meta = null,
    roam = true,
    fullStage = false,
    roamBounds = { min: -1, max: 1 },
    avatarAction = null,
    speechText = "",
    mouthLevel = 0,
    speakerEmotion = "",
    musicPlaying = false,
    promptFocused = false,
    isNight = false,
    glanceDir = 0,
    onclick = null,
    onstageclick = null,
    oncontextmenu = null,
    onheadpos = null,
    title = "",
    onerror = null,
  } = $props();

  const COLOR_HEX = {
    1: 0xd99b70,
    2: 0x94d6b0,
    3: 0xe2b86d,
    4: 0xeb9e96,
    5: 0x9cc4f2,
    6: 0xc0aeec,
  };

  let canvas = $state();
  let loading = $state(true);
  let stateRef = "idle";
  let frameRef = "waist";
  let toonRef = true;
  let accentHex = 0xd99b70;
  let fullStageRef = false;
  let boundsRef = { min: -1, max: 1 };
  let musicRef = false;
  let promptRef = false;
  let nightRef = false;
  let glanceRef = 0;
  let mouthRef = 0;
  let speakerEmoRef = "";
  let hasLiveMouth = false;
  let speechTrack = null;
  let speechStartMs = 0;
  let lastSpeechText = "";
  let applyFramingFn = null;
  let applyRimFn = null;
  let triggerGestureFn = null;
  let lastActionId = 0;
  let hasInitAction = false;
  let pendingAction = null;

  $effect(() => {
    stateRef = orbState || "idle";
    if (stateRef !== "speaking") hasLiveMouth = false;
  });

  $effect(() => {
    mouthRef = Math.max(0, Math.min(1, Number(mouthLevel) || 0));
    if (stateRef === "speaking" && mouthRef > 0.02) hasLiveMouth = true;
    speakerEmoRef = String(speakerEmotion || "").trim().toLowerCase();
  });

  $effect(() => {
    musicRef = Boolean(musicPlaying);
    promptRef = Boolean(promptFocused);
    nightRef = Boolean(isNight);
    glanceRef = Number(glanceDir) || 0;
  });

  $effect(() => {
    const nextText = String(speechText || "").trim();
    if (nextText !== lastSpeechText) {
      lastSpeechText = nextText;
      speechTrack = nextText ? buildSpeechTrack(nextText) : null;
      speechStartMs = performance.now();
    }
  });

  $effect(() => {
    fullStageRef = Boolean(fullStage);
    boundsRef = roamBounds || { min: -1, max: 1 };
  });

  $effect(() => {
    const act = avatarAction;
    if (!hasInitAction) {
      hasInitAction = true;
      lastActionId = act?.id || 0;
      return;
    }
    if (!act || !act.id || act.id === lastActionId) return;
    lastActionId = act.id;
    if (triggerGestureFn) {
      triggerGestureFn(act.action || "", act.emotion || "");
    } else {
      pendingAction = { action: act.action || "", emotion: act.emotion || "" };
    }
  });

  $effect(() => {
    const nextFrame = meta?.frame || "waist";
    const nextToon = meta?.toon !== false;
    frameRef = nextFrame;
    toonRef = nextToon;
    if (applyFramingFn) applyFramingFn(nextFrame);
  });

  $effect(() => {
    accentHex = COLOR_HEX[Number(profile?.color || 1)] || COLOR_HEX[1];
    if (applyRimFn) applyRimFn(accentHex);
  });

  // Pointer orbit + gaze state
  let pointerX = 0;
  let pointerY = 0;
  let pointerInside = false;
  let dragging = false;
  let movedDist = 0;
  let dragStartX = 0;
  let dragStartY = 0;
  let dragYawBase = 0;
  let dragPitchBase = 0;
  let userYaw = 0;
  let userPitch = 0;
  let userZoom = 1;
  let lastInteractAt = 0;
  let greetUntil = 0;

  function onPointerDown(event) {
    if (event.button === 2) return;
    dragging = true;
    movedDist = 0;
    lastInteractAt = performance.now();
    dragStartX = event.clientX;
    dragStartY = event.clientY;
    dragYawBase = userYaw;
    dragPitchBase = userPitch;
    try { event.currentTarget.setPointerCapture(event.pointerId); } catch {}
  }

  function onPointerMove(event) {
    const rect = event.currentTarget.getBoundingClientRect();
    pointerX = ((event.clientX - rect.left) / Math.max(rect.width, 1)) * 2 - 1;
    pointerY = ((event.clientY - rect.top) / Math.max(rect.height, 1)) * 2 - 1;
    pointerInside = true;
    if (dragging) {
      lastInteractAt = performance.now();
      const dx = event.clientX - dragStartX;
      const dy = event.clientY - dragStartY;
      movedDist = Math.hypot(dx, dy);
      if (movedDist > 4) {
        userYaw = dragYawBase + dx * 0.012;
        userPitch = Math.max(-0.35, Math.min(0.35, dragPitchBase + dy * 0.006));
      }
    }
  }

  function onPointerUp() {
    dragging = false;
    lastInteractAt = performance.now();
  }

  function onPointerLeave() {
    pointerInside = false;
    dragging = false;
  }

  function onWheel(event) {
    if (!applyFramingFn) return;
    event.preventDefault();
    event.stopPropagation();
    lastInteractAt = performance.now();

    // Horizontal two-finger swipe on touchpad (without pinch ctrlKey) smoothly orbits character
    if (!event.ctrlKey && Math.abs(event.deltaX) > Math.abs(event.deltaY) * 1.15) {
      const dx = Math.max(-80, Math.min(80, event.deltaX));
      userYaw += dx * 0.0055;
      return;
    }

    // Proportional zoom for both mouse wheel and touchpad pinch / vertical scroll
    const unit = event.deltaMode === 1 ? 18 : event.deltaMode === 2 ? 120 : 1;
    const dy = Math.max(-120, Math.min(120, event.deltaY * unit));
    const sens = event.ctrlKey ? 0.006 : 0.0018;
    userZoom = Math.max(0.65, Math.min(1.65, userZoom * Math.exp(dy * sens)));
    applyFramingFn(frameRef);
  }

  function onClick(event) {
    if (movedDist > 6) return;
    greetUntil = performance.now() + 900;
    if (oncontextmenu) {
      onclick?.(event);
      return;
    }
    if (onstageclick) {
      onstageclick(event);
    } else {
      onclick?.();
    }
  }

  function onDoubleClick(event) {
    event.stopPropagation();
    userYaw = 0;
    userPitch = 0;
    userZoom = 1;
    if (applyFramingFn) applyFramingFn(frameRef);
  }

  onMount(() => {
    const profileId = profile?.id;
    if (!canvas || !profileId) return;

    let disposed = false;
    let raf = 0;
    let renderer = null;
    let scene = null;
    let modelRoot = null;
    let vrm = null;
    let lookTarget = null;
    let toonGradient = null;
    let resizeObs = null;
    let disposeServerClips = () => {};

    const cleanup = () => {
      disposed = true;
      cancelAnimationFrame(raf);
      applyFramingFn = null;
      applyRimFn = null;
      disposeServerClips();
      document.removeEventListener("visibilitychange", onVis);
      resizeObs?.disconnect();
      if (scene) {
        scene.traverse((obj) => {
          if (obj.geometry?.dispose) obj.geometry.dispose();
          const mats = Array.isArray(obj.material) ? obj.material : obj.material ? [obj.material] : [];
          for (const mat of mats) {
            if (mat.map?.dispose) mat.map.dispose();
            if (mat.normalMap?.dispose) mat.normalMap.dispose();
            if (mat.emissiveMap?.dispose) mat.emissiveMap.dispose();
            if (mat.gradientMap?.dispose) mat.gradientMap.dispose();
            mat.dispose?.();
          }
        });
      }
      toonGradient?.dispose?.();
      renderer?.dispose?.();
    };

    const onVis = () => {
      if (!document.hidden && !disposed && renderer) {
        lastTs = performance.now();
        cancelAnimationFrame(raf);
        raf = requestAnimationFrame(renderLoop);
      }
    };

    let lastTs = performance.now();
    let elapsed = 0;
    let nextBlinkAt = performance.now() + 2600;
    let renderLoop = () => {};

    (async () => {
      try {
        loading = true;
        const [THREE, { GLTFLoader }, vrmMod, buffer] = await Promise.all([
          import("three"),
          import("three/examples/jsm/loaders/GLTFLoader.js"),
          import("@pixiv/three-vrm"),
          loadAvatar3DBuffer(profileId, meta?.url || ""),
        ]);

        if (disposed) return;
        if (!buffer) throw new Error("Файл 3D-модели не найден");

        const { VRMLoaderPlugin, VRMUtils } = vrmMod;

        const initRect = canvas.getBoundingClientRect();
        const initW = Math.max(180, Math.round(initRect.width || size));
        const initH = Math.max(180, Math.round(initRect.height || size));

        renderer = new THREE.WebGLRenderer({
          canvas,
          alpha: true,
          antialias: true,
          powerPreference: "high-performance",
        });
        renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 1.75));
        renderer.setSize(initW, initH, false);
        renderer.outputColorSpace = THREE.SRGBColorSpace;
        renderer.toneMapping = THREE.NoToneMapping;

        scene = new THREE.Scene();

        // Narrow anime portrait FOV (28°) avoids wide-angle distortion on faces
        const camera = new THREE.PerspectiveCamera(28, initW / initH, 0.1, 20);

        const hemi = new THREE.HemisphereLight(0xfffaf2, 0x2f2824, 1.15);
        scene.add(hemi);

        const keyLight = new THREE.DirectionalLight(0xfff6ea, 1.05);
        keyLight.position.set(1.2, 2.2, 2.5);
        scene.add(keyLight);

        const rimLight = new THREE.DirectionalLight(accentHex, 1.35);
        rimLight.position.set(-1.6, 1.6, -2.0);
        scene.add(rimLight);
        applyRimFn = (hex) => { rimLight.color.setHex(hex); };

        lookTarget = new THREE.Object3D();
        lookTarget.position.set(0, 1.4, 2.0);
        scene.add(lookTarget);

        const loader = new GLTFLoader();
        loader.register((parser) => new VRMLoaderPlugin(parser));

        const gltf = await new Promise((resolve, reject) => {
          loader.parse(buffer, "", resolve, reject);
        });

        if (disposed) return;

        let baseYaw = 0;
        vrm = gltf.userData?.vrm || null;
        if (vrm) {
          VRMUtils.removeUnnecessaryVertices?.(gltf.scene);
          VRMUtils.removeUnnecessaryJoints?.(gltf.scene);
          if (vrm.meta?.metaVersion === "0") {
            VRMUtils.rotateVRM0(vrm);
            baseYaw = Math.PI;
          }
          modelRoot = vrm.scene;
          modelRoot.rotation.y = baseYaw;
          if (vrm.lookAt) vrm.lookAt.target = lookTarget;

          // Relax arms & fingers out of stiff A/T-pose into a natural standing stance
          // (@pixiv/three-vrm normalized humanoid bones are already VRM1-oriented)
          const lUpper = vrm.humanoid?.getNormalizedBoneNode?.("leftUpperArm");
          const rUpper = vrm.humanoid?.getNormalizedBoneNode?.("rightUpperArm");
          const lLower = vrm.humanoid?.getNormalizedBoneNode?.("leftLowerArm");
          const rLower = vrm.humanoid?.getNormalizedBoneNode?.("rightLowerArm");
          if (lUpper) lUpper.rotation.z = 1.40;
          if (rUpper) rUpper.rotation.z = -1.40;
          if (lLower) { lLower.rotation.z = 0.08; lLower.rotation.y = -0.22; }
          if (rLower) { rLower.rotation.z = -0.08; rLower.rotation.y = 0.22; }
          const fingers = ["Index", "Middle", "Ring", "Little"];
          for (const f of fingers) {
            const lf = vrm.humanoid?.getNormalizedBoneNode?.(`left${f}Proximal`);
            const rf = vrm.humanoid?.getNormalizedBoneNode?.(`right${f}Proximal`);
            if (lf) lf.rotation.z = 0.24;
            if (rf) rf.rotation.z = -0.24;
          }
        } else {
          modelRoot = gltf.scene;
          if (toonRef) {
            const ramp = new Uint8Array([118, 196, 255]);
            toonGradient = new THREE.DataTexture(ramp, 3, 1, THREE.RedFormat);
            toonGradient.minFilter = THREE.NearestFilter;
            toonGradient.magFilter = THREE.NearestFilter;
            toonGradient.needsUpdate = true;

            modelRoot.traverse((obj) => {
              if (!obj.isMesh || !obj.material) return;
              const srcMats = Array.isArray(obj.material) ? obj.material : [obj.material];
              const mapped = srcMats.map((m) => {
                if (!m || m.isMeshToonMaterial) return m;
                const toon = new THREE.MeshToonMaterial({
                  color: m.color ? m.color.clone() : new THREE.Color(0xffffff),
                  map: m.map || null,
                  transparent: Boolean(m.transparent),
                  opacity: typeof m.opacity === "number" ? m.opacity : 1,
                  side: m.side,
                  gradientMap: toonGradient,
                });
                m.dispose?.();
                return toon;
              });
              obj.material = Array.isArray(obj.material) ? mapped : mapped[0];
            });
          }
        }

        // Disable frustum culling to avoid disappearing meshes during head animation
        modelRoot.traverse((obj) => {
          if (obj.isMesh) obj.frustumCulled = false;
        });

        scene.add(modelRoot);
        const baseModelY = modelRoot.position.y || 0;

        // Compute framing anchor (head bone for VRM, top 22% of bbox for GLB)
        const box = new THREE.Box3().setFromObject(modelRoot);
        const boxSize = new THREE.Vector3();
        const boxCenter = new THREE.Vector3();
        box.getSize(boxSize);
        box.getCenter(boxCenter);

        let anchorY = box.max.y - boxSize.y * 0.14;
        let anchorZ = boxCenter.z;
        const headNode = vrm?.humanoid?.getNormalizedBoneNode?.("head");
        if (headNode) {
          const hp = new THREE.Vector3();
          headNode.getWorldPosition(hp);
          anchorY = hp.y + 0.04;
          anchorZ = hp.z;
        }

        // Soft ground contact shadow under feet in full-stage mode
        let shadowMesh = null;
        if (fullStageRef) {
          const shCanvas = document.createElement("canvas");
          shCanvas.width = 128;
          shCanvas.height = 128;
          const shCtx = shCanvas.getContext("2d");
          if (shCtx) {
            const g = shCtx.createRadialGradient(64, 64, 6, 64, 64, 58);
            g.addColorStop(0, "rgba(0, 0, 0, 0.44)");
            g.addColorStop(0.55, "rgba(0, 0, 0, 0.16)");
            g.addColorStop(1, "rgba(0, 0, 0, 0)");
            shCtx.fillStyle = g;
            shCtx.fillRect(0, 0, 128, 128);
            const shTex = new THREE.CanvasTexture(shCanvas);
            const shGeo = new THREE.CircleGeometry(0.42, 32);
            const shMat = new THREE.MeshBasicMaterial({ map: shTex, transparent: true, depthWrite: false });
            shadowMesh = new THREE.Mesh(shGeo, shMat);
            shadowMesh.rotation.x = -Math.PI / 2;
            shadowMesh.position.set(0, box.min.y + 0.008, anchorZ);
            scene.add(shadowMesh);
          }
        }

        const boxH = Math.max(0.5, boxSize.y);
        let currentCamDist = boxH * 2.02;
        applyFramingFn = (mode) => {
          let targetY = anchorY + 0.01;
          let dist = boxH * 0.50;
          if (mode === "waist") {
            targetY = anchorY - boxH * 0.12;
            dist = boxH * 1.04;
          } else if (mode === "full") {
            targetY = boxCenter.y + boxH * (fullStageRef ? -0.03 : 0.12);
            dist = boxH * (fullStageRef ? 2.16 : 2.18);
          }
          currentCamDist = Math.max(0.60, dist * userZoom);
          camera.position.set(0, targetY + 0.02, anchorZ + currentCamDist);
          camera.lookAt(0, targetY, anchorZ);
        };
        applyFramingFn(frameRef);

        const hipsNode = vrm?.humanoid?.getNormalizedBoneNode?.("hips");
        const spineNode = vrm?.humanoid?.getNormalizedBoneNode?.("spine");
        const chestNode = vrm?.humanoid?.getNormalizedBoneNode?.("chest") || vrm?.humanoid?.getNormalizedBoneNode?.("upperChest");
        const neckNode = vrm?.humanoid?.getNormalizedBoneNode?.("neck");
        const lShoulder = vrm?.humanoid?.getNormalizedBoneNode?.("leftShoulder");
        const rShoulder = vrm?.humanoid?.getNormalizedBoneNode?.("rightShoulder");
        const lUpperArm = vrm?.humanoid?.getNormalizedBoneNode?.("leftUpperArm");
        const rUpperArm = vrm?.humanoid?.getNormalizedBoneNode?.("rightUpperArm");
        const lLowerArm = vrm?.humanoid?.getNormalizedBoneNode?.("leftLowerArm");
        const rLowerArm = vrm?.humanoid?.getNormalizedBoneNode?.("rightLowerArm");
        const lUpperLeg = vrm?.humanoid?.getNormalizedBoneNode?.("leftUpperLeg");
        const rUpperLeg = vrm?.humanoid?.getNormalizedBoneNode?.("rightUpperLeg");
        const lLowerLeg = vrm?.humanoid?.getNormalizedBoneNode?.("leftLowerLeg");
        const rLowerLeg = vrm?.humanoid?.getNormalizedBoneNode?.("rightLowerLeg");
        const lFoot = vrm?.humanoid?.getNormalizedBoneNode?.("leftFoot");
        const rFoot = vrm?.humanoid?.getNormalizedBoneNode?.("rightFoot");
        const fingerPhalanges = FINGER_RELAX_CURVES.flatMap((fc) => [
          { n: vrm?.humanoid?.getNormalizedBoneNode?.(`left${fc.name}Proximal`), s: 1, base: fc.proximal },
          { n: vrm?.humanoid?.getNormalizedBoneNode?.(`left${fc.name}Intermediate`), s: 1, base: fc.intermediate },
          { n: vrm?.humanoid?.getNormalizedBoneNode?.(`left${fc.name}Distal`), s: 1, base: fc.distal },
          { n: vrm?.humanoid?.getNormalizedBoneNode?.(`right${fc.name}Proximal`), s: -1, base: fc.proximal },
          { n: vrm?.humanoid?.getNormalizedBoneNode?.(`right${fc.name}Intermediate`), s: -1, base: fc.intermediate },
          { n: vrm?.humanoid?.getNormalizedBoneNode?.(`right${fc.name}Distal`), s: -1, base: fc.distal },
        ]).filter((x) => x.n);
        const lThumbMeta = vrm?.humanoid?.getNormalizedBoneNode?.("leftThumbMetacarpal");
        const rThumbMeta = vrm?.humanoid?.getNormalizedBoneNode?.("rightThumbMetacarpal");
        const lThumbProx = vrm?.humanoid?.getNormalizedBoneNode?.("leftThumbProximal");
        const rThumbProx = vrm?.humanoid?.getNormalizedBoneNode?.("rightThumbProximal");
        const lThumbDist = vrm?.humanoid?.getNormalizedBoneNode?.("leftThumbDistal");
        const rThumbDist = vrm?.humanoid?.getNormalizedBoneNode?.("rightThumbDistal");
        const baseHipsY = hipsNode?.position?.y || 0;
        const baseHipsX = hipsNode?.position?.x || 0;
        const saccadeCtrl = createSaccadeController();
        const reflexCtrl = createPresenceReflex();
        const quatDamper = createQuatDamper(14);
        const dampedBones = [
          ["hips", hipsNode],
          ["spine", spineNode],
          ["chest", chestNode],
          ["neck", neckNode],
          ["head", headNode],
          ["lShoulder", lShoulder],
          ["rShoulder", rShoulder],
          ["lUpperArm", lUpperArm],
          ["rUpperArm", rUpperArm],
          ["lLowerArm", lLowerArm],
          ["rLowerArm", rLowerArm],
          ["lUpperLeg", lUpperLeg],
          ["rUpperLeg", rUpperLeg],
          ["lLowerLeg", lLowerLeg],
          ["rLowerLeg", rLowerLeg],
          ["lFoot", lFoot],
          ["rFoot", rFoot],
        ].filter(([, node]) => Boolean(node));

        // Lazy load optional user-uploaded .vrma mocap clips (cached in browser IndexedDB)
        let mixer = null;
        const vrmaActions = {};
        let currentVrmaSlot = "";
        if (vrm) {
          try {
            const clipBuffers = await loadVrmaBuffers(profileId);
            const slotNames = Object.keys(clipBuffers || {});
            if (slotNames.length > 0) {
              const animMod = await import("@pixiv/three-vrm-animation");
              const { VRMAnimationLoaderPlugin, createVRMAnimationClip } = animMod;
              const vrmaLoader = new GLTFLoader();
              vrmaLoader.register((parser) => new VRMAnimationLoaderPlugin(parser));
              mixer = new THREE.AnimationMixer(vrm.scene);
              for (const slot of slotNames) {
                try {
                  const g = await new Promise((res, rej) => vrmaLoader.parse(clipBuffers[slot], "", res, rej));
                  const vrmAnim = g?.userData?.vrmAnimations?.[0];
                  if (vrmAnim) {
                    const clip = createVRMAnimationClip(vrmAnim, vrm);
                    const action = mixer.clipAction(clip);
                    if (slot === "wave") {
                      action.setLoop(THREE.LoopOnce, 1);
                      action.clampWhenFinished = true;
                    }
                    vrmaActions[slot] = action;
                  }
                } catch {
                  // skip corrupt single clip
                }
              }
            }
          } catch {
            // graceful fallback to procedural animation
          }
        }
        let approachZ = 0;

        resizeObs = new ResizeObserver(() => {
          if (disposed || !renderer) return;
          const rect = canvas.getBoundingClientRect();
          const w = Math.max(120, Math.round(rect.width || size));
          const h = Math.max(120, Math.round(rect.height || size));
          renderer.setSize(w, h, false);
          camera.aspect = w / h;
          camera.updateProjectionMatrix();
        });
        resizeObs.observe(canvas);

        const reduceMotion = window.matchMedia?.("(prefers-reduced-motion: reduce)")?.matches;
        let curHeadYaw = 0;
        let curHeadPitch = 0;
        let curMouth = 0;
        let prevState = stateRef;
        let nodUntil = 0;
        let idleGazeX = 0;
        let idleGazeY = 0;
        let nextIdleGazeAt = performance.now() + 2600;
        const exprState = { happy: 0, relaxed: 0, surprised: 0, angry: 0, sad: 0, wink: 0 };
        greetUntil = performance.now() + 900;

        // Active LLM avatar_action gesture state
        let activeAct = "";
        let activeActStart = 0;
        let activeActUntil = 0;
        let activeActMaxUntil = 0;
        let stagedForSpeech = null;
        let activeEmo = "";
        let activeEmoUntil = 0;
        let activeActToken = 0;
        let currentJumpY = 0;

        // Server-hosted animation library (jarvis-voice -> /api/avatar/animations)
        let serverAnimByTag = {};
        const serverClipCache = new Map();
        disposeServerClips = () => {
          for (const entry of serverClipCache.values()) {
            if (entry?.kind === "fbx") entry.clip?.dispose?.();
          }
          serverClipCache.clear();
        };
        let activeMixamo = null;
        let activeMixamoStart = 0;
        let activeMixamoUntil = 0;
        let activeMixamoDur = 0;

        function buildCuratedAnimMap(data) {
          const map = {};
          const rawByTag = data?.by_tag && typeof data.by_tag === "object" ? data.by_tag : {};
          for (const [k, list] of Object.entries(rawByTag)) {
            if (Array.isArray(list)) map[k] = [...list];
          }
          const items = Array.isArray(data?.items) ? data.items : [];
          const names = items.map((it) => String(it?.name || "")).filter(Boolean);
          const pickMatches = (preferred, fallbackPatterns) => {
            const out = [];
            for (const exact of preferred) {
              const found = names.find((n) => n.toLowerCase() === exact.toLowerCase());
              if (found && !out.includes(found)) out.push(found);
            }
            for (const pat of fallbackPatterns) {
              for (const n of names) {
                if (pat.test(n) && !out.includes(n)) out.push(n);
              }
            }
            return out;
          };
          const sitList = pickMatches(
            ["Sitting.fbx", "Sitting_Idle.fbx", "Male_Sitting_Pose.fbx", "Female_Sitting_Pose.fbx", "Crouch_Idle.fbx"],
            [/^sitting/i, /^crouch_idle/i],
          );
          if (sitList.length) map.sit = sitList.slice(0, 5);
          const runList = pickMatches(
            ["Jogging.fbx", "Fast_Run.fbx", "Standard_Run.fbx", "Idle_To_Running.fbx"],
            [/^jog_forward/i, /^running/i],
          );
          if (runList.length) map.run = runList.slice(0, 4);
          const pushList = pickMatches(
            ["Push_Up.fbx", "Plank.fbx", "Situps.fbx"],
            [/push_up/i, /plank/i],
          );
          if (pushList.length) map.pushup = pushList.slice(0, 3);
          const flipList = pickMatches(
            ["Backflip.fbx", "Front_Flip.fbx", "Cartwheel.fbx", "Kip_Up.fbx"],
            [/backflip/i, /front_flip/i],
          );
          if (flipList.length) map.flip = flipList.slice(0, 4);
          const aimList = pickMatches(
            ["Aim_Pistol.fbx", "Aiming_Gun.fbx", "Shooting_Arrow.fbx", "Ninja_Idle.fbx"],
            [/^aim/i, /shooting_arrow/i],
          );
          if (aimList.length) map.aim = aimList.slice(0, 4);
          const stretchList = pickMatches(
            ["Arm_Stretching.fbx", "Neck_Stretching.fbx", "Yawn.fbx"],
            [/stretch/i],
          );
          if (stretchList.length) map.stretch = stretchList.slice(0, 3);
          const fightList = pickMatches(
            ["Combo_Punch.fbx", "Boxing.fbx", "Body_Jab_Cross.fbx", "Elbow_Uppercut_Combo.fbx", "Fist_Fight_A.fbx", "Capoeira.fbx", "Back_Flip_To_Uppercut.fbx"],
            [/punch/i, /boxing/i, /fight/i, /kick/i, /capoeira/i],
          );
          if (fightList.length) map.fight = fightList.slice(0, 7);
          const jumpList = pickMatches(
            ["Joyful_Jump.fbx", "Big_Jump.fbx", "Jump.fbx", "Forward_Jump.fbx"],
            [/^jump\.fbx$/i, /joyful_jump/i, /big_jump/i],
          );
          if (jumpList.length) map.jump = jumpList.slice(0, 4);
          const waveList = pickMatches(
            ["Waving.fbx", "Standing_Greeting.fbx", "Salute.fbx"],
            [/^waving/i, /greeting/i],
          );
          if (waveList.length) map.wave = waveList.slice(0, 3);
          return map;
        }

        function prewarmCoreClips() {
          const coreTags = ["jump", "dance", "wave", "sit", "fight", "flip"];
          let idx = 0;
          const next = () => {
            if (disposed || idx >= coreTags.length) return;
            const tag = coreTags[idx++];
            const list = serverAnimByTag[tag];
            const first = Array.isArray(list) && list.length > 0 ? list[0] : "";
            if (!first || serverClipCache.has(first)) {
              next();
              return;
            }
            loadServerClip(first)
              .catch(() => {})
              .finally(() => {
                if (!disposed) setTimeout(next, 180);
              });
          };
          next();
        }

        fetch("/api/avatar/animations")
          .then((r) => (r.ok ? r.json() : null))
          .then((data) => {
            if (!disposed && data) {
              serverAnimByTag = buildCuratedAnimMap(data);
              setTimeout(() => { if (!disposed) prewarmCoreClips(); }, 1200);
            }
          })
          .catch(() => {});

        async function loadServerClip(fileName) {
          if (serverClipCache.has(fileName)) return serverClipCache.get(fileName);
          const res = await fetch(`/api/avatar/animations/${encodeURIComponent(fileName)}`);
          if (!res.ok) throw new Error("clip fetch failed");
          const buf = await res.arrayBuffer();
          const low = fileName.toLowerCase();
          if (low.endsWith(".fbx")) {
            const { FBXLoader } = await import("three/examples/jsm/loaders/FBXLoader.js");
            const clip = await loadMixamoClip(buf, THREE, FBXLoader);
            serverClipCache.set(fileName, { kind: "fbx", clip });
            return serverClipCache.get(fileName);
          }
          if (low.endsWith(".vrma") && vrm) {
            const animMod = await import("@pixiv/three-vrm-animation");
            const { VRMAnimationLoaderPlugin, createVRMAnimationClip } = animMod;
            const vrmaLoader = new GLTFLoader();
            vrmaLoader.register((parser) => new VRMAnimationLoaderPlugin(parser));
            const g = await new Promise((resolve, reject) => vrmaLoader.parse(buf, "", resolve, reject));
            const vrmAnim = g?.userData?.vrmAnimations?.[0];
            if (!vrmAnim) throw new Error("invalid vrma");
            const clip = createVRMAnimationClip(vrmAnim, vrm);
            if (!mixer) mixer = new THREE.AnimationMixer(vrm.scene);
            const action = mixer.clipAction(clip);
            action.setLoop(THREE.LoopRepeat, Infinity);
            const entry = { kind: "vrma", action, duration: Math.max(0.2, clip.duration) };
            serverClipCache.set(fileName, entry);
            return entry;
          }
          throw new Error("unsupported clip");
        }

        let activeMixamoFile = "";
        let activeMixamoMinDy = 0;
        let activeMixamoMaxDy = 0;
        const lastClipByAction = {};

        function logAvatarEvent(event, extra = {}) {
          try {
            fetch("/api/avatar/log", {
              method: "POST",
              headers: { "Content-Type": "application/json", "X-Jarvis": "1" },
              body: JSON.stringify({
                event,
                ts_ms: Date.now(),
                orb_state: stateRef,
                profile: profile?.id || "",
                ...extra,
              }),
            }).catch(() => {});
          } catch {}
        }

        function activateServerEntry(action, picked, entry, queueWaitMs = 0) {
          const tNow = performance.now();
          if (entry.kind === "fbx") {
            activeAct = action;
            activeActStart = tNow;
            activeMixamo = entry.clip;
            activeMixamoFile = picked;
            activeMixamoStart = tNow;
            activeMixamoDur = action === "dance"
              ? 8000
              : action === "fight"
                ? Math.max(4200, entry.clip.duration * 1000)
                : action === "sit"
                  ? 5200
                  : action === "pushup"
                    ? 4400
                    : action === "run"
                      ? 3600
                      : Math.max(1200, entry.clip.duration * 1000);
            activeMixamoUntil = tNow + activeMixamoDur;
            activeMixamoMinDy = 0;
            activeMixamoMaxDy = 0;
            activeActUntil = activeMixamoUntil;
            activeActMaxUntil = tNow + 30000;
            logAvatarEvent("clip_started", {
              action,
              clip_file: picked,
              clip_kind: "fbx",
              clip_dur_ms: Math.round(activeMixamoDur),
              mapped_bones: entry.clip.mappedCount || 0,
              queue_wait_ms: Math.round(queueWaitMs),
            });
          } else if (entry.kind === "vrma") {
            activeAct = action;
            activeActStart = tNow;
            vrmaActions[`srv:${picked}`] = entry.action;
            const prevAct = currentVrmaSlot ? vrmaActions[currentVrmaSlot] : null;
            entry.action.reset().setEffectiveWeight(1).play();
            if (prevAct && prevAct !== entry.action) prevAct.crossFadeTo(entry.action, 0.3, true);
            currentVrmaSlot = `srv:${picked}`;
            activeMixamo = null;
            activeMixamoFile = picked;
            activeMixamoUntil = tNow + (action === "dance" ? 8000 : Math.max(1200, entry.duration * 1000));
            activeActUntil = activeMixamoUntil;
            logAvatarEvent("clip_started", {
              action,
              clip_file: picked,
              clip_kind: "vrma",
              clip_dur_ms: Math.round(activeMixamoUntil - tNow),
              queue_wait_ms: Math.round(queueWaitMs),
            });
          }
        }

        function startActionNow(action, emotion, queueWaitMs = 0) {
          const now = performance.now();
          const token = ++activeActToken;
          if (action && action !== "none") {
            if (action === "come_closer") {
              userZoom = 0.72;
              if (applyFramingFn) applyFramingFn(frameRef);
              logAvatarEvent("action_camera", { action, queue_wait_ms: queueWaitMs });
            } else if (action === "step_back") {
              userZoom = 1.22;
              if (applyFramingFn) applyFramingFn(frameRef);
              logAvatarEvent("action_camera", { action, queue_wait_ms: queueWaitMs });
            } else {
              const durMap = {
                jump: 950,
                spin: 1100,
                bow: 1600,
                fist: 2000,
                wave: 1900,
                dance: 4800,
                fight: 2600,
                laugh: 2400,
                shrug: 1800,
                cheer: 2400,
                sit: 5200,
                run: 3600,
                pushup: 4400,
                flip: 2100,
                aim: 2800,
                stretch: 3200,
              };
              const dur = durMap[action] || 1200;
              const candidates = serverAnimByTag[action];
              if (vrm && Array.isArray(candidates) && candidates.length > 0) {
                const preferredPool = action === "sit" || action === "run" || action === "pushup" || action === "flip" || action === "aim" || action === "stretch"
                  ? candidates.slice(0, 3)
                  : candidates;
                const prevFile = lastClipByAction[action] || "";
                const altCached = preferredPool.find((f) => f !== prevFile && serverClipCache.has(f));
                const anyCached = preferredPool.find((f) => serverClipCache.has(f));
                const uncachedPool = preferredPool.filter((f) => f !== prevFile && !serverClipCache.has(f));
                const picked = altCached || anyCached || (uncachedPool.length
                  ? uncachedPool[Math.floor(Math.random() * uncachedPool.length)]
                  : preferredPool[Math.floor(Math.random() * preferredPool.length)]);
                lastClipByAction[action] = picked;
                if (serverClipCache.has(picked)) {
                  activateServerEntry(action, picked, serverClipCache.get(picked), queueWaitMs);
                  // Preload a different variant in the background for next time
                  if (preferredPool.length > 1) {
                    const nextVariant = preferredPool.find((f) => f !== picked && !serverClipCache.has(f));
                    if (nextVariant) {
                      loadServerClip(nextVariant).catch(() => {});
                    }
                  }
                } else {
                  // Subtle anticipation poise during brief network load so we never snap mid-air
                  activeAct = "anticipation";
                  activeActStart = now;
                  activeActUntil = now + 450;
                  let settled = false;
                  const deadline = setTimeout(() => {
                    if (settled || disposed || token !== activeActToken) return;
                    settled = true;
                    activeAct = action;
                    activeActStart = performance.now();
                    activeActUntil = activeActStart + dur;
                    activeActMaxUntil = activeActStart + 30000;
                    logAvatarEvent("clip_started", {
                      action,
                      clip_file: "procedural_timeout",
                      clip_kind: "procedural",
                      clip_dur_ms: dur,
                      queue_wait_ms: Math.round(queueWaitMs),
                    });
                  }, 450);
                  loadServerClip(picked)
                    .then((entry) => {
                      if (settled || disposed || !entry || token !== activeActToken) return;
                      settled = true;
                      clearTimeout(deadline);
                      activateServerEntry(action, picked, entry, performance.now() - now);
                    })
                    .catch((err) => {
                      if (settled || disposed || token !== activeActToken) return;
                      settled = true;
                      clearTimeout(deadline);
                      activeAct = action;
                      activeActStart = performance.now();
                      activeActUntil = activeActStart + dur;
                      activeActMaxUntil = activeActStart + 30000;
                      logAvatarEvent("clip_error", { action, clip_file: picked, error: String(err?.message || err) });
                    });
                }
              } else {
                activeAct = action;
                activeActStart = now;
                activeActUntil = now + dur;
                activeActMaxUntil = now + 30000;
                logAvatarEvent("clip_started", {
                  action,
                  clip_file: "procedural",
                  clip_kind: "procedural",
                  clip_dur_ms: dur,
                  queue_wait_ms: Math.round(queueWaitMs),
                });
              }
            }
          }
          if (emotion && emotion !== "neutral") {
            activeEmo = emotion;
            activeEmoUntil = now + 4200;
          } else if (emotion === "neutral") {
            activeEmo = "";
            activeEmoUntil = 0;
          }
        }

        triggerGestureFn = (action, emotion) => {
          const now = performance.now();
          if (
            action
            && action !== "none"
            && action !== "come_closer"
            && action !== "step_back"
            && stateRef === "thinking"
          ) {
            // Immediate attentive anticipation poise while waiting for voice to start,
            // then launch the action right as speech begins so movement matches narration.
            activeAct = "anticipation";
            activeActStart = now;
            activeActUntil = now + 2400;
            activeActMaxUntil = now + 2400;
            stagedForSpeech = { action, emotion, stagedAt: now };
            if (emotion && emotion !== "neutral") {
              activeEmo = emotion;
              activeEmoUntil = now + 6000;
            }
            return;
          }
          stagedForSpeech = null;
          startActionNow(action, emotion, 0);
        };
        if (pendingAction) {
          triggerGestureFn(pendingAction.action, pendingAction.emotion);
          pendingAction = null;
        }

        // Roaming / walking state machine
        let walkX = 0;
        let targetX = 0;
        let facingYaw = 0;
        let walkPhase = 0;
        let walkBlend = 0;
        let nextRoamAt = performance.now() + 1600;
        const headProj = new THREE.Vector3();
        let lastHeadX = -9999;
        let lastHeadY = -9999;

        renderLoop = (now) => {
          if (disposed) return;
          const dt = Math.min(0.05, Math.max(0.001, (now - lastTs) / 1000));
          lastTs = now;
          elapsed += reduceMotion ? 0 : dt;

          // Smooth orbit auto-return when idle for >2.2s after dragging
          if (!dragging && lastInteractAt > 0 && now - lastInteractAt > 2200) {
            userYaw += (0 - userYaw) * Math.min(1, dt * 2.2);
            userPitch += (0 - userPitch) * Math.min(1, dt * 2.2);
          }

          if (vrm) {
            const st = stateRef;
            if (st !== prevState) {
              if (st === "listening") nodUntil = now + 520;
              prevState = st;
            }

            // === STAGED & SUSTAINED ACTION UPDATES (must run BEFORE mixamoPlaying snapshot) ===
            if (stagedForSpeech) {
              const waitMs = now - stagedForSpeech.stagedAt;
              if (st === "speaking" || waitMs >= 2200) {
                const s = stagedForSpeech;
                stagedForSpeech = null;
                startActionNow(s.action, s.emotion, waitMs);
              }
            }

            if (activeAct && SUSTAINED_ACTIONS.has(activeAct) && st === "speaking") {
              const nextUntil = computeActionWindow({
                action: activeAct,
                nowMs: now,
                activeUntilMs: activeActUntil,
                maxUntilMs: activeActMaxUntil || (activeActStart + 30000),
                orbState: st,
              });
              activeActUntil = nextUntil;
              if (activeMixamo && now < activeMixamoUntil + 120) {
                activeMixamoUntil = nextUntil;
              }
            }

            // === ROAMING & WALKING ===
            const roamActive = Boolean(roam && meta?.roam !== false && !reduceMotion && !dragging);
            let minX = -0.52;
            let maxX = 0.52;
            if (fullStageRef) {
              const halfH = Math.tan(THREE.MathUtils.degToRad(camera.fov * 0.5)) * currentCamDist;
              const halfW = halfH * camera.aspect;
              const safeHalfW = Math.max(0.45, halfW - 0.52);
              minX = safeHalfW * boundsRef.min;
              maxX = safeHalfW * boundsRef.max;
            } else {
              const limit = frameRef === "full" ? 0.90 : frameRef === "portrait" ? 0.22 : 0.52;
              minX = -limit;
              maxX = limit;
            }
            const mixamoPlaying = Boolean(activeMixamo && now < activeMixamoUntil && !reduceMotion);
            const speed = fullStageRef ? 0.72 : 0.42;
            const canRoam = (st === "idle" || st === "mute" || st === "off") && !activeAct && !mixamoPlaying;

            if (roamActive && canRoam) {
              // Clamp target immediately if user opened a side wing drawer
              if (targetX < minX) targetX = minX;
              if (targetX > maxX) targetX = maxX;
              const dx = targetX - walkX;
              if (Math.abs(dx) > 0.025) {
                const dir = Math.sign(dx);
                const step = Math.min(Math.abs(dx), speed * dt);
                walkX += dir * step;
                // Root-motion synced stride frequency prevents foot sliding on the floor
                const velAbs = dt > 0 ? step / dt : speed;
                walkPhase += dt * computeStrideFreq(velAbs, boxH * 0.48);
                walkBlend += (1 - walkBlend) * Math.min(1, dt * 5.5);
                facingYaw += (dir * 0.52 - facingYaw) * Math.min(1, dt * 4.5);
              } else {
                walkBlend += (0 - walkBlend) * Math.min(1, dt * 4.5);
                facingYaw += (0 - facingYaw) * Math.min(1, dt * 4.0);
                if (now >= nextRoamAt) {
                  const span = Math.max(0.2, maxX - minX);
                  let candidate = minX + Math.random() * span;
                  if (Math.abs(candidate - walkX) < Math.min(0.45, span * 0.42)) {
                    candidate = walkX > (minX + maxX) * 0.5 ? minX + span * 0.16 : maxX - span * 0.16;
                  }
                  targetX = candidate;
                  nextRoamAt = now + 3200 + Math.random() * 3200;
                }
              }
            } else {
              // Stop & face user cleanly during listening/speaking/thinking or when roam disabled
              targetX = Math.max(minX, Math.min(maxX, walkX));
              walkBlend += (0 - walkBlend) * Math.min(1, dt * 6.0);
              const wantFace = st === "thinking" ? 0.14 : 0;
              facingYaw += (wantFace - facingYaw) * Math.min(1, dt * 5.5);
              if (!roamActive) {
                walkX += (0 - walkX) * Math.min(1, dt * 4.0);
              }
            }

            if (shadowMesh) {
              shadowMesh.position.x = walkX;
            }

            const reflex = reflexCtrl.update(st, dt, reduceMotion);

            // Active LLM gesture progress
            let actNow = "";
            let actP = 0;
            let actT = 0;
            let actJumpY = 0;
            let actSpinYaw = 0;
            let actBowX = 0;
            let actHeadNod = 0;
            let actHeadShake = 0;
            let actFist = 0;
            let actWave = 0;
            if (activeAct && now < activeActUntil && !reduceMotion) {
              actNow = activeAct;
              actT = (now - activeActStart) / 1000;
              actP = Math.max(0, Math.min(1, (now - activeActStart) / Math.max(1, activeActUntil - activeActStart)));
              if (actNow === "jump") {
                actJumpY = Math.sin(actP * Math.PI) * 0.48;
              } else if (actNow === "flip") {
                actJumpY = Math.sin(actP * Math.PI) * 0.52;
                actSpinYaw = Math.PI * 2 * (actP < 0.5 ? 2 * actP * actP : 1 - Math.pow(-2 * actP + 2, 2) / 2);
              } else if (actNow === "spin") {
                const ease = actP < 0.5 ? 2 * actP * actP : 1 - Math.pow(-2 * actP + 2, 2) / 2;
                actSpinYaw = Math.PI * 2 * ease;
              } else if (actNow === "bow") {
                actBowX = Math.sin(actP * Math.PI) * 0.54;
              } else if (actNow === "nod") {
                actHeadNod = Math.sin(actT * 11) * 0.30;
              } else if (actNow === "shake") {
                actHeadShake = Math.sin(actT * 12) * 0.32;
              } else if (actNow === "fist") {
                actFist = Math.sin(Math.min(1, actP * 4) * Math.PI * 0.5) * (actP > 0.8 ? (1 - actP) * 5 : 1);
              } else if (actNow === "wave") {
                actWave = 1;
              }
            } else if (activeAct && now >= activeActUntil) {
              activeAct = "";
            }

            const wantJumpY = mixamoPlaying ? 0 : actJumpY;
            currentJumpY += (wantJumpY - currentJumpY) * Math.min(1, dt * 16);

            if (shadowMesh) {
              const shS = Math.max(0.5, 1 - currentJumpY * 1.1);
              shadowMesh.scale.set(shS, shS, 1);
            }

            if (modelRoot) {
              modelRoot.position.x = walkX;
              modelRoot.position.y = baseModelY + currentJumpY;
              const wantZ = promptRef && !reduceMotion ? 0.14 : 0;
              approachZ += (wantZ - approachZ) * Math.min(1, dt * 4.2);
              modelRoot.position.z = approachZ;
              const targetRootYaw = baseYaw + facingYaw + userYaw + actSpinYaw;
              const yawRate = actNow === "spin" || actNow === "flip" ? 24 : 10 * reflex.turnSpeedBoost;
              modelRoot.rotation.y += (targetRootYaw - modelRoot.rotation.y) * Math.min(1, dt * yawRate);
              modelRoot.rotation.x += (userPitch - modelRoot.rotation.x) * Math.min(1, dt * 10);
            }

            // Optional .vrma mocap mixer with smooth 0.35s crossfade
            const desiredSlot = actWave && vrmaActions.wave
              ? "wave"
              : walkBlend > 0.35 && vrmaActions.walk
                ? "walk"
                : st === "speaking" && vrmaActions.talk
                  ? "talk"
                  : st === "thinking" && vrmaActions.think
                    ? "think"
                    : vrmaActions.idle
                      ? "idle"
                      : "";
            const usingVrma = Boolean(mixer && desiredSlot && vrmaActions[desiredSlot]);
            if (mixer) {
              if (desiredSlot !== currentVrmaSlot) {
                const prevAct = currentVrmaSlot ? vrmaActions[currentVrmaSlot] : null;
                const nextAct = desiredSlot ? vrmaActions[desiredSlot] : null;
                if (nextAct) {
                  nextAct.reset().setEffectiveTimeScale(nightRef && desiredSlot === "idle" ? 0.78 : 1).setEffectiveWeight(1).play();
                  if (prevAct && prevAct !== nextAct) prevAct.crossFadeTo(nextAct, 0.35, true);
                } else if (prevAct) {
                  prevAct.fadeOut(0.3);
                }
                currentVrmaSlot = desiredSlot;
              }
              mixer.update(dt);
            }

            // Layered contrapposto, breathing, music groove & night calm
            const life = reduceMotion
              ? { hipX: 0, hipYaw: 0, hipRoll: 0, spineRoll: 0, chestYaw: 0, chestPitch: 0, shoulderLift: 0, headBob: 0, armSwayZ: 0, armSwayX: 0, kneeL: 0, kneeR: 0 }
              : computeContrapposto(elapsed, walkBlend, musicRef, nightRef);

            const mixamoWeight = mixamoPlaying
              ? Math.min(1, (now - activeMixamoStart) / 320, (activeMixamoUntil - now) / 380)
              : 0;
            const mixamoStillActive = Boolean(activeMixamo && now < activeMixamoUntil && !reduceMotion);
            if (!mixamoStillActive && activeMixamo) {
              logAvatarEvent("clip_finished", {
                action: activeAct || "",
                clip_file: activeMixamoFile,
                actual_ms: Math.round(now - activeMixamoStart),
                min_hips_dy: Number(activeMixamoMinDy.toFixed(3)),
                max_hips_dy: Number(activeMixamoMaxDy.toFixed(3)),
              });
              activeMixamo = null;
              activeMixamoFile = "";
            }
            if (currentVrmaSlot.startsWith("srv:") && now >= activeMixamoUntil) {
              const prevSrv = vrmaActions[currentVrmaSlot];
              if (prevSrv) prevSrv.fadeOut(0.3);
              currentVrmaSlot = "";
            }

            if (!usingVrma) {
              vrm.humanoid?.resetNormalizedPose?.();
              // Procedural humanoid stride + ankle pitch + hip/chest counter-twist
              const actDance = actNow === "dance" ? 1 : 0;
              const actFight = actNow === "fight" ? 1 : 0;
              const actLaugh = actNow === "laugh" ? 1 : 0;
              const actShrug = actNow === "shrug" ? Math.sin(Math.min(1, actP * 3) * Math.PI * 0.5) * (actP > 0.72 ? (1 - actP) / 0.28 : 1) : 0;
              const actCheer = actNow === "cheer" ? 1 : 0;
              const actSit = actNow === "sit" ? 1 : 0;
              const actRun = actNow === "run" ? 1 : 0;
              const actPushup = actNow === "pushup" ? 1 : 0;
              const actFlip = actNow === "flip" ? 1 : 0;
              const actAim = actNow === "aim" ? 1 : 0;
              const actStretch = actNow === "stretch" ? 1 : 0;
              const actAnticipate = actNow === "anticipation" ? 1 : 0;
              const danceBeat = actT * 7.2;
              const runPhase = actT * 11.0;
              const pushPress = 0.5 + 0.5 * Math.sin(actT * 4.2);
              const dStepL = Math.max(0, Math.sin(danceBeat));
              const dStepR = Math.max(0, -Math.sin(danceBeat));
              const dBounce = Math.abs(Math.sin(danceBeat)) * 0.11;
              const fightHit = Math.sin(actT * 10.5);

              if (hipsNode) {
                hipsNode.position.x = baseHipsX + life.hipX + actDance * Math.sin(danceBeat * 0.5) * 0.08;
                hipsNode.position.y = baseHipsY
                  + Math.abs(Math.cos(walkPhase)) * 0.022 * walkBlend
                  + Math.abs(Math.cos(runPhase)) * 0.038 * actRun
                  - actDance * dBounce
                  - actSit * 0.34
                  - actPushup * (0.28 + pushPress * 0.10)
                  - actAnticipate * 0.08
                  + actCheer * Math.abs(Math.sin(actT * 9)) * 0.04;
                hipsNode.rotation.z = life.hipRoll + actDance * Math.sin(danceBeat * 0.5) * 0.14;
                hipsNode.rotation.y = life.hipYaw + Math.sin(walkPhase) * 0.08 * walkBlend + actFight * Math.sin(actT * 6) * 0.28 - actAim * 0.22;
              }
              if (lUpperLeg && rUpperLeg) {
                const stride = Math.sin(walkPhase) * 0.42 * walkBlend + Math.sin(runPhase) * 0.68 * actRun;
                const crouch = (actNow === "jump" && (actP < 0.16 || actP > 0.84)) || actAnticipate ? -0.28 : 0;
                lUpperLeg.rotation.x = stride + crouch - life.kneeL * 0.5 - actDance * (0.18 + dStepL * 0.42) - actFight * 0.18 - actSit * 1.18 - actPushup * 0.28 - actFlip * 0.55;
                rUpperLeg.rotation.x = -stride + crouch - life.kneeR * 0.5 - actDance * (0.18 + dStepR * 0.42) + actFight * 0.12 - actSit * 1.18 - actPushup * 0.28 - actFlip * 0.55;
                lUpperLeg.rotation.z = actDance * (0.08 + dStepL * 0.12) + actSit * 0.10;
                rUpperLeg.rotation.z = -actDance * (0.08 + dStepR * 0.12) - actSit * 0.10;
              }
              if (lLowerLeg && rLowerLeg) {
                const kCrouch = (actNow === "jump" && (actP < 0.16 || actP > 0.84)) || actAnticipate ? 0.52 : 0;
                lLowerLeg.rotation.x = Math.max(0, -Math.sin(walkPhase)) * 0.56 * walkBlend + Math.max(0, -Math.sin(runPhase)) * 0.92 * actRun + kCrouch + life.kneeL + actDance * (0.30 + dStepL * 0.65) + actFight * 0.24 + actSit * 1.24 + actPushup * 0.48 + actFlip * 0.85;
                rLowerLeg.rotation.x = Math.max(0, Math.sin(walkPhase)) * 0.56 * walkBlend + Math.max(0, Math.sin(runPhase)) * 0.92 * actRun + kCrouch + life.kneeR + actDance * (0.30 + dStepR * 0.65) + actFight * 0.16 + actSit * 1.24 + actPushup * 0.48 + actFlip * 0.85;
              }
              if (lFoot && rFoot) {
                lFoot.rotation.x = -Math.cos(walkPhase) * 0.18 * walkBlend - actDance * dStepL * 0.25 - actSit * 0.08;
                rFoot.rotation.x = Math.cos(walkPhase) * 0.18 * walkBlend - actDance * dStepR * 0.25 - actSit * 0.08;
              }

              // Natural 3-phalanx finger curl (index -> pinky) + thumb opposition, blending to fist clench
              const fistAmt = Math.max(actFist, actFight, actAim * 0.85);
              for (const f of fingerPhalanges) {
                const curl = fistAmt > 0.05 ? f.base + fistAmt * (1.28 - f.base) : f.base;
                f.n.rotation.z = f.s * curl;
              }
              if (lThumbMeta) lThumbMeta.rotation.z = THUMB_RELAX.metacarpalZ;
              if (rThumbMeta) rThumbMeta.rotation.z = -THUMB_RELAX.metacarpalZ;
              if (lThumbProx) lThumbProx.rotation.y = THUMB_RELAX.proximalY + fistAmt * 0.35;
              if (rThumbProx) rThumbProx.rotation.y = -THUMB_RELAX.proximalY - fistAmt * 0.35;
              if (lThumbDist) lThumbDist.rotation.z = THUMB_RELAX.distalZ - fistAmt * 0.65;
              if (rThumbDist) rThumbDist.rotation.z = -THUMB_RELAX.distalZ + fistAmt * 0.65;

              // Subtle shoulder breathing lift + reflex perk + shrug / laugh
              if (lShoulder) lShoulder.rotation.z = life.shoulderLift + reflex.shoulderLift + actShrug * 0.32 + actLaugh * Math.abs(Math.sin(actT * 14)) * 0.08;
              if (rShoulder) rShoulder.rotation.z = -life.shoulderLift - reflex.shoulderLift - actShrug * 0.32 - actLaugh * Math.abs(Math.sin(actT * 14)) * 0.08;

              // Arms: relaxed idle + walking swing + elbow lag + speaking gestures + thinking pose + actions
              const speakGesture = st === "speaking" && !reduceMotion ? 1 : 0;
              const thinkPose = st === "thinking" && !reduceMotion ? 1 : 0;
              const jumpArm = actNow === "jump" || actFlip ? Math.sin(actP * Math.PI) * 0.42 : 0;
              const armSwing = Math.sin(walkPhase) * 0.34 * walkBlend + Math.sin(runPhase) * 0.72 * actRun;
              const elbowLag = Math.max(0, Math.sin(walkPhase - 0.55)) * 0.28 * walkBlend;
              if (lUpperArm) {
                if (actCheer || actStretch) {
                  lUpperArm.rotation.z = actStretch ? -0.52 + Math.sin(actT * 2.4) * 0.08 : -0.35 + Math.sin(actT * 9) * 0.14;
                  lUpperArm.rotation.x = actStretch ? -0.32 : -0.2;
                } else if (actDance) {
                  lUpperArm.rotation.z = 0.72 + Math.sin(danceBeat) * 0.52;
                  lUpperArm.rotation.x = -0.45 + Math.cos(danceBeat) * 0.38;
                } else if (actFight) {
                  lUpperArm.rotation.z = 0.62;
                  lUpperArm.rotation.x = -0.82 - Math.max(0, fightHit) * 0.65;
                } else if (actAim) {
                  lUpperArm.rotation.z = 0.72;
                  lUpperArm.rotation.x = -0.78;
                } else if (actPushup) {
                  lUpperArm.rotation.z = 0.48;
                  lUpperArm.rotation.x = -0.95 - pushPress * 0.30;
                } else if (actShrug > 0.05) {
                  lUpperArm.rotation.z = 1.40 - actShrug * 0.48;
                  lUpperArm.rotation.x = -actShrug * 0.22;
                } else if (actSit) {
                  lUpperArm.rotation.z = 1.24;
                  lUpperArm.rotation.x = -0.28;
                } else {
                  lUpperArm.rotation.z = 1.40 - life.armSwayZ - jumpArm - speakGesture * (0.14 + Math.abs(Math.sin(elapsed * 3.1)) * 0.16) - actFist * 0.32;
                  lUpperArm.rotation.x = -armSwing + life.armSwayX - speakGesture * (0.18 + Math.sin(elapsed * 2.6) * 0.16) - actFist * 0.52;
                }
              }
              if (rUpperArm) {
                if (actWave) {
                  rUpperArm.rotation.z = 0.45;
                  rUpperArm.rotation.x = -0.25;
                } else if (actCheer || actStretch) {
                  rUpperArm.rotation.z = actStretch ? 0.52 - Math.sin(actT * 2.4) * 0.08 : 0.35 - Math.sin(actT * 9) * 0.14;
                  rUpperArm.rotation.x = actStretch ? -0.32 : -0.2;
                } else if (actDance) {
                  rUpperArm.rotation.z = -0.72 + Math.sin(danceBeat) * 0.52;
                  rUpperArm.rotation.x = -0.45 - Math.cos(danceBeat) * 0.38;
                } else if (actFight) {
                  rUpperArm.rotation.z = -0.62;
                  rUpperArm.rotation.x = -0.82 - Math.max(0, -fightHit) * 0.72;
                } else if (actAim) {
                  rUpperArm.rotation.z = -0.22;
                  rUpperArm.rotation.x = -1.48;
                } else if (actPushup) {
                  rUpperArm.rotation.z = -0.48;
                  rUpperArm.rotation.x = -0.95 - pushPress * 0.30;
                } else if (actShrug > 0.05) {
                  rUpperArm.rotation.z = -1.40 + actShrug * 0.48;
                  rUpperArm.rotation.x = -actShrug * 0.22;
                } else if (actSit) {
                  rUpperArm.rotation.z = -1.24;
                  rUpperArm.rotation.x = -0.28;
                } else {
                  rUpperArm.rotation.z = -1.40 + life.armSwayZ + jumpArm + speakGesture * (0.14 + Math.abs(Math.cos(elapsed * 2.8)) * 0.16) + thinkPose * 0.24 + actFist * 0.36;
                  rUpperArm.rotation.x = armSwing - life.armSwayX - speakGesture * (0.18 + Math.cos(elapsed * 2.9) * 0.16) - thinkPose * 0.42 - actFist * 0.68;
                }
              }
              if (lLowerArm) {
                if (actDance) {
                  lLowerArm.rotation.z = 0.18;
                  lLowerArm.rotation.y = -(0.85 + Math.cos(danceBeat) * 0.45);
                } else if (actFight) {
                  lLowerArm.rotation.z = 0.22;
                  lLowerArm.rotation.y = -(1.25 - Math.max(0, fightHit) * 0.95);
                } else if (actRun) {
                  lLowerArm.rotation.z = 0.12;
                  lLowerArm.rotation.y = -1.28;
                } else if (actPushup) {
                  lLowerArm.rotation.z = 0.18;
                  lLowerArm.rotation.y = -(0.35 + pushPress * 0.72);
                } else if (actAim) {
                  lLowerArm.rotation.z = 0.16;
                  lLowerArm.rotation.y = -1.15;
                } else if (actShrug > 0.05) {
                  lLowerArm.rotation.z = 0.08 + actShrug * 0.25;
                  lLowerArm.rotation.y = -(0.22 + actShrug * 0.95);
                } else if (actCheer || actStretch) {
                  lLowerArm.rotation.z = 0.22;
                  lLowerArm.rotation.y = -0.18;
                } else if (actSit) {
                  lLowerArm.rotation.z = 0.10;
                  lLowerArm.rotation.y = -0.58;
                } else {
                  lLowerArm.rotation.z = 0.08 + speakGesture * 0.14 + actFist * 0.26;
                  lLowerArm.rotation.y = -(0.22 + elbowLag + speakGesture * (0.28 + Math.sin(elapsed * 3.4) * 0.22) + actFist * 0.65);
                }
              }
              if (rLowerArm) {
                if (actWave) {
                  rLowerArm.rotation.z = -0.22 + Math.sin(actT * 11) * 0.52;
                  rLowerArm.rotation.y = 0.12;
                } else if (actDance) {
                  rLowerArm.rotation.z = -0.18;
                  rLowerArm.rotation.y = 0.85 - Math.cos(danceBeat) * 0.45;
                } else if (actFight) {
                  rLowerArm.rotation.z = -0.22;
                  rLowerArm.rotation.y = 1.25 - Math.max(0, -fightHit) * 0.95;
                } else if (actRun) {
                  rLowerArm.rotation.z = -0.12;
                  rLowerArm.rotation.y = 1.28;
                } else if (actPushup) {
                  rLowerArm.rotation.z = -0.18;
                  rLowerArm.rotation.y = 0.35 + pushPress * 0.72;
                } else if (actAim) {
                  rLowerArm.rotation.z = -0.04;
                  rLowerArm.rotation.y = 0.10;
                } else if (actShrug > 0.05) {
                  rLowerArm.rotation.z = -0.08 - actShrug * 0.25;
                  rLowerArm.rotation.y = 0.22 + actShrug * 0.95;
                } else if (actCheer || actStretch) {
                  rLowerArm.rotation.z = -0.22;
                  rLowerArm.rotation.y = 0.18;
                } else if (actSit) {
                  rLowerArm.rotation.z = -0.10;
                  rLowerArm.rotation.y = 0.58;
                } else {
                  rLowerArm.rotation.z = -0.08 - speakGesture * 0.14 - thinkPose * 0.22 - actFist * 0.32;
                  rLowerArm.rotation.y = 0.22 + elbowLag + speakGesture * (0.28 + Math.cos(elapsed * 3.2) * 0.22) + thinkPose * 0.56 + actFist * 0.85;
                }
              }

              // Breathing + spine counter-balance + chest counter-twist + prompt lean + reflex + actions
              if (spineNode) {
                spineNode.rotation.x = life.chestPitch + reflex.chestPitch + reflex.spinePitch + (st === "listening" || promptRef ? 0.036 : 0) + walkBlend * 0.04 + actRun * 0.16 + actBowX + actFist * 0.10 + actFight * 0.16 + actPushup * 0.52 - actStretch * 0.18 - actLaugh * Math.abs(Math.sin(actT * 14)) * 0.12;
                spineNode.rotation.z = life.spineRoll + actDance * Math.sin(danceBeat * 0.5 + 0.6) * 0.12;
              }
              if (chestNode) {
                chestNode.rotation.y = life.chestYaw - Math.sin(walkPhase) * 0.06 * walkBlend - Math.sin(runPhase) * 0.10 * actRun + actDance * Math.cos(danceBeat * 0.5) * 0.22 + actFight * fightHit * 0.28 + actAim * 0.20;
              }
            }

            // Realistic eye saccades + head lag + double-blinks + widget glance
            const gaze = saccadeCtrl.update(now, dt, {
              pointerInside,
              pointerX,
              pointerY,
              glanceDir: glanceRef,
              isThinking: st === "thinking",
              isSpeaking: st === "speaking",
              reduceMotion,
            });

            // Sample text-driven viseme track & punctuation micro-expressions
            const speechSample = st === "speaking" && !reduceMotion && speechTrack
              ? sampleSpeechTrack(speechTrack, (now - speechStartMs) / 1000)
              : null;

            const nodWave = (now < nodUntil || now < greetUntil) && !reduceMotion
              ? Math.sin(elapsed * 10) * 0.055
              : 0;
            const targetYaw = gaze.headYaw + actHeadShake;
            const targetPitch = gaze.headPitch + reflex.headPitch + (st === "listening" ? 0.05 : st === "thinking" ? -0.08 : 0) + nodWave + actHeadNod + actBowX * 0.45 + life.headBob;
            const targetTilt = (speechSample ? speechSample.headTilt : 0) + reflex.headRoll;
            curHeadYaw += (targetYaw - curHeadYaw) * Math.min(1, dt * 5.8);
            curHeadPitch += (targetPitch - curHeadPitch) * Math.min(1, dt * 5.8);

            const gazeWeight = Math.max(0, 1 - mixamoWeight);
            if (!usingVrma && gazeWeight > 0.05) {
              if (neckNode) {
                neckNode.rotation.y = curHeadYaw * 0.58 * gazeWeight;
                neckNode.rotation.x = curHeadPitch * 0.58 * gazeWeight;
                neckNode.rotation.z = targetTilt * 0.5 * gazeWeight;
              }
              if (headNode) {
                headNode.rotation.y = curHeadYaw * 0.42 * gazeWeight;
                headNode.rotation.x = (curHeadPitch * 0.42 + (st === "speaking" && !reduceMotion ? Math.sin(elapsed * 6.5) * 0.022 : 0)) * gazeWeight;
                headNode.rotation.z = targetTilt * 0.5 * gazeWeight;
              }
            }

            // Continuous shortest-path quaternion damping across all tracked bones prevents 1-frame snaps
            if (!usingVrma) {
              for (const [bName, bNode] of dampedBones) {
                quatDamper.step(bName, bNode.quaternion, dt, bNode.quaternion);
              }
            }

            if (mixamoWeight > 0.001 && activeMixamo) {
              const mxRes = applyMixamoToVrm(activeMixamo, vrm, (now - activeMixamoStart) / 1000, mixamoWeight, THREE, baseHipsY);
              for (const [bName, bNode] of dampedBones) {
                quatDamper.sync(bName, bNode.quaternion);
              }
              if (mxRes && typeof mxRes.hipsDeltaY === "number") {
                if (mxRes.hipsDeltaY < activeMixamoMinDy) activeMixamoMinDy = mxRes.hipsDeltaY;
                if (mxRes.hipsDeltaY > activeMixamoMaxDy) activeMixamoMaxDy = mxRes.hipsDeltaY;
              }
            }
            if (lookTarget) {
              lookTarget.position.set(walkX + gaze.eyeX * 0.85, anchorY + gaze.eyeY * 0.65, anchorZ + 1.8);
            }

            const em = vrm.expressionManager;
            if (em) {
              const setSafe = (name, val) => {
                try { em.setValue(name, Math.max(0, Math.min(1, val))); } catch {}
              };

              // Alive expressions blended smoothly per state + LLM avatar_action + speaker LED emotion + punctuation
              const emoOverride = activeEmo && now < activeEmoUntil ? activeEmo : speakerEmoRef;
              const greeting = now < greetUntil;
              const wantHappy = emoOverride === "happy" || actWave || actNow === "dance" || actNow === "laugh" || actNow === "cheer" || actNow === "flip" ? 0.85 : greeting ? 0.68 : st === "speaking" ? 0.22 : 0;
              const wantRelaxed = emoOverride === "relaxed" || emoOverride === "calm" || actNow === "shrug" || actNow === "sit" || actNow === "stretch" ? 0.75 : st === "thinking" ? 0.28 : st === "idle" && !greeting && !emoOverride ? (nightRef ? 0.34 : 0.18) : 0;
              const wantSurprised = emoOverride === "surprised" || emoOverride === "excited" ? 0.82 : Math.max(speechSample ? speechSample.browRaise : 0, reflex.surprisedBoost) || (st === "listening" ? 0.14 : 0);
              const wantAngry = emoOverride === "angry" || actFist > 0.2 || actNow === "fight" || actNow === "aim" ? 0.75 : 0;
              const wantSad = emoOverride === "sad" ? 0.75 : 0;
              const wantWink = emoOverride === "wink" || emoOverride === "sarcastic" ? 0.85 : 0;

              exprState.happy += (wantHappy - exprState.happy) * Math.min(1, dt * 6);
              exprState.relaxed += (wantRelaxed - exprState.relaxed) * Math.min(1, dt * 5);
              exprState.surprised += (wantSurprised - exprState.surprised) * Math.min(1, dt * 7);
              exprState.angry += (wantAngry - exprState.angry) * Math.min(1, dt * 7);
              exprState.sad += (wantSad - exprState.sad) * Math.min(1, dt * 6);
              exprState.wink += (wantWink - exprState.wink) * Math.min(1, dt * 8);

              if (exprState.wink > 0.1) {
                setSafe("blink", 0);
                setSafe("blinkLeft", gaze.blink);
                setSafe("blinkRight", Math.max(gaze.blink, exprState.wink));
              } else {
                setSafe("blinkLeft", 0);
                setSafe("blinkRight", 0);
                setSafe("blink", gaze.blink);
              }
              setSafe("happy", exprState.happy);
              setSafe("relaxed", exprState.relaxed);
              setSafe("surprised", exprState.surprised);
              setSafe("angry", exprState.angry);
              setSafe("sad", exprState.sad);

              // Audio-envelope-driven lip-sync modulated by text visemes
              const wantSpeak = st === "speaking" && !reduceMotion;
              if (wantSpeak) {
                const lips = computeAudioLipSync(speechSample, mouthRef, hasLiveMouth, elapsed);
                curMouth += (lips.aa - curMouth) * Math.min(1, dt * 18);
                setSafe("aa", curMouth);
                setSafe("ih", lips.ih);
                setSafe("ou", lips.ou);
                setSafe("ee", lips.ee);
                setSafe("oh", lips.oh);
              } else {
                curMouth += (0 - curMouth) * Math.min(1, dt * 18);
                setSafe("aa", curMouth);
                setSafe("ih", 0);
                setSafe("ou", 0);
                setSafe("ee", 0);
                setSafe("oh", 0);
              }
            }

            vrm.update(dt);
          } else if (modelRoot && !reduceMotion) {
            // Subtle idle breath sway for static .glb busts
            modelRoot.position.y = Math.sin(elapsed * 1.4) * 0.015;
          }

          renderer.render(scene, camera);

          if (onheadpos && modelRoot && boxSize) {
            headProj.set(walkX, box.max.y - boxH * 0.14, anchorZ).project(camera);
            const r = canvas.getBoundingClientRect();
            const sx = r.left + (headProj.x * 0.5 + 0.5) * r.width;
            const sy = r.top + (-headProj.y * 0.5 + 0.5) * r.height;
            if (Math.hypot(sx - lastHeadX, sy - lastHeadY) > 1.5) {
              lastHeadX = sx;
              lastHeadY = sy;
              onheadpos(sx, sy);
            }
          }

          if (!document.hidden && !disposed) {
            raf = requestAnimationFrame(renderLoop);
          }
        };

        loading = false;
        document.addEventListener("visibilitychange", onVis);
        lastTs = performance.now();
        raf = requestAnimationFrame(renderLoop);
      } catch (err) {
        loading = false;
        if (!disposed) onerror?.(err);
      }
    })();

    return cleanup;
  });
</script>

<div
  class="avatar3d-stage"
  role="button"
  tabindex="0"
  aria-label={title || "Ассистент"}
  onpointerdown={onPointerDown}
  onpointermove={onPointerMove}
  onpointerup={onPointerUp}
  onpointercancel={onPointerUp}
  onpointerleave={onPointerLeave}
  onwheel={onWheel}
  oncontextmenu={(e) => { if (oncontextmenu) { e.preventDefault(); oncontextmenu(e); } }}
  onclick={onClick}
  ondblclick={onDoubleClick}
  onkeydown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); onclick?.(); } }}
>
  <canvas bind:this={canvas} class="avatar3d-canvas"></canvas>
  {#if loading}
    <span class="avatar3d-loading" aria-live="polite">3D…</span>
  {/if}
</div>

<style>
  .avatar3d-stage {
    position: relative;
    z-index: 3;
    width: 100%;
    height: 100%;
    overflow: hidden;
    cursor: grab;
    touch-action: none;
    display: flex;
    align-items: center;
    justify-content: center;
    user-select: none;
  }
  .avatar3d-stage:active {
    cursor: grabbing;
  }
  .avatar3d-canvas {
    width: 100%;
    height: 100%;
    display: block;
  }
  .avatar3d-loading {
    position: absolute;
    bottom: 22px;
    left: 50%;
    transform: translateX(-50%);
    padding: 3px 10px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.04em;
    color: var(--fg-primary, #f4f1ea);
    background: rgba(24, 22, 19, 0.72);
    border: 1px solid rgba(255, 248, 240, 0.14);
    pointer-events: none;
  }
</style>
