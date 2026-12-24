<script>
  import { onMount } from "svelte";
  import { loadAvatar3DBuffer } from "#helpers/avatar3d.js";

  /** @type {{ profile?: any, orbState?: string, size?: number, meta?: any, roam?: boolean, fullStage?: boolean, roamBounds?: { min: number, max: number }, avatarAction?: any, onclick?: (() => void) | null, onstageclick?: ((event: MouseEvent) => void) | null, oncontextmenu?: ((event: MouseEvent) => void) | null, onheadpos?: ((x: number, y: number) => void) | null, title?: string, onerror?: ((err: any) => void) | null }} */
  let {
    profile = null,
    orbState = "idle",
    size = 248,
    meta = null,
    roam = true,
    fullStage = false,
    roamBounds = { min: -1, max: 1 },
    avatarAction = null,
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
  let applyFramingFn = null;
  let applyRimFn = null;
  let triggerGestureFn = null;
  let lastActionId = 0;

  $effect(() => {
    stateRef = orbState || "idle";
  });

  $effect(() => {
    fullStageRef = Boolean(fullStage);
    boundsRef = roamBounds || { min: -1, max: 1 };
  });

  $effect(() => {
    const act = avatarAction;
    if (!act || !act.id || act.id === lastActionId) return;
    lastActionId = act.id;
    const fresh = !act.ts_ms || Math.abs(Date.now() - Number(act.ts_ms)) < 15000;
    if (fresh && triggerGestureFn) {
      triggerGestureFn(act.action || "", act.emotion || "");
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

    const cleanup = () => {
      disposed = true;
      cancelAnimationFrame(raf);
      applyFramingFn = null;
      applyRimFn = null;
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
          if (lLower) { lLower.rotation.z = 0.08; lLower.rotation.y = 0.22; }
          if (rLower) { rLower.rotation.z = -0.08; rLower.rotation.y = -0.22; }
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
        const spineNode = vrm?.humanoid?.getNormalizedBoneNode?.("spine") || vrm?.humanoid?.getNormalizedBoneNode?.("chest");
        const neckNode = vrm?.humanoid?.getNormalizedBoneNode?.("neck");
        const lUpperArm = vrm?.humanoid?.getNormalizedBoneNode?.("leftUpperArm");
        const rUpperArm = vrm?.humanoid?.getNormalizedBoneNode?.("rightUpperArm");
        const lLowerArm = vrm?.humanoid?.getNormalizedBoneNode?.("leftLowerArm");
        const rLowerArm = vrm?.humanoid?.getNormalizedBoneNode?.("rightLowerArm");
        const lUpperLeg = vrm?.humanoid?.getNormalizedBoneNode?.("leftUpperLeg");
        const rUpperLeg = vrm?.humanoid?.getNormalizedBoneNode?.("rightUpperLeg");
        const lLowerLeg = vrm?.humanoid?.getNormalizedBoneNode?.("leftLowerLeg");
        const rLowerLeg = vrm?.humanoid?.getNormalizedBoneNode?.("rightLowerLeg");
        const fingerNodes = ["Index", "Middle", "Ring", "Little"].flatMap((f) => [
          { n: vrm?.humanoid?.getNormalizedBoneNode?.(`left${f}Proximal`), s: 1 },
          { n: vrm?.humanoid?.getNormalizedBoneNode?.(`right${f}Proximal`), s: -1 },
        ]).filter((x) => x.n);
        const baseHipsY = hipsNode?.position?.y || 0;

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
        const exprState = { happy: 0, relaxed: 0, surprised: 0, angry: 0, sad: 0 };
        greetUntil = performance.now() + 900;

        // Active LLM avatar_action gesture state
        let activeAct = "";
        let activeActStart = 0;
        let activeActUntil = 0;
        let activeEmo = "";
        let activeEmoUntil = 0;

        triggerGestureFn = (action, emotion) => {
          const now = performance.now();
          if (action && action !== "none") {
            if (action === "come_closer") {
              userZoom = 0.72;
              if (applyFramingFn) applyFramingFn(frameRef);
            } else if (action === "step_back") {
              userZoom = 1.22;
              if (applyFramingFn) applyFramingFn(frameRef);
            } else {
              activeAct = action;
              activeActStart = now;
              const dur = action === "jump" ? 950 : action === "spin" ? 1100 : action === "bow" ? 1600 : action === "fist" ? 2000 : action === "wave" ? 1900 : 1200;
              activeActUntil = now + dur;
            }
          }
          if (emotion && emotion !== "neutral") {
            activeEmo = emotion;
            activeEmoUntil = now + 4000;
          } else if (emotion === "neutral") {
            activeEmo = "";
            activeEmoUntil = 0;
          }
        };

        // Roaming / walking state machine
        let walkX = 0;
        let targetX = 0;
        let facingYaw = 0;
        let walkPhase = 0;
        let walkBlend = 0;
        let nextRoamAt = performance.now() + 3400;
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
            const speed = fullStageRef ? 0.72 : 0.42;

            if (roamActive && st === "idle") {
              // Clamp target immediately if user opened a side wing drawer
              if (targetX < minX) targetX = minX;
              if (targetX > maxX) targetX = maxX;
              const dx = targetX - walkX;
              if (Math.abs(dx) > 0.025) {
                const dir = Math.sign(dx);
                walkX += dir * Math.min(Math.abs(dx), speed * dt);
                walkPhase += dt * (fullStageRef ? 5.8 : 5.2);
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
                actJumpY = Math.sin(actP * Math.PI) * 0.42;
              } else if (actNow === "spin") {
                const ease = actP < 0.5 ? 2 * actP * actP : 1 - Math.pow(-2 * actP + 2, 2) / 2;
                actSpinYaw = Math.PI * 2 * ease;
              } else if (actNow === "bow") {
                actBowX = Math.sin(actP * Math.PI) * 0.46;
              } else if (actNow === "nod") {
                actHeadNod = Math.sin(actT * 11) * 0.22;
              } else if (actNow === "shake") {
                actHeadShake = Math.sin(actT * 12) * 0.26;
              } else if (actNow === "fist") {
                actFist = Math.sin(Math.min(1, actP * 4) * Math.PI * 0.5) * (actP > 0.8 ? (1 - actP) * 5 : 1);
              } else if (actNow === "wave") {
                actWave = 1;
              }
            } else if (activeAct && now >= activeActUntil) {
              activeAct = "";
            }

            if (shadowMesh) {
              const shS = Math.max(0.5, 1 - actJumpY * 1.1);
              shadowMesh.scale.set(shS, shS, 1);
            }

            if (modelRoot) {
              modelRoot.position.x = walkX;
              const targetRootYaw = baseYaw + facingYaw + userYaw + actSpinYaw;
              modelRoot.rotation.y += (targetRootYaw - modelRoot.rotation.y) * Math.min(1, dt * (actNow === "spin" ? 24 : 10));
              modelRoot.rotation.x += (userPitch - modelRoot.rotation.x) * Math.min(1, dt * 10);
            }

            // Procedural humanoid stride + hip bounce + jump + idle sway
            const sway = reduceMotion ? 0 : Math.sin(elapsed * 1.15) * 0.025 * (1 - walkBlend);
            if (hipsNode) {
              hipsNode.position.y = baseHipsY + Math.abs(Math.cos(walkPhase)) * 0.022 * walkBlend + actJumpY;
              hipsNode.rotation.z = sway;
            }
            if (lUpperLeg && rUpperLeg) {
              const stride = Math.sin(walkPhase) * 0.42 * walkBlend;
              const crouch = actNow === "jump" && (actP < 0.16 || actP > 0.84) ? -0.28 : 0;
              lUpperLeg.rotation.x = stride + crouch;
              rUpperLeg.rotation.x = -stride + crouch;
            }
            if (lLowerLeg && rLowerLeg) {
              const kCrouch = actNow === "jump" && (actP < 0.16 || actP > 0.84) ? 0.52 : 0;
              lLowerLeg.rotation.x = Math.max(0, -Math.sin(walkPhase)) * 0.56 * walkBlend + kCrouch;
              rLowerLeg.rotation.x = Math.max(0, Math.sin(walkPhase)) * 0.56 * walkBlend + kCrouch;
            }

            // Finger curl: relaxed idle (0.24) or tight fist clench (1.35)
            const targetCurl = actFist > 0.1 ? 0.24 + actFist * 1.12 : 0.24;
            for (const f of fingerNodes) {
              f.n.rotation.z = f.s * targetCurl;
            }

            // Arms: relaxed idle + walking swing + speaking gestures + thinking pose + wave/fist
            const speakGesture = st === "speaking" && !reduceMotion ? 1 : 0;
            const thinkPose = st === "thinking" && !reduceMotion ? 1 : 0;
            const armSwing = Math.sin(walkPhase) * 0.34 * walkBlend;
            if (lUpperArm) {
              lUpperArm.rotation.z = 1.40 - speakGesture * (0.14 + Math.abs(Math.sin(elapsed * 3.1)) * 0.16) - actFist * 0.32;
              lUpperArm.rotation.x = -armSwing - speakGesture * (0.18 + Math.sin(elapsed * 2.6) * 0.16) - actFist * 0.52;
            }
            if (rUpperArm) {
              if (actWave) {
                rUpperArm.rotation.z = 0.72;
                rUpperArm.rotation.x = -0.18;
              } else {
                rUpperArm.rotation.z = -1.40 + speakGesture * (0.14 + Math.abs(Math.cos(elapsed * 2.8)) * 0.16) + thinkPose * 0.24 + actFist * 0.36;
                rUpperArm.rotation.x = armSwing - speakGesture * (0.18 + Math.cos(elapsed * 2.9) * 0.16) - thinkPose * 0.42 - actFist * 0.68;
              }
            }
            if (lLowerArm) {
              lLowerArm.rotation.z = 0.08 + speakGesture * 0.14 + actFist * 0.26;
              lLowerArm.rotation.y = 0.22 + speakGesture * (0.28 + Math.sin(elapsed * 3.4) * 0.22) + actFist * 0.65;
            }
            if (rLowerArm) {
              if (actWave) {
                rLowerArm.rotation.z = -0.25 + Math.sin(actT * 10) * 0.42;
                rLowerArm.rotation.y = -0.12;
              } else {
                rLowerArm.rotation.z = -0.08 - speakGesture * 0.14 - thinkPose * 0.22 - actFist * 0.32;
                rLowerArm.rotation.y = -0.22 - speakGesture * (0.28 + Math.cos(elapsed * 3.2) * 0.22) - thinkPose * 0.56 - actFist * 0.85;
              }
            }

            // Gentle idle gaze shifts when pointer is outside
            if (!pointerInside && !reduceMotion && now >= nextIdleGazeAt) {
              idleGazeX = (Math.random() - 0.5) * 0.42;
              idleGazeY = (Math.random() - 0.5) * 0.22;
              nextIdleGazeAt = now + 2600 + Math.random() * 2000;
            }

            // Breathing motion + subtle attentive lean while listening + bow
            const breathFreq = st === "speaking" ? 2.6 : st === "listening" ? 2.0 : 1.3;
            const breath = reduceMotion ? 0 : Math.sin(elapsed * breathFreq) * 0.018;
            if (spineNode) {
              spineNode.rotation.x = breath + (st === "listening" ? 0.032 : 0) + walkBlend * 0.04 + actBowX + actFist * 0.10;
              spineNode.rotation.z = -sway * 0.7;
            }

            // Head & gaze reaction to state + pointer / idle drift + nod/shake/bow
            const gazeX = st === "thinking" ? 0.48 : pointerInside ? pointerX * 0.55 : idleGazeX;
            const gazeY = st === "thinking" ? 0.22 : pointerInside ? -pointerY * 0.35 : idleGazeY;
            const targetYaw = (st === "thinking" ? 0.16 : gazeX * 0.38 + Math.sin(elapsed * 0.55) * 0.03) + actHeadShake;
            const nodWave = (now < nodUntil || now < greetUntil) && !reduceMotion
              ? Math.sin(elapsed * 10) * 0.055
              : 0;
            const targetPitch = (st === "listening" ? 0.07 : st === "thinking" ? -0.09 : -gazeY * 0.32) + nodWave + actHeadNod + actBowX * 0.45;
            curHeadYaw += (targetYaw - curHeadYaw) * Math.min(1, dt * 5.5);
            curHeadPitch += (targetPitch - curHeadPitch) * Math.min(1, dt * 5.5);

            if (neckNode) {
              neckNode.rotation.y = curHeadYaw * 0.6;
              neckNode.rotation.x = curHeadPitch * 0.6;
            }
            if (headNode) {
              headNode.rotation.y = curHeadYaw * 0.4;
              headNode.rotation.x = curHeadPitch * 0.4 + (st === "speaking" && !reduceMotion ? Math.sin(elapsed * 6.5) * 0.025 : 0);
            }
            if (lookTarget) {
              lookTarget.position.set(walkX + gazeX, anchorY + gazeY, anchorZ + 1.8);
            }

            // Natural blinking
            let blinkVal = 0;
            if (!reduceMotion && now >= nextBlinkAt) {
              const bElapsed = now - nextBlinkAt;
              if (bElapsed < 85) blinkVal = bElapsed / 85;
              else if (bElapsed < 175) blinkVal = 1 - (bElapsed - 85) / 90;
              else nextBlinkAt = now + 2600 + Math.random() * 2600;
            }

            const em = vrm.expressionManager;
            if (em) {
              const setSafe = (name, val) => {
                try { em.setValue(name, Math.max(0, Math.min(1, val))); } catch {}
              };

              setSafe("blink", blinkVal);

              // Alive expressions blended smoothly per state + LLM avatar_action emotion override
              const emoOverride = activeEmo && now < activeEmoUntil ? activeEmo : "";
              const greeting = now < greetUntil;
              const wantHappy = emoOverride === "happy" || actWave ? 0.85 : greeting ? 0.68 : st === "speaking" ? 0.22 : 0;
              const wantRelaxed = emoOverride === "relaxed" ? 0.75 : st === "thinking" ? 0.28 : st === "idle" && !greeting && !emoOverride ? 0.18 : 0;
              const wantSurprised = emoOverride === "surprised" ? 0.82 : st === "listening" ? 0.14 : 0;
              const wantAngry = emoOverride === "angry" || actFist > 0.2 ? 0.75 : 0;
              const wantSad = emoOverride === "sad" ? 0.75 : 0;

              exprState.happy += (wantHappy - exprState.happy) * Math.min(1, dt * 6);
              exprState.relaxed += (wantRelaxed - exprState.relaxed) * Math.min(1, dt * 5);
              exprState.surprised += (wantSurprised - exprState.surprised) * Math.min(1, dt * 7);
              exprState.angry += (wantAngry - exprState.angry) * Math.min(1, dt * 7);
              exprState.sad += (wantSad - exprState.sad) * Math.min(1, dt * 6);

              setSafe("happy", exprState.happy);
              setSafe("relaxed", exprState.relaxed);
              setSafe("surprised", exprState.surprised);
              setSafe("angry", exprState.angry);
              setSafe("sad", exprState.sad);

              // Richer multi-viseme lip-sync with natural syllable pauses
              const wantSpeak = st === "speaking" && !reduceMotion;
              const pauseGate = Math.sin(elapsed * 2.1) > -0.68 ? 1 : 0.15;
              const env = wantSpeak
                ? Math.max(0, (Math.sin(elapsed * 11.4) * 0.55 + Math.sin(elapsed * 19.2) * 0.35 + 0.32) * pauseGate)
                : 0;
              curMouth += (Math.min(1, env) - curMouth) * Math.min(1, dt * 16);
              setSafe("aa", curMouth * 0.85);
              setSafe("ih", wantSpeak ? Math.max(0, Math.sin(elapsed * 7.8)) * 0.32 * pauseGate : 0);
              setSafe("ou", wantSpeak ? Math.max(0, Math.cos(elapsed * 5.9)) * 0.24 * pauseGate : 0);
              setSafe("ee", wantSpeak ? Math.max(0, Math.sin(elapsed * 9.3 + 1.1)) * 0.22 * pauseGate : 0);
              setSafe("oh", wantSpeak ? Math.max(0, Math.cos(elapsed * 4.7 + 0.5)) * 0.20 * pauseGate : 0);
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
