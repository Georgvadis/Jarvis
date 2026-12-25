// Curated Mixamo / VRMA clip catalog and rotation helper for AvatarModel3D.

export const CORE_PREWARM_TAGS = ["jump", "dance", "wave", "sit", "fight", "flip"];

export const ACTION_DURATIONS = {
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

export function buildCuratedAnimMap(data) {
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

/**
 * Picks the next clip for `action`, avoiding back-to-back repeats when alternatives exist,
 * and suggests an uncached variant to preload in the background.
 */
export function pickNextClip(action, candidates, cache, lastClipByAction, rng = Math.random) {
  const preferredPool = action === "sit" || action === "run" || action === "pushup" || action === "flip" || action === "aim" || action === "stretch"
    ? candidates.slice(0, 3)
    : candidates;
  const prevFile = lastClipByAction[action] || "";
  const altCached = preferredPool.find((f) => f !== prevFile && cache.has(f));
  const anyCached = preferredPool.find((f) => cache.has(f));
  const uncachedPool = preferredPool.filter((f) => f !== prevFile && !cache.has(f));
  const picked = altCached || anyCached || (uncachedPool.length
    ? uncachedPool[Math.floor(rng() * uncachedPool.length)]
    : preferredPool[Math.floor(rng() * preferredPool.length)]);
  const nextPreload = preferredPool.length > 1
    ? preferredPool.find((f) => f !== picked && !cache.has(f)) || ""
    : "";
  return { picked, nextPreload };
}
