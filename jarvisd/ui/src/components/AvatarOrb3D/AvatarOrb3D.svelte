<script>
  import { onMount } from "svelte";
  import { onAvatar3DChange, resolveAvatar3DMeta } from "#helpers/avatar3d.js";
  import { icon } from "#helpers/core.js";

  /** @type {{ profile?: any, orbState?: string, size?: number, switchDir?: string, avatarAction?: any, stageFx?: any, speechText?: string, mouthLevel?: number, speakerEmotion?: string, onclick?: (() => void) | null, title?: string }} */
  let {
    profile = null,
    orbState = "idle",
    size = 272,
    switchDir = "",
    avatarAction = null,
    stageFx = null,
    speechText = "",
    mouthLevel = 0,
    speakerEmotion = "",
    onclick = null,
    title = "",
  } = $props();

  const COLOR_MAP = {
    1: [217, 155, 112], // Warm Quartz / Amber
    2: [148, 214, 176], // Emerald
    3: [226, 184, 109], // Gold
    4: [235, 158, 150], // Rose
    5: [156, 196, 242], // Blue
    6: [192, 174, 236], // Violet
  };

  let canvas = $state();
  let stateRef = $state("idle");
  let colorRef = $state(COLOR_MAP[1]);
  let tiltX = $state(0);
  let tiltY = $state(0);
  let hovering = $state(false);
  let meta3d = $state(null);
  let failed3d = $state(false);
  let AvatarModel3DCmp = $state.raw(null);

  let show3D = $derived(Boolean(meta3d?.enabled && !failed3d && profile?.id));

  $effect(() => {
    if (show3D && !AvatarModel3DCmp) {
      import("./AvatarModel3D.svelte").then((m) => { AvatarModel3DCmp = m.default; }).catch(() => { failed3d = true; });
    }
  });

  $effect(() => {
    meta3d = resolveAvatar3DMeta(profile);
    failed3d = false;
  });

  onMount(() => {
    return onAvatar3DChange((pid) => {
      if (!pid || pid === profile?.id) {
        meta3d = resolveAvatar3DMeta(profile);
        failed3d = false;
      }
    });
  });

  function parseHexRgb(hex) {
    const m = /^#?([a-f\d]{2})([a-f\d]{2})([a-f\d]{2})$/i.exec(String(hex || "").trim());
    if (!m) return null;
    const rgb = [parseInt(m[1], 16), parseInt(m[2], 16), parseInt(m[3], 16)];
    const lum = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
    if (lum < 48) return null;
    return rgb;
  }

  $effect(() => {
    stateRef = orbState || "idle";
    const ledHex = profile?.led?.enabled !== false ? profile?.led?.color : "";
    const fromLed = parseHexRgb(ledHex);
    const c = Number(profile?.color || 1);
    colorRef = fromLed || COLOR_MAP[c] || COLOR_MAP[1];
  });

  let initial = $derived((profile?.name || "J").trim()[0]?.toUpperCase() || "J");
  let avatarSrc = $derived(profile?.avatar || "");
  let rgbCss = $derived(`${colorRef[0]} ${colorRef[1]} ${colorRef[2]}`);

  function onPointerMove(event) {
    const rect = event.currentTarget.getBoundingClientRect();
    const nx = (event.clientX - rect.left) / Math.max(rect.width, 1) - 0.5;
    const ny = (event.clientY - rect.top) / Math.max(rect.height, 1) - 0.5;
    hovering = true;
    tiltX = -ny * 14;
    tiltY = nx * 16;
  }

  function onPointerLeave() {
    hovering = false;
    tiltX = 0;
    tiltY = 0;
  }

  onMount(() => {
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const px = Math.round(size * dpr);
    canvas.width = px;
    canvas.height = px;

    const reduceMotion = window.matchMedia?.("(prefers-reduced-motion: reduce)")?.matches;
    let raf = 0;
    let disposed = false;
    const start = performance.now();

    const draw = (now) => {
      if (disposed) return;
      const t = reduceMotion ? 0.5 : (now - start) * 0.001;
      const [r, g, b] = colorRef;
      const cx = px * 0.5;
      const cy = px * 0.5;

      let speed = 1.05;
      let amp = 0.022;
      let alphaBoost = 1.0;
      if (stateRef === "listening") { speed = 1.85; amp = 0.044; alphaBoost = 1.18; }
      else if (stateRef === "thinking") { speed = 2.3; amp = 0.034; alphaBoost = 1.1; }
      else if (stateRef === "speaking") { speed = 3.4; amp = 0.062; alphaBoost = 1.28; }
      else if (stateRef === "off") { speed = 0.35; amp = 0.008; alphaBoost = 0.45; }

      ctx.clearRect(0, 0, px, px);

      // Soft outer halo (fades to 0 well before canvas edge)
      const haloR = px * 0.495;
      const halo = ctx.createRadialGradient(cx, cy, px * 0.30, cx, cy, haloR);
      halo.addColorStop(0, `rgba(${r}, ${g}, ${b}, ${Math.min(0.46 * alphaBoost, 0.65)})`);
      halo.addColorStop(0.55, `rgba(${r}, ${g}, ${b}, ${Math.min(0.16 * alphaBoost, 0.28)})`);
      halo.addColorStop(1, `rgba(${r}, ${g}, ${b}, 0)`);
      ctx.fillStyle = halo;
      ctx.beginPath();
      ctx.arc(cx, cy, haloR, 0, Math.PI * 2);
      ctx.fill();

      // Organic harmonic 3D sphere path
      const steps = 96;
      const baseR = px * 0.42;
      ctx.save();
      ctx.beginPath();
      for (let i = 0; i <= steps; i++) {
        const a = (i / steps) * Math.PI * 2;
        const w = Math.sin(a * 3 + t * speed) * amp * 0.58
                + Math.cos(a * 5 - t * speed * 1.22) * amp * 0.42;
        const rad = baseR * (1 + w);
        const x = cx + Math.cos(a) * rad;
        const y = cy + Math.sin(a) * rad;
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.closePath();

      // 3D shaded interior gradient
      const lx = cx - baseR * 0.32 + Math.cos(t * speed * 0.7) * baseR * 0.08;
      const ly = cy - baseR * 0.34 + Math.sin(t * speed * 0.6) * baseR * 0.08;
      const sphere = ctx.createRadialGradient(lx, ly, baseR * 0.08, cx, cy, baseR * 1.06);
      sphere.addColorStop(0, `rgba(255, 250, 242, ${Math.min(0.56 * alphaBoost, 0.72)})`);
      sphere.addColorStop(0.32, `rgba(${r}, ${g}, ${b}, ${Math.min(0.62 * alphaBoost, 0.78)})`);
      sphere.addColorStop(0.76, `rgba(${Math.round(r * 0.45)}, ${Math.round(g * 0.42)}, ${Math.round(b * 0.4)}, ${Math.min(0.68 * alphaBoost, 0.85)})`);
      sphere.addColorStop(1, `rgba(24, 20, 18, 0.72)`);
      ctx.fillStyle = sphere;
      ctx.fill();

      // Luminous Fresnel rim stroke
      ctx.lineWidth = Math.max(1.5, dpr * 1.6);
      ctx.strokeStyle = `rgba(${Math.min(255, r + 35)}, ${Math.min(255, g + 35)}, ${Math.min(255, b + 35)}, ${Math.min(0.68 * alphaBoost, 0.9)})`;
      ctx.stroke();

      // Subtle inner rotating caustic ring
      ctx.clip();
      const cAngle = t * speed * 0.55;
      const cx2 = cx + Math.cos(cAngle) * baseR * 0.24;
      const cy2 = cy + Math.sin(cAngle) * baseR * 0.22;
      const caustic = ctx.createRadialGradient(cx2, cy2, 0, cx2, cy2, baseR * 0.68);
      caustic.addColorStop(0, `rgba(255, 248, 236, ${Math.min(0.28 * alphaBoost, 0.4)})`);
      caustic.addColorStop(1, `rgba(${r}, ${g}, ${b}, 0)`);
      ctx.fillStyle = caustic;
      ctx.fillRect(0, 0, px, px);
      ctx.restore();

      if (!reduceMotion && !document.hidden) {
        raf = requestAnimationFrame(draw);
      }
    };

    const onVis = () => {
      if (!document.hidden && !reduceMotion && !disposed) {
        cancelAnimationFrame(raf);
        raf = requestAnimationFrame(draw);
      }
    };
    document.addEventListener("visibilitychange", onVis);
    raf = requestAnimationFrame(draw);

    return () => {
      disposed = true;
      cancelAnimationFrame(raf);
      document.removeEventListener("visibilitychange", onVis);
    };
  });
</script>

{#if show3D}
  <div
    class="orb3d-btn orb3d-is-model"
    class:orb3d-roam={meta3d?.roam !== false && meta3d?.format === "vrm"}
    class:swap-left={switchDir === "left"}
    class:swap-right={switchDir === "right"}
    class:swap-pop={switchDir === "pop"}
    data-s={orbState}
    style="--orb-size: {size}px; --orb-rgb: {rgbCss};"
  >
    <div class="orb3d-halo-wrap" aria-hidden="true">
      <span class="orb3d-ring"></span>
      <span class="orb3d-ring r2"></span>
      <canvas bind:this={canvas} class="orb3d-canvas"></canvas>
    </div>
    <div class="orb3d-stage-3d">
      {#key `${profile?.id}:${meta3d?.updatedAt || 0}`}
        {#if AvatarModel3DCmp}
          <AvatarModel3DCmp
            {profile}
            {orbState}
            {size}
            meta={meta3d}
            roam={meta3d?.roam !== false}
            {avatarAction}
            {stageFx}
            {speechText}
            {mouthLevel}
            {speakerEmotion}
            {onclick}
            {title}
            onerror={() => { failed3d = true; }}
          />
        {/if}
      {/key}
    </div>
    <button
      type="button"
      class="orb3d-voice-badge orb3d-voice-btn"
      class:active={orbState === "listening" || orbState === "speaking"}
      aria-label={title || (orbState === "listening" ? "Остановить прослушивание" : "Поговорить с ассистентом")}
      title={title}
      onclick={() => onclick?.()}
    >
      {@html icon(orbState === "listening" || orbState === "speaking" ? "stop" : "mic", orbState === "listening" || orbState === "speaking" ? "solid" : "")}
    </button>
  </div>
{:else}
<button
  type="button"
  class="orb3d-btn"
  class:swap-left={switchDir === "left"}
  class:swap-right={switchDir === "right"}
  class:swap-pop={switchDir === "pop"}
  data-s={orbState}
  style="--orb-size: {size}px; --orb-rgb: {rgbCss};"
  aria-label={title || (orbState === "listening" ? "Остановить прослушивание" : "Поговорить с ассистентом")}
  title={title}
  onclick={() => onclick?.()}
  onpointermove={onPointerMove}
  onpointerleave={onPointerLeave}
>
  <span class="orb3d-ring" aria-hidden="true"></span>
  <span class="orb3d-ring r2" aria-hidden="true"></span>
  <canvas bind:this={canvas} class="orb3d-canvas" aria-hidden="true"></canvas>
  <span
    class="orb3d-medallion"
    class:hovering
    style="transform: perspective(640px) rotateX({tiltX.toFixed(2)}deg) rotateY({tiltY.toFixed(2)}deg) scale({hovering ? 1.03 : 1});"
  >
    {#if avatarSrc}
      <img src={avatarSrc} alt={profile?.name || ""} />
    {:else}
      <span class="orb3d-mono">{initial}</span>
    {/if}
    <span class="orb3d-glass-dome" aria-hidden="true"></span>
  </span>
  <span class="orb3d-pedestal" aria-hidden="true"></span>
  <span class="orb3d-voice-badge" class:active={orbState === "listening" || orbState === "speaking"} aria-hidden="true">
    {#if orbState === "listening" || orbState === "speaking"}
      <span class="orb3d-cadence"><i></i><i></i><i></i><i></i><i></i></span>
    {:else}
      {@html icon("mic")}
    {/if}
  </span>
</button>
{/if}

<style>
  .orb3d-is-model {
    width: clamp(290px, 31vw, 390px);
    height: clamp(350px, 50vh, 455px);
    border-radius: 0;
    cursor: default;
  }
  .orb3d-is-model.orb3d-roam {
    width: clamp(380px, 46vw, 620px);
  }
  .orb3d-is-model:hover,
  .orb3d-is-model:active {
    transform: none;
  }
  .orb3d-halo-wrap {
    position: absolute;
    left: 50%;
    top: 44%;
    transform: translate(-50%, -50%);
    width: var(--orb-size);
    height: var(--orb-size);
    border-radius: 9999px;
    pointer-events: none;
    z-index: 1;
    opacity: 0.78;
  }
  .orb3d-stage-3d {
    position: relative;
    z-index: 3;
    width: 100%;
    height: 100%;
    overflow: hidden;
    -webkit-mask-image: linear-gradient(to bottom, #000 0%, #000 84%, transparent 100%);
    mask-image: linear-gradient(to bottom, #000 0%, #000 84%, transparent 100%);
  }
  .orb3d-voice-btn {
    position: absolute;
    right: 26px;
    bottom: 24px;
    left: auto;
    transform: none;
    border: 0;
    cursor: pointer;
    padding: 0;
    z-index: 6;
  }
  @media (max-width: 860px) {
    .orb3d-is-model {
      width: min(296px, 86vw);
      height: clamp(300px, 44vh, 380px);
    }
    .orb3d-is-model.orb3d-roam {
      width: min(340px, 92vw);
    }
    .orb3d-voice-btn {
      right: 18px;
      bottom: 16px;
    }
  }
</style>
