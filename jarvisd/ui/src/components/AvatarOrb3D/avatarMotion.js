// Pure procedural motion, viseme lip-sync, saccade, and root-motion helpers for VRM avatars.
// Zero DOM / Three.js dependencies so everything is fast and unit-testable in Node.

export const FINGER_RELAX_CURVES = [
  { name: "Index", proximal: 0.18, intermediate: 0.24, distal: 0.16 },
  { name: "Middle", proximal: 0.24, intermediate: 0.30, distal: 0.20 },
  { name: "Ring", proximal: 0.30, intermediate: 0.36, distal: 0.24 },
  { name: "Little", proximal: 0.36, intermediate: 0.42, distal: 0.28 },
];

export const THUMB_RELAX = {
  metacarpalZ: -0.14,
  proximalY: 0.22,
  distalZ: -0.16,
};

const VISEME_MAP = {
  // Cyrillic
  "а": [0.92, 0.0, 0.0, 0.0, 0.08],
  "я": [0.82, 0.20, 0.0, 0.10, 0.0],
  "и": [0.0, 0.88, 0.0, 0.18, 0.0],
  "ы": [0.10, 0.65, 0.18, 0.0, 0.0],
  "й": [0.0, 0.55, 0.0, 0.16, 0.0],
  "у": [0.0, 0.0, 0.90, 0.0, 0.18],
  "ю": [0.0, 0.22, 0.80, 0.0, 0.14],
  "е": [0.12, 0.22, 0.0, 0.82, 0.0],
  "э": [0.22, 0.10, 0.0, 0.78, 0.0],
  "о": [0.12, 0.0, 0.18, 0.0, 0.88],
  "ё": [0.08, 0.18, 0.16, 0.0, 0.82],
  // Latin
  "a": [0.90, 0.0, 0.0, 0.0, 0.08],
  "i": [0.0, 0.86, 0.0, 0.16, 0.0],
  "y": [0.0, 0.70, 0.0, 0.18, 0.0],
  "u": [0.0, 0.0, 0.88, 0.0, 0.16],
  "w": [0.0, 0.0, 0.68, 0.0, 0.10],
  "e": [0.14, 0.20, 0.0, 0.80, 0.0],
  "o": [0.10, 0.0, 0.20, 0.0, 0.86],
};

/**
 * Parses reply text (Russian/Latin) into a timed VRM viseme track + sentence mood hints.
 * @param {string} rawText
 */
export function buildSpeechTrack(rawText) {
  const text = String(rawText || "").trim();
  const question = text.includes("?");
  const excited = text.includes("!");
  const ellipsis = text.includes("...") || text.includes("…");

  const frames = [];
  let t = 0;

  for (let i = 0; i < text.length; i += 1) {
    const ch = text[i].toLowerCase();
    if (ch === " " || ch === "\n" || ch === "\t") {
      const dur = 0.055;
      frames.push({ t, dur, aa: 0.06, ih: 0, ou: 0, ee: 0, oh: 0 });
      t += dur;
      continue;
    }
    if (ch === "," || ch === ";" || ch === ":") {
      const dur = 0.14;
      frames.push({ t, dur, aa: 0, ih: 0, ou: 0, ee: 0, oh: 0 });
      t += dur;
      continue;
    }
    if (ch === "." || ch === "!" || ch === "?" || ch === "…") {
      const dur = 0.22;
      frames.push({ t, dur, aa: 0, ih: 0, ou: 0, ee: 0, oh: 0 });
      t += dur;
      continue;
    }
    const v = VISEME_MAP[ch];
    if (v) {
      const dur = 0.095;
      frames.push({ t, dur, aa: v[0], ih: v[1], ou: v[2], ee: v[3], oh: v[4] });
      t += dur;
    } else if (/[а-яёa-z]/i.test(ch)) {
      const dur = 0.052;
      frames.push({ t, dur, aa: 0.22, ih: 0.08, ou: 0.04, ee: 0.06, oh: 0.04 });
      t += dur;
    }
  }

  return {
    frames,
    totalDur: Math.max(0.001, t),
    question,
    excited,
    ellipsis,
  };
}

/**
 * Samples a timed viseme track smoothly at elapsedSec.
 * @param {ReturnType<typeof buildSpeechTrack> | null} track
 * @param {number} elapsedSec
 */
export function sampleSpeechTrack(track, elapsedSec) {
  const zero = {
    aa: 0,
    ih: 0,
    ou: 0,
    ee: 0,
    oh: 0,
    headTilt: 0,
    browRaise: 0,
  };
  if (!track || !track.frames?.length) return zero;

  const headTilt = track.question ? 0.11 : track.ellipsis ? -0.06 : 0;
  const browRaise = track.excited ? 0.36 : track.question ? 0.24 : 0;

  // Gently loop if TTS takes slightly longer than estimated reading time
  const localT = ((Math.max(0, elapsedSec) % track.totalDur) + track.totalDur) % track.totalDur;
  const frames = track.frames;

  let cur = frames[0];
  let next = frames[0];
  for (let i = 0; i < frames.length; i += 1) {
    const f = frames[i];
    if (localT >= f.t && localT <= f.t + f.dur) {
      cur = f;
      next = frames[Math.min(frames.length - 1, i + 1)];
      break;
    }
  }
  const u = Math.max(0, Math.min(1, (localT - cur.t) / Math.max(0.001, cur.dur)));
  const s = u * u * (3 - 2 * u); // smoothstep

  return {
    aa: cur.aa + (next.aa - cur.aa) * s,
    ih: cur.ih + (next.ih - cur.ih) * s,
    ou: cur.ou + (next.ou - cur.ou) * s,
    ee: cur.ee + (next.ee - cur.ee) * s,
    oh: cur.oh + (next.oh - cur.oh) * s,
    headTilt,
    browRaise,
  };
}

/**
 * Root-motion stride frequency so shoes match horizontal floor speed without sliding.
 * @param {number} velocityAbs Horizontal speed in scene units/sec
 * @param {number} legLength Approximate leg length in scene units
 */
export function computeStrideFreq(velocityAbs, legLength = 0.82) {
  const v = Math.max(0, Number(velocityAbs) || 0);
  const strideLen = Math.max(0.35, legLength * 0.72);
  return (v / strideLen) * Math.PI;
}

/**
 * Natural contrapposto weight shift, spine counter-balance, breathing, and music groove.
 * @param {number} elapsed Time in seconds
 * @param {number} walkBlend 0 = standing, 1 = walking
 * @param {boolean} musicPlaying
 * @param {boolean} isNight
 */
export function computeContrapposto(elapsed, walkBlend = 0, musicPlaying = false, isNight = false) {
  const t = Number(elapsed) || 0;
  const stand = Math.max(0, Math.min(1, 1 - walkBlend));
  const tempo = isNight ? 0.72 : 1.0;

  // Multi-harmonic slow weight shift so the stance never looks metronomic
  const shift = (Math.sin(t * 0.55 * tempo) + 0.35 * Math.sin(t * 0.29 * tempo + 1.2)) * stand;
  const hipX = shift * 0.036;
  const hipRoll = shift * 0.068;
  const hipYaw = Math.sin(t * 0.41 * tempo + 0.7) * 0.065 * stand;
  const spineRoll = -hipRoll * 0.72;

  // Natural breathing (chest expands, shoulders lift slightly)
  const breathWave = Math.sin(t * 1.48 * tempo);
  const chestPitch = breathWave * 0.042 * (isNight ? 0.85 : 1.0);
  const shoulderLift = Math.max(0, breathWave) * 0.032 * (isNight ? 0.75 : 1.0);

  // Subtle standing arm breathing & weight-shift leg relaxation
  const armSwayZ = breathWave * 0.045 * stand * (isNight ? 0.7 : 1.0);
  const armSwayX = Math.sin(t * 0.62 * tempo + 0.4) * 0.055 * stand * (isNight ? 0.7 : 1.0);
  const kneeL = Math.max(0, shift) * 0.085 * stand;
  const kneeR = Math.max(0, -shift) * 0.085 * stand;

  // Subtle music groove (~112 BPM = 1.87 Hz) when standing and music/ambient plays
  const grooveAmt = musicPlaying && stand > 0.25 ? stand * (isNight ? 0.42 : 1.0) : 0;
  const beat = Math.sin(t * 1.87 * Math.PI * 0.5);
  const halfBeat = Math.sin(t * 1.87 * Math.PI);
  const headBob = grooveAmt * Math.abs(halfBeat) * 0.048;
  const chestYaw = grooveAmt * beat * 0.055;

  return {
    hipX,
    hipYaw,
    hipRoll,
    spineRoll,
    chestYaw,
    chestPitch,
    shoulderLift,
    headBob,
    armSwayZ,
    armSwayX,
    kneeL,
    kneeR,
  };
}

/**
 * Stateful eye saccade + head lag + natural double-blink controller.
 */
export function createSaccadeController() {
  let eyeX = 0;
  let eyeY = 0;
  let targetEyeX = 0;
  let targetEyeY = 0;
  let headYaw = 0;
  let headPitch = 0;
  let nextSaccadeAt = 1600;
  let nextBlinkAt = 2400;
  let blinkUntil = 0;
  let doubleBlinkAt = 0;
  let glanceUntil = 0;
  let lastGlanceDir = 0;

  return {
    /**
     * @param {number} nowMs
     * @param {number} dt Seconds
     * @param {{ pointerInside?: boolean, pointerX?: number, pointerY?: number, glanceDir?: number, isThinking?: boolean, isSpeaking?: boolean, reduceMotion?: boolean }} opts
     */
    update(nowMs, dt, opts = {}) {
      const {
        pointerInside = false,
        pointerX = 0,
        pointerY = 0,
        glanceDir = 0,
        isThinking = false,
        isSpeaking = false,
        reduceMotion = false,
      } = opts;

      // Trigger brief glance toward newly opened left (-1) or right (+1) widget
      if (glanceDir !== 0 && glanceDir !== lastGlanceDir) {
        lastGlanceDir = glanceDir;
        glanceUntil = nowMs + 1250;
      } else if (glanceDir === 0) {
        lastGlanceDir = 0;
      }

      if (reduceMotion) {
        return { eyeX: 0, eyeY: 0, headYaw: 0, headPitch: 0, blink: 0 };
      }

      if (nowMs < glanceUntil && lastGlanceDir !== 0) {
        targetEyeX = lastGlanceDir * 0.65;
        targetEyeY = 0.04;
      } else if (pointerInside) {
        targetEyeX = Math.max(-1, Math.min(1, pointerX));
        targetEyeY = Math.max(-0.8, Math.min(0.8, -pointerY));
      } else if (isThinking) {
        if (nowMs >= nextSaccadeAt) {
          targetEyeX = (Math.random() < 0.5 ? 1 : -1) * (0.28 + Math.random() * 0.28);
          targetEyeY = 0.22 + Math.random() * 0.16;
          nextSaccadeAt = nowMs + 1500 + Math.random() * 1400;
        }
      } else if (nowMs >= nextSaccadeAt) {
        // Quick realistic saccade around user's eyes (smaller shifts when speaking)
        const spread = isSpeaking ? 0.24 : 0.44;
        targetEyeX = (Math.random() - 0.5) * 2 * spread;
        targetEyeY = (Math.random() - 0.5) * 0.26;
        nextSaccadeAt = nowMs + 1700 + Math.random() * 2600;
      }

      // Eyes snap rapidly (saccades), head lags behind naturally
      eyeX += (targetEyeX - eyeX) * Math.min(1, dt * 16);
      eyeY += (targetEyeY - eyeY) * Math.min(1, dt * 16);
      headYaw += (eyeX * 0.24 - headYaw) * Math.min(1, dt * 4.2);
      headPitch += (-eyeY * 0.14 - headPitch) * Math.min(1, dt * 4.2);

      // Blink scheduler with 18% chance of realistic double-blink
      if (nowMs >= nextBlinkAt) {
        blinkUntil = nowMs + 135;
        if (Math.random() < 0.18) {
          doubleBlinkAt = nowMs + 220;
        }
        nextBlinkAt = nowMs + 2600 + Math.random() * 3400;
      } else if (doubleBlinkAt > 0 && nowMs >= doubleBlinkAt) {
        blinkUntil = nowMs + 125;
        doubleBlinkAt = 0;
      }

      let blink = 0;
      if (nowMs < blinkUntil) {
        const rem = (blinkUntil - nowMs) / 135;
        blink = Math.sin(Math.max(0, Math.min(1, rem)) * Math.PI);
      }

      return { eyeX, eyeY, headYaw, headPitch, blink };
    },
  };
}

/**
 * Instant (<100ms) decaying micro-impulse reflex when speaker state transitions.
 */
export function createPresenceReflex() {
  let prevState = "idle";
  let listenImp = 0;
  let thinkImp = 0;
  let speakImp = 0;

  return {
    /**
     * @param {string} state
     * @param {number} dt Seconds
     * @param {boolean} [reduceMotion]
     */
    update(state, dt, reduceMotion = false) {
      const safeDt = Math.max(0, Math.min(0.1, Number(dt) || 0));
      if (state !== prevState) {
        if (state === "listening") {
          listenImp = 1;
          thinkImp *= 0.25;
        } else if (state === "thinking") {
          thinkImp = 1;
          listenImp *= 0.25;
        } else if (state === "speaking") {
          speakImp = 1;
          thinkImp *= 0.2;
        }
        prevState = state;
      }

      if (reduceMotion) {
        listenImp = 0;
        thinkImp = 0;
        speakImp = 0;
        return {
          chestPitch: 0,
          spinePitch: 0,
          shoulderLift: 0,
          headPitch: 0,
          headRoll: 0,
          surprisedBoost: 0,
          turnSpeedBoost: 1,
        };
      }

      listenImp *= Math.exp(-safeDt / 0.35);
      thinkImp *= Math.exp(-safeDt / 0.55);
      speakImp *= Math.exp(-safeDt / 0.60);

      return {
        chestPitch: listenImp * 0.065,
        spinePitch: speakImp * 0.045,
        shoulderLift: listenImp * 0.035,
        headPitch: listenImp * 0.045 - thinkImp * 0.05,
        headRoll: thinkImp * 0.075,
        surprisedBoost: listenImp * 0.22,
        turnSpeedBoost: 1 + listenImp * 1.2 + speakImp * 0.45,
      };
    },
  };
}

/**
 * Per-bone shortest-path quaternion exponential damper (zero Three.js dependency).
 * @param {number} [lambda] Responsiveness rate in 1/s
 */
export function createQuatDamper(lambda = 14) {
  /** @type {Map<string, { x: number, y: number, z: number, w: number }>} */
  const state = new Map();

  function writeNorm(q, out) {
    const len = Math.hypot(q.x, q.y, q.z, q.w) || 1;
    out.x = q.x / len;
    out.y = q.y / len;
    out.z = q.z / len;
    out.w = q.w / len;
  }

  return {
    /**
     * Smoothly damp `targetQuat` from stored bone state and write result to `outQuat`.
     * @param {string} key
     * @param {{ x: number, y: number, z: number, w: number }} targetQuat
     * @param {number} dt Seconds
     * @param {{ x: number, y: number, z: number, w: number }} outQuat
     */
    step(key, targetQuat, dt, outQuat) {
      let cur = state.get(key);
      if (!cur) {
        cur = { x: targetQuat.x, y: targetQuat.y, z: targetQuat.z, w: targetQuat.w };
        writeNorm(cur, cur);
        state.set(key, cur);
        outQuat.x = cur.x;
        outQuat.y = cur.y;
        outQuat.z = cur.z;
        outQuat.w = cur.w;
        return outQuat;
      }

      const alpha = 1 - Math.exp(-lambda * Math.max(0, dt));
      let tx = targetQuat.x;
      let ty = targetQuat.y;
      let tz = targetQuat.z;
      let tw = targetQuat.w;
      let dot = cur.x * tx + cur.y * ty + cur.z * tz + cur.w * tw;
      if (dot < 0) {
        dot = -dot;
        tx = -tx;
        ty = -ty;
        tz = -tz;
        tw = -tw;
      }

      let rx;
      let ry;
      let rz;
      let rw;
      if (dot > 0.9995) {
        rx = cur.x + alpha * (tx - cur.x);
        ry = cur.y + alpha * (ty - cur.y);
        rz = cur.z + alpha * (tz - cur.z);
        rw = cur.w + alpha * (tw - cur.w);
      } else {
        const theta0 = Math.acos(Math.max(-1, Math.min(1, dot)));
        const sinTheta0 = Math.sin(theta0) || 1;
        const theta = theta0 * alpha;
        const s0 = Math.cos(theta) - (dot * Math.sin(theta)) / sinTheta0;
        const s1 = Math.sin(theta) / sinTheta0;
        rx = s0 * cur.x + s1 * tx;
        ry = s0 * cur.y + s1 * ty;
        rz = s0 * cur.z + s1 * tz;
        rw = s0 * cur.w + s1 * tw;
      }

      const len = Math.hypot(rx, ry, rz, rw) || 1;
      cur.x = rx / len;
      cur.y = ry / len;
      cur.z = rz / len;
      cur.w = rw / len;
      outQuat.x = cur.x;
      outQuat.y = cur.y;
      outQuat.z = cur.z;
      outQuat.w = cur.w;
      return outQuat;
    },

    /**
     * Synchronize stored bone quaternion without damping (e.g. right after Mixamo override).
     * @param {string} key
     * @param {{ x: number, y: number, z: number, w: number }} currentQuat
     */
    sync(key, currentQuat) {
      let cur = state.get(key);
      if (!cur) {
        cur = { x: 0, y: 0, z: 0, w: 1 };
        state.set(key, cur);
      }
      writeNorm(currentQuat, cur);
    },

    clear() {
      state.clear();
    },
  };
}

/**
 * Combine text-derived viseme weights with the live speaker RMS mouth envelope.
 * Closes the mouth cleanly during silences whenever `hasLiveAudio` is true.
 * @param {{ aa: number, ih: number, ou: number, ee: number, oh: number } | null} speechSample
 * @param {number} mouthLevel 0..1 envelope from speaker SSE
 * @param {boolean} hasLiveAudio
 * @param {number} elapsed Seconds
 */
export function computeAudioLipSync(speechSample, mouthLevel, hasLiveAudio, elapsed) {
  const lvl = Math.max(0, Math.min(1, Number(mouthLevel) || 0));
  if (hasLiveAudio && lvl <= 0.025) {
    return { aa: 0, ih: 0, ou: 0, ee: 0, oh: 0 };
  }
  const gain = hasLiveAudio ? Math.min(1.15, 0.22 + lvl * 1.25) : 1.0;
  if (speechSample) {
    return {
      aa: Math.min(1, speechSample.aa * 0.90 * gain),
      ih: Math.min(1, speechSample.ih * 0.85 * gain),
      ou: Math.min(1, speechSample.ou * 0.85 * gain),
      ee: Math.min(1, speechSample.ee * 0.85 * gain),
      oh: Math.min(1, speechSample.oh * 0.85 * gain),
    };
  }
  const pauseGate = hasLiveAudio ? 1 : (Math.sin(elapsed * 2.1) > -0.68 ? 1 : 0.15);
  const env = Math.max(0, (Math.sin(elapsed * 11.4) * 0.55 + Math.sin(elapsed * 19.2) * 0.35 + 0.32) * pauseGate);
  return {
    aa: Math.min(1, env * 0.85 * gain),
    ih: Math.min(1, Math.max(0, Math.sin(elapsed * 7.8)) * 0.32 * pauseGate * gain),
    ou: Math.min(1, Math.max(0, Math.cos(elapsed * 5.9)) * 0.24 * pauseGate * gain),
    ee: Math.min(1, Math.max(0, Math.sin(elapsed * 9.3 + 1.1)) * 0.22 * pauseGate * gain),
    oh: Math.min(1, Math.max(0, Math.cos(elapsed * 4.7 + 0.5)) * 0.20 * pauseGate * gain),
  };
}

export const SUSTAINED_ACTIONS = new Set([
  "dance",
  "fight",
  "run",
  "pushup",
  "sit",
  "stretch",
  "aim",
]);

/**
 * Extends sustained physical actions while the speaker is actively speaking so
 * the character never stops dancing/fighting mid-explanation.
 * @param {{ action: string, nowMs: number, activeUntilMs: number, maxUntilMs: number, orbState: string }} opts
 */
export function computeActionWindow({ action, nowMs, activeUntilMs, maxUntilMs, orbState }) {
  if (!action || !SUSTAINED_ACTIONS.has(action) || orbState !== "speaking") {
    return activeUntilMs;
  }
  return Math.min(maxUntilMs, Math.max(activeUntilMs, nowMs + 1150));
}
