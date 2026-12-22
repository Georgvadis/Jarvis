<script>
  import { onMount } from "svelte";

  /** @type {{ profile?: any, orbState?: string, size?: number, onclick?: (() => void) | null, title?: string }} */
  let {
    profile = null,
    orbState = "idle",
    size = 184,
    onclick = null,
    title = "",
  } = $props();

  const COLOR_MAP = {
    1: [0.85, 0.61, 0.44], // Warm Quartz / Amber
    2: [0.58, 0.84, 0.69], // Emerald
    3: [0.89, 0.72, 0.43], // Gold
    4: [0.92, 0.62, 0.59], // Rose
    5: [0.61, 0.77, 0.95], // Blue
    6: [0.75, 0.68, 0.93], // Violet
  };

  let canvas = $state();
  let stateRef = $state("idle");
  let colorRef = $state(COLOR_MAP[1]);
  let tiltX = $state(0);
  let tiltY = $state(0);
  let hovering = $state(false);

  $effect(() => {
    stateRef = orbState || "idle";
    const c = Number(profile?.color || 1);
    colorRef = COLOR_MAP[c] || COLOR_MAP[1];
  });

  let initial = $derived((profile?.name || "J").trim()[0]?.toUpperCase() || "J");
  let avatarSrc = $derived(profile?.avatar || "");
  let rgbCss = $derived(
    `${Math.round(colorRef[0] * 255)} ${Math.round(colorRef[1] * 255)} ${Math.round(colorRef[2] * 255)}`,
  );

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

  function stateCode(s) {
    if (s === "listening") return 1.0;
    if (s === "thinking") return 2.0;
    if (s === "speaking") return 3.0;
    if (s === "off") return 4.0;
    return 0.0;
  }

  onMount(() => {
    if (!canvas) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const px = Math.round(size * dpr);
    canvas.width = px;
    canvas.height = px;

    const reduceMotion = window.matchMedia?.("(prefers-reduced-motion: reduce)")?.matches;
    let raf = 0;
    let disposed = false;

    const gl = canvas.getContext("webgl2", { alpha: true, antialias: true, powerPreference: "low-power" })
      || canvas.getContext("webgl", { alpha: true, antialias: true, powerPreference: "low-power" });

    if (gl) {
      const vsSrc = `
        attribute vec2 aPos;
        varying vec2 vUv;
        void main() {
          vUv = aPos;
          gl_Position = vec4(aPos, 0.0, 1.0);
        }
      `;
      const fsSrc = `
        precision mediump float;
        varying vec2 vUv;
        uniform float uTime;
        uniform float uState;
        uniform vec3 uColor;

        float wave(vec3 p, float t) {
          float speed = 0.85;
          if (uState > 0.5 && uState < 1.5) speed = 1.65;
          else if (uState > 1.5 && uState < 2.5) speed = 2.1;
          else if (uState > 2.5 && uState < 3.5) speed = 3.2;
          else if (uState > 3.5) speed = 0.25;
          float a = sin(p.x * 3.1 + t * speed) * cos(p.y * 2.8 - t * speed * 0.72);
          float b = sin((p.y + p.z) * 4.0 + t * speed * 1.15) * 0.5;
          return (a + b) * 0.5;
        }

        void main() {
          vec2 uv = vUv;
          float d = length(uv);
          float amp = 0.018;
          if (uState > 0.5 && uState < 1.5) amp = 0.042;
          else if (uState > 1.5 && uState < 2.5) amp = 0.032;
          else if (uState > 2.5 && uState < 3.5) amp = 0.068;
          else if (uState > 3.5) amp = 0.006;

          float rBase = 0.76;
          float angle = atan(uv.y, uv.x);
          float wobble = sin(angle * 3.0 + uTime * 1.3) * amp * 0.55
                       + cos(angle * 5.0 - uTime * 1.9) * amp * 0.45;
          float r = rBase + wobble;

          // Outer ambient halo
          float halo = exp(-max(d - r, 0.0) * 7.2) * (uState > 3.5 ? 0.14 : 0.42);
          if (d > r) {
            gl_FragColor = vec4(uColor * halo, halo * 0.9);
            return;
          }

          // Reconstruct 3D sphere normal
          float nz = sqrt(max(r * r - d * d, 0.0));
          vec3 n = normalize(vec3(uv, nz));
          float w = wave(n, uTime);
          vec3 lightDir = normalize(vec3(-0.38, 0.52, 0.76));
          float diff = clamp(dot(n, lightDir) * 0.55 + 0.45, 0.0, 1.0);
          float fresnel = pow(1.0 - max(n.z, 0.0), 2.6);

          float caustic = smoothstep(-0.2, 0.85, w) * 0.48;
          vec3 deep = uColor * 0.20 + vec3(0.06, 0.055, 0.05);
          vec3 mid = uColor * (0.62 + caustic * 0.65);
          vec3 rim = mix(uColor, vec3(1.0, 0.98, 0.94), 0.36);

          float stateBoost = 1.0;
          if (uState > 0.5 && uState < 1.5) stateBoost = 1.18;
          else if (uState > 2.5 && uState < 3.5) stateBoost = 1.28;
          else if (uState > 3.5) stateBoost = 0.52;

          vec3 col = mix(deep, mid, diff) * stateBoost;
          col += rim * fresnel * (uState > 3.5 ? 0.32 : 0.95);
          float spec = pow(max(dot(reflect(-lightDir, n), vec3(0.0, 0.0, 1.0)), 0.0), 24.0);
          col += vec3(1.0, 0.97, 0.92) * spec * 0.42;

          float edgeAA = smoothstep(r, r - 0.018, d);
          gl_FragColor = vec4(col, clamp(edgeAA * 0.94 + halo * 0.4, 0.0, 1.0));
        }
      `;

      const compile = (type, src) => {
        const sh = gl.createShader(type);
        gl.shaderSource(sh, src);
        gl.compileShader(sh);
        return sh;
      };
      const prog = gl.createProgram();
      gl.attachShader(prog, compile(gl.VERTEX_SHADER, vsSrc));
      gl.attachShader(prog, compile(gl.FRAGMENT_SHADER, fsSrc));
      gl.linkProgram(prog);
      gl.useProgram(prog);

      const buf = gl.createBuffer();
      gl.bindBuffer(gl.ARRAY_BUFFER, buf);
      gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);
      const aPos = gl.getAttribLocation(prog, "aPos");
      gl.enableVertexAttribArray(aPos);
      gl.vertexAttribPointer(aPos, 2, gl.FLOAT, false, 0, 0);

      const uTime = gl.getUniformLocation(prog, "uTime");
      const uState = gl.getUniformLocation(prog, "uState");
      const uColor = gl.getUniformLocation(prog, "uColor");

      gl.viewport(0, 0, px, px);
      const start = performance.now();

      const draw = (now) => {
        if (disposed) return;
        const t = reduceMotion ? 0.4 : (now - start) * 0.001;
        gl.clearColor(0, 0, 0, 0);
        gl.clear(gl.COLOR_BUFFER_BIT);
        gl.uniform1f(uTime, t);
        gl.uniform1f(uState, stateCode(stateRef));
        gl.uniform3f(uColor, colorRef[0], colorRef[1], colorRef[2]);
        gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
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
        try {
          gl.deleteProgram(prog);
          gl.deleteBuffer(buf);
        } catch {
          // ignore context teardown errors
        }
      };
    }

    // Graceful Canvas2D fallback if WebGL is unavailable
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    const start = performance.now();
    const draw2d = (now) => {
      if (disposed) return;
      const t = reduceMotion ? 0.5 : (now - start) * 0.001;
      const [r, g, b] = colorRef.map((v) => Math.round(v * 255));
      const pulse = 1 + Math.sin(t * (stateRef === "speaking" ? 6 : 1.6)) * (stateRef === "speaking" ? 0.06 : 0.025);
      const rad = px * 0.38 * pulse;
      ctx.clearRect(0, 0, px, px);
      const grad = ctx.createRadialGradient(px * 0.42, px * 0.36, rad * 0.1, px * 0.5, px * 0.5, rad * 1.25);
      grad.addColorStop(0, `rgba(255, 250, 242, 0.55)`);
      grad.addColorStop(0.45, `rgba(${r}, ${g}, ${b}, 0.52)`);
      grad.addColorStop(0.85, `rgba(${r}, ${g}, ${b}, 0.18)`);
      grad.addColorStop(1, `rgba(${r}, ${g}, ${b}, 0)`);
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.arc(px * 0.5, px * 0.5, rad * 1.25, 0, Math.PI * 2);
      ctx.fill();
      if (!reduceMotion && !document.hidden) raf = requestAnimationFrame(draw2d);
    };
    raf = requestAnimationFrame(draw2d);
    return () => {
      disposed = true;
      cancelAnimationFrame(raf);
    };
  });
</script>

<button
  type="button"
  class="orb3d-btn"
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
    style="transform: perspective(640px) rotateX({tiltX.toFixed(2)}deg) rotateY({tiltY.toFixed(2)}deg) scale({hovering ? 1.04 : 1});"
  >
    {#if avatarSrc}
      <img src={avatarSrc} alt={profile?.name || ""} />
    {:else}
      <span class="orb3d-mono">{initial}</span>
    {/if}
  </span>
</button>
