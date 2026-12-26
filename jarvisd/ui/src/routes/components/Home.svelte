<script>
  import { onMount, tick } from "svelte";
  import AvatarOrb3D from "#components/AvatarOrb3D/AvatarOrb3D.svelte";
  import { onAvatar3DChange, resolveAvatar3DMeta } from "#helpers/avatar3d.js";
  import { api, icon, toast } from "#helpers/core.js";
  import { profilePath } from "#helpers/paths.js";
  import { activity, fmtClock, refreshActivity, runActivityNext, runScenario, stopActivityItem, summarizeActivity } from "#state/activity.js";
  import { getPanel } from "#state/panelContext.js";
  import { S, journal, readOrb, reload, speaker } from "#state/panelState.js";

  const BASE_SCENES = [
    { id: "morning", label: "Утро", hint: "Джаз · бодро" },
    { id: "work", label: "Работа", hint: "Фокус · Lo-Fi" },
    { id: "evening", label: "Вечер", hint: "Уют · мягкий свет" },
    { id: "sleep", label: "Сон", hint: "Океан · 20 мин" },
  ];

  const FALLBACK_AMBIENTS = [
    { id: "rain", name: "Дождь", kind: "ambient" },
    { id: "fireplace", name: "Камин", kind: "ambient" },
    { id: "ocean", name: "Океан", kind: "ambient" },
    { id: "white", name: "Белый шум", kind: "ambient" },
    { id: "lofi", name: "Lo-Fi Radio", kind: "radio" },
    { id: "jazz", name: "Jazz Radio", kind: "radio" },
    { id: "chill", name: "Space Chill", kind: "radio" },
  ];

  const COLOR_RGB = {
    1: "217, 155, 112",
    2: "148, 214, 176",
    3: "226, 184, 109",
    4: "235, 158, 150",
    5: "156, 196, 242",
    6: "192, 174, 236",
  };

  const synced3dProfiles = new Set();
  let AvatarModel3DCmp = $state.raw(null);
  let avatar3dFailed = $state(false);
  let avatar3dTick = $state(0);

  const { poll, onPoll } = getPanel();
  let profiles = $state.raw(S.profiles || []);
  let activeProfile = $state.raw(S.profiles.find((p) => p.id === S.active) || S.profiles[0] || null);
  let orbState = $state(readOrb().state);
  let switchDir = $state("");
  let isTalking = $state(Boolean(S.speaker?.talking));
  let avatarAction = $state(S.avatar_action || null);
  let stageFx = $state(S.stage_fx || null);
  let mouthLevel = $state(Number(S.speaker?.mouth) || 0);
  let speakerEmotion = $state(String(S.speaker?.face_emotion || ""));
  let lastAnswer = $state({ key: "", text: "" });
  let dismissedBubbleKey = $state("");
  let isMobile = $state(false);

  // Режим нижней панели: null | "chat" | "room"
  let mode = $state(null);
  let roomTab = $state("ambient"); // ambient | timers | scenes | heroes
  let draft = $state("");
  let chatInputEl = $state();
  let chatScrollEl = $state();
  let busy = $state("");
  let pcBusy = $state("");
  let draggingVol = $state(false);
  let localVol = $state(typeof $activity.ambient?.volume === "number" ? $activity.ambient.volume : 70);
  let waveCanvas = $state();
  let speechCloudEl = $state();
  let headScreen = { x: 720, y: 220 };
  let lastBubbleX = -9999;
  let lastBubbleY = -9999;

  let avatar3dMeta = $derived.by(() => {
    void avatar3dTick;
    return resolveAvatar3DMeta(activeProfile);
  });
  let isFullStage = $derived(Boolean(avatar3dMeta?.enabled && avatar3dMeta?.frame === "full" && !avatar3dFailed));

  $effect(() => {
    if (isFullStage && !AvatarModel3DCmp) {
      import("#components/AvatarOrb3D/AvatarModel3D.svelte")
        .then((m) => { AvatarModel3DCmp = m.default; })
        .catch(() => { avatar3dFailed = true; });
    }
  });

  $effect(() => {
    const pid = activeProfile?.id;
    const meta = avatar3dMeta;
    if (!pid || !meta?.enabled) return;
    if (activeProfile.avatar_3d_frame || activeProfile.avatar_3d_url || synced3dProfiles.has(pid)) return;
    synced3dProfiles.add(pid);
    api("PUT", "/api/profile", {
      ...activeProfile,
      avatar_3d_frame: meta.frame || "waist",
      avatar_3d_toon: meta.toon !== false,
      avatar_3d_roam: meta.roam !== false,
    })
      .then(() => reload())
      .catch(() => {});
  });

  let heroRgb = $derived(COLOR_RGB[Number(activeProfile?.color || 1)] || COLOR_RGB[1]);
  let amb = $derived($activity.ambient || {});
  let ambActive = $derived(amb.active || "");
  let fireplaceOn = $derived(ambActive === "fireplace");
  let ambPresets = $derived(
    (amb.presets?.length ? amb.presets : FALLBACK_AMBIENTS)
      .slice()
      .sort((a, b) => (a.id === "fireplace" ? -1 : b.id === "fireplace" ? 1 : 0))
  );
  let ambActiveObj = $derived(ambPresets.find((p) => p.id === ambActive) || null);
  let sleepS = $derived(Number(amb.sleep_s || 0));
  let activeSleep = $derived(sleepS > 0 ? Math.round(sleepS / 60) : 0);
  let displayVol = $derived(draggingVol ? localVol : (typeof amb.volume === "number" ? amb.volume : localVol));

  let focusRunning = $derived(Boolean($activity.focus?.running));
  let focusRem = $derived(Number($activity.focus?.remaining_s || 0));
  let activeTimers = $derived(Array.isArray($activity.timers) ? $activity.timers : []);
  let liveItems = $derived(summarizeActivity($activity));
  let nonAmbientLive = $derived(liveItems.filter((i) => i.id !== "ambient"));
  let hasPc = $derived(Boolean($speaker?.settings?.pc_agent_url?.trim()));

  let hasLiveWhisper = $derived(Boolean(ambActive || activeTimers.length || focusRunning || nonAmbientLive.length));
  let isLiveAnswerStreaming = $derived(
    Boolean(Array.isArray(journal) && journal[0]?.live && String(journal[0]?.answer || "").trim())
  );
  let showComicBubble = $derived(
    mode !== "chat"
      && mode !== "room"
      && (orbState === "thinking" || (Boolean(lastAnswer.text) && lastAnswer.key !== dismissedBubbleKey))
  );

  let chatMessages = $derived.by(() => {
    const list = Array.isArray(journal) ? journal : [];
    const out = [];
    for (const turn of list.slice(0, 24).reverse()) {
      if (turn?.route === "ложное срабатывание" && !turn?.text) continue;
      const id = String(turn.id ?? turn.ts ?? out.length);
      if (turn?.text) out.push({ key: "u:" + id, role: "user", text: String(turn.text) });
      if (turn?.answer) out.push({ key: "b:" + id, role: "bot", text: String(turn.answer) });
      else if (turn?.error) out.push({ key: "e:" + id, role: "error", text: String(turn.error) });
    }
    return out;
  });

  function readLastAnswer() {
    const list = Array.isArray(journal) ? journal : [];
    for (const turn of list) {
      if (turn?.route === "ложное срабатывание") continue;
      if (turn?.answer && String(turn.answer).trim()) {
        return { key: String(turn.id ?? turn.ts ?? ""), text: String(turn.answer).trim() };
      }
    }
    return { key: "", text: "" };
  }

  function applySpeechPos() {
    const el = speechCloudEl;
    if (!el || typeof window === "undefined" || !isFullStage) return;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const cx = Math.round(Math.max(140, Math.min(vw - 140, headScreen.x)));
    const cy = Math.round(Math.max(88, Math.min(vh - 180, headScreen.y - 16)));
    if (Math.hypot(cx - lastBubbleX, cy - lastBubbleY) < 3) return;
    lastBubbleX = cx;
    lastBubbleY = cy;
    el.style.left = `${cx}px`;
    el.style.top = `${cy}px`;
  }

  function updateHeadPos(x, y) {
    headScreen.x = x;
    headScreen.y = y;
    applySpeechPos();
  }

  $effect(() => {
    if (speechCloudEl && showComicBubble) applySpeechPos();
  });

  $effect(() => {
    if (mode === "chat" && chatScrollEl) {
      void chatMessages.length;
      requestAnimationFrame(() => {
        if (chatScrollEl) chatScrollEl.scrollTop = chatScrollEl.scrollHeight;
      });
    }
  });

  // Живая звуковая волна над нижними иконками, когда включён голос
  $effect(() => {
    const c = waveCanvas;
    if (!c) return;
    const ctx = c.getContext("2d");
    if (!ctx) return;
    const reduceMotion = window.matchMedia?.("(prefers-reduced-motion: reduce)")?.matches;
    let raf = 0;
    let disposed = false;
    const start = performance.now();

    const draw = (now) => {
      if (disposed) return;
      const w = c.width;
      const h = c.height;
      ctx.clearRect(0, 0, w, h);
      const activeVoice = isTalking || orbState === "listening" || orbState === "speaking";
      if (activeVoice) {
        const t = reduceMotion ? 0.5 : (now - start) * 0.008;
        const amp = orbState === "speaking"
          ? 7 + Math.max(0.25, mouthLevel) * 11
          : 12;
        const grad = ctx.createLinearGradient(0, 0, w, 0);
        const rgb = orbState === "listening" || isTalking ? "226, 92, 84" : heroRgb;
        grad.addColorStop(0, `rgba(${rgb}, 0)`);
        grad.addColorStop(0.5, `rgba(${rgb}, 0.92)`);
        grad.addColorStop(1, `rgba(${rgb}, 0)`);
        ctx.strokeStyle = grad;
        ctx.lineWidth = 2;
        ctx.lineCap = "round";
        ctx.beginPath();
        for (let px = 0; px <= w; px += 4) {
          const env = Math.sin((px / w) * Math.PI);
          const y = h * 0.5 + Math.sin(px * 0.045 + t) * amp * env * (0.65 + 0.35 * Math.cos(px * 0.02 - t * 1.4));
          if (px === 0) ctx.moveTo(px, y);
          else ctx.lineTo(px, y);
        }
        ctx.stroke();
      }
      if (!reduceMotion && !document.hidden && activeVoice) {
        raf = requestAnimationFrame(draw);
      }
    };
    draw(performance.now());
    return () => {
      disposed = true;
      cancelAnimationFrame(raf);
    };
  });

  onMount(() => {
    const offPoll = onPoll(refresh);
    const offAvatar3D = onAvatar3DChange((pid) => {
      if (!pid || pid === activeProfile?.id) {
        avatar3dFailed = false;
        avatar3dTick += 1;
      }
    });
    const mq = window.matchMedia("(max-width: 860px)");
    isMobile = mq.matches;
    const onMq = (e) => { isMobile = e.matches; };
    mq.addEventListener("change", onMq);
    refresh();
    return () => {
      offPoll();
      offAvatar3D();
      mq.removeEventListener("change", onMq);
    };
  });

  function refresh() {
    profiles = S.profiles || [];
    activeProfile = profiles.find((p) => p.id === S.active) || profiles[0] || null;
    isTalking = Boolean(S.speaker?.talking);
    orbState = readOrb().state;
    avatarAction = S.avatar_action || null;
    stageFx = S.stage_fx || null;
    mouthLevel = Number(S.speaker?.mouth) || 0;
    speakerEmotion = String(S.speaker?.face_emotion || "");
    const nextAns = readLastAnswer();
    if (nextAns.key !== lastAnswer.key || nextAns.text !== lastAnswer.text) {
      lastAnswer = nextAns;
    }
  }

  function toggleMode(next) {
    mode = mode === next ? null : next;
    if (mode === "chat") {
      tick().then(() => chatInputEl?.focus());
    }
  }

  function closeMode() {
    mode = null;
  }

  function cycleProfile(delta) {
    if (profiles.length < 2 || busy) return;
    const idx = profiles.findIndex((p) => p.id === activeProfile?.id);
    const next = profiles[(idx + delta + profiles.length) % profiles.length];
    void switchProfile(next, delta > 0 ? "right" : "left");
  }

  function handleKeydown(event) {
    const tag = event.target?.tagName;
    const typing = tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || event.target?.isContentEditable;
    if (event.key === "Escape") {
      if (mode) {
        mode = null;
        event.target?.blur?.();
      }
      return;
    }
    if (!typing && !event.metaKey && !event.ctrlKey && !event.altKey) {
      if (event.key === "/") {
        event.preventDefault();
        mode = "chat";
        tick().then(() => chatInputEl?.focus());
      } else if (event.key === "ArrowLeft") {
        event.preventDefault();
        cycleProfile(-1);
      } else if (event.key === "ArrowRight") {
        event.preventDefault();
        cycleProfile(1);
      }
    }
  }

  async function sendChat(event) {
    event?.preventDefault();
    const text = draft.trim();
    if (!text || busy) return;
    busy = "say";
    draft = "";
    try {
      await api("POST", "/api/say", { text, speak: true });
      await poll();
    } catch (e) {
      toast(e.message, true);
    } finally {
      busy = "";
    }
  }

  async function toggleTalk() {
    if (busy) return;
    busy = "talk";
    const stopping = isTalking;
    try {
      await api("POST", stopping ? "/api/stop" : "/api/talk");
      if (!stopping) toast("Слушаю…");
      else await refreshActivity();
    } catch (e) {
      toast(e.message, true);
    } finally {
      busy = "";
    }
  }

  async function stopAll() {
    if (busy) return;
    busy = "stopall";
    try {
      await api("POST", "/api/stop", {});
      await refreshActivity();
      toast("Остановлено");
    } catch (e) {
      toast(e.message, true);
    } finally {
      busy = "";
    }
  }

  async function toggleAmbient(id) {
    if (busy) return;
    busy = "amb:" + id;
    const next = ambActive === id ? "" : id;
    try {
      await api("POST", "/api/ambient", { id: next });
      await refreshActivity();
      if (!next) toast("Фон и радио выключены");
    } catch (e) {
      toast(e.message, true);
    } finally {
      busy = "";
    }
  }

  async function saveAmbientVol(val) {
    try {
      await api("POST", "/api/ambient", { volume: val });
      await refreshActivity();
    } catch (e) {
      toast(e.message, true);
    }
  }

  async function setSleep(mins) {
    if (busy) return;
    busy = "sleep:" + mins;
    try {
      await api("POST", "/api/ambient", { sleep_min: mins });
      await refreshActivity();
      toast(mins ? `Таймер сна: ${mins} мин` : "Таймер сна снят");
    } catch (e) {
      toast(e.message, true);
    } finally {
      busy = "";
    }
  }

  async function quickTimer(minutes) {
    if (busy) return;
    busy = "t:" + minutes;
    try {
      await api("POST", "/api/schedule/timer", { minutes, label: `Таймер ${minutes}м` });
      await refreshActivity();
      toast(`Таймер на ${minutes} мин`);
    } catch (e) {
      toast(e.message, true);
    } finally {
      busy = "";
    }
  }

  async function cancelTimer(id) {
    if (busy) return;
    busy = "ct:" + id;
    try {
      await api("DELETE", `/api/schedule/timer/${encodeURIComponent(id)}`);
      await refreshActivity();
      toast("Таймер снят");
    } catch (e) {
      toast(e.message, true);
    } finally {
      busy = "";
    }
  }

  async function toggleFocus() {
    if (busy) return;
    busy = "focus";
    try {
      const res = await api("POST", "/api/focus", { minutes: focusRunning ? 0 : 25 });
      await refreshActivity();
      toast(res.running ? "Фокус 25 мин запущен" : "Фокус остановлен");
    } catch (e) {
      toast(e.message, true);
    } finally {
      busy = "";
    }
  }

  async function runBriefing() {
    if (busy) return;
    busy = "briefing";
    try {
      await api("POST", "/api/briefing", { speak: true });
      toast("Озвучиваю брифинг");
    } catch (e) {
      toast(e.message, true);
    } finally {
      busy = "";
    }
  }

  async function triggerScene(id) {
    if (busy) return;
    busy = "sc:" + id;
    try {
      await runScenario(id);
    } finally {
      busy = "";
    }
  }

  async function switchProfile(p, dir = "pop") {
    if (!p || p.id === activeProfile?.id || busy) return;
    busy = "sw:" + p.id;
    switchDir = dir;
    try {
      await api("POST", "/api/active", { id: p.id });
      await reload();
      refresh();
      toast(`Активен: ${p.name}`);
    } catch (e) {
      toast(e.message, true);
    } finally {
      busy = "";
    }
  }

  async function pcCmd(action) {
    if (pcBusy) return;
    pcBusy = action;
    try {
      if (action === "screen") {
        const res = await api("POST", "/api/pc/screen", { question: "Кратко опиши, что сейчас на экране." });
        toast(res.text || "Экран проанализирован");
      } else if (action === "clip_speak") {
        await api("POST", "/api/pc/clipboard", { speak: true });
        toast("Озвучиваю буфер ПК");
      } else {
        const res = await api("POST", "/api/pc/action", { action });
        toast(res.message || "Выполнено на ПК");
      }
    } catch (e) {
      toast(e.message, true);
    } finally {
      pcBusy = "";
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div class="home-stage" class:lit={fireplaceOn} style:--hero-rgb={heroRgb}>
  <div class="home-wall-glow" aria-hidden="true"></div>
  <div class="home-floor" aria-hidden="true"></div>

  <!-- Тихий статус в правом верхнем углу — виден только когда что-то активно -->
  {#if hasLiveWhisper}
    <div class="home-live-whisper" aria-label="Активные процессы">
      <span class="home-whisper-dot" aria-hidden="true"></span>
      {#if ambActiveObj}
        <span>{ambActiveObj.name}</span>
      {/if}
      {#if activeTimers.length}
        <span class="tabular-nums">{fmtClock(activeTimers[0].remaining_s)}</span>
      {:else if focusRunning}
        <span class="tabular-nums">Фокус {fmtClock(focusRem)}</span>
      {:else if !ambActiveObj && nonAmbientLive.length}
        <span>{nonAmbientLive[0].title}</span>
      {/if}
      <button type="button" class="home-whisper-stop" disabled={busy === "stopall"} onclick={stopAll}>Стоп</button>
    </div>
  {/if}

  <!-- Сцена с 3D-персонажем или орбом (мягко приподнимается, когда открыт Чат или Комната) -->
  <div class="home-actor-wrap" class:is-full-stage={isFullStage} class:stage-lifted={Boolean(mode)}>
    {#if isFullStage}
      {#key `${activeProfile?.id || "default"}:${avatar3dMeta?.url || ""}:${avatar3dMeta?.updatedAt || 0}`}
        {#if AvatarModel3DCmp}
          <AvatarModel3DCmp
            profile={activeProfile}
            {orbState}
            size={320}
            meta={avatar3dMeta}
            roam={avatar3dMeta?.roam !== false && !mode}
            fullStage={true}
            roamBounds={{ min: -0.95, max: 0.95 }}
            {avatarAction}
            {stageFx}
            speechText={lastAnswer.text}
            {mouthLevel}
            {speakerEmotion}
            musicPlaying={Boolean(ambActive || liveItems.some((i) => i.id === "music"))}
            promptFocused={mode === "chat"}
            isNight={Boolean(S.settings?.night_now)}
            title=""
            onheadpos={updateHeadPos}
            onclick={() => { if (!mode) void toggleTalk(); }}
            onerror={() => { avatar3dFailed = true; }}
          />
        {/if}
      {/key}
    {:else}
      <div class="home-orb-center">
        {#key activeProfile?.id || "default"}
          <AvatarOrb3D
            profile={activeProfile}
            {orbState}
            {switchDir}
            {avatarAction}
            {stageFx}
            speechText={lastAnswer.text}
            {mouthLevel}
            {speakerEmotion}
            size={isMobile ? 186 : 256}
            title={isTalking ? "Остановить" : "Нажмите, чтобы поговорить"}
            onclick={toggleTalk}
          />
        {/key}
        {#if !mode}
          <span class="home-hero-name">{activeProfile?.name || "Jarvis"}</span>
        {/if}
      </div>
    {/if}
  </div>

  <!-- Безрамочная реплика над головой / под орбом -->
  {#if showComicBubble}
    <button
      type="button"
      class="home-caption"
      class:is-head-tracked={isFullStage}
      bind:this={speechCloudEl}
      onclick={() => toggleMode("chat")}
      aria-live="polite"
    >
      {#if orbState === "thinking" && !isLiveAnswerStreaming}
        <span class="home-thinking-dots" aria-label="Думает"><i></i><i></i><i></i></span>
      {:else}
        <span>{lastAnswer.text}</span>
      {/if}
    </button>
    {#if orbState !== "thinking" || isLiveAnswerStreaming}
      <button
        type="button"
        class="home-caption-dismiss"
        aria-label="Скрыть реплику"
        onclick={() => { dismissedBubbleKey = lastAnswer.key; }}
      >{@html icon("x")}</button>
    {/if}
  {/if}

  <!-- Живая звуковая волна над нижними иконками в режиме голоса -->
  <canvas
    class="home-voice-wave"
    class:show={isTalking || orbState === "listening" || orbState === "speaking"}
    bind:this={waveCanvas}
    width="460"
    height="44"
    aria-hidden="true"
  ></canvas>

  <!-- Безрамочное раскрытие снизу: ЧАТ -->
  {#if mode === "chat"}
    <!-- svelte-ignore a11y_click_events_have_key_events a11y_no_static_element_interactions -->
    <div class="home-bottom-overlay" onclick={closeMode}>
      <div class="home-chat-stage" onclick={(e) => e.stopPropagation()}>
        <div class="home-chat-feed thin-scroll" bind:this={chatScrollEl}>
          {#if chatMessages.length}
            {#each chatMessages as m (m.key)}
              <div class={"home-chat-line " + m.role}>{m.text}</div>
            {/each}
          {:else}
            <div class="home-chat-line user">Спросите что угодно у {activeProfile?.name || "Jarvis"}</div>
          {/if}
        </div>
        <form class="home-chat-form" onsubmit={sendChat}>
          <input
            bind:this={chatInputEl}
            type="text"
            bind:value={draft}
            placeholder={`Написать ${activeProfile?.name || "Jarvis"}…`}
            aria-label="Сообщение"
            autocomplete="off"
          />
          <button
            type="submit"
            class="home-chat-send"
            disabled={!draft.trim() || busy === "say"}
            aria-label="Отправить"
          >
            {@html icon("send")}
          </button>
        </form>
      </div>
    </div>
  {/if}

  <!-- Безрамочное раскрытие снизу: КОМНАТА -->
  {#if mode === "room"}
    <!-- svelte-ignore a11y_click_events_have_key_events a11y_no_static_element_interactions -->
    <div class="home-bottom-overlay" onclick={closeMode}>
      <div class="home-room-stage" onclick={(e) => e.stopPropagation()}>
        <div class="home-room-tabs" role="tablist" aria-label="Управление комнатой">
          <button type="button" role="tab" aria-selected={roomTab === "ambient"} class="home-rtab" class:on={roomTab === "ambient"} onclick={() => { roomTab = "ambient"; }}>Уют</button>
          <button type="button" role="tab" aria-selected={roomTab === "timers"} class="home-rtab" class:on={roomTab === "timers"} onclick={() => { roomTab = "timers"; }}>Таймеры</button>
          <button type="button" role="tab" aria-selected={roomTab === "scenes"} class="home-rtab" class:on={roomTab === "scenes"} onclick={() => { roomTab = "scenes"; }}>Сценарии</button>
          <button type="button" role="tab" aria-selected={roomTab === "heroes"} class="home-rtab" class:on={roomTab === "heroes"} onclick={() => { roomTab = "heroes"; }}>Герои</button>
        </div>

        {#if roomTab === "ambient"}
          <div class="home-room-choices">
            {#each ambPresets as item, i (item.id)}
              <button
                type="button"
                class="home-rword"
                class:on={ambActive === item.id}
                style:--r-delay={`${i * 25}ms`}
                disabled={Boolean(busy)}
                onclick={() => toggleAmbient(item.id)}
              >
                {#if ambActive === item.id}<span class="home-rdot" aria-hidden="true"></span>{/if}
                <span>{item.name}</span>
              </button>
            {/each}
          </div>
          <div class="home-room-subrow">
            <label class="home-vol-wrap">
              <span class="home-sub-lbl tabular-nums">Громкость {displayVol}%</span>
              <input
                type="range"
                min="0"
                max="100"
                value={displayVol}
                oninput={(e) => { draggingVol = true; localVol = Number(e.currentTarget.value); }}
                onchange={(e) => { draggingVol = false; void saveAmbientVol(Number(e.currentTarget.value)); }}
              />
            </label>
            <div class="home-sleep-row">
              <span class="home-sub-lbl">Сон:</span>
              {#each [0, 15, 30, 60] as m (m)}
                <button
                  type="button"
                  class="home-mini-opt"
                  class:on={activeSleep === m}
                  disabled={Boolean(busy)}
                  onclick={() => setSleep(m)}
                >{m === 0 ? "Выкл" : `${m}м`}</button>
              {/each}
            </div>
          </div>
        {:else if roomTab === "timers"}
          <div class="home-room-choices">
            {#each [5, 15, 30] as m, i (m)}
              <button type="button" class="home-rword" style:--r-delay={`${i * 30}ms`} disabled={Boolean(busy)} onclick={() => quickTimer(m)}>
                <span>+ {m} мин</span>
              </button>
            {/each}
          </div>
          {#if activeTimers.length || nonAmbientLive.length}
            <div class="home-room-active-list">
              {#each activeTimers as t (t.id)}
                <div class="home-active-row">
                  <span>{t.label}</span>
                  <span class="tabular-nums home-active-val">{fmtClock(t.remaining_s)}</span>
                  <button type="button" class="home-mini-opt" aria-label="Снять таймер" onclick={() => cancelTimer(t.id)}>{@html icon("x")}</button>
                </div>
              {/each}
              {#each nonAmbientLive as item (item.id)}
                <div class="home-active-row">
                  <a href={item.href} class="home-active-link">{item.title}</a>
                  {#if item.canNext}
                    <button type="button" class="home-mini-opt" onclick={() => void runActivityNext(item)}>Далее</button>
                  {/if}
                  <button type="button" class="home-mini-opt danger" onclick={() => void stopActivityItem(item)}>Стоп</button>
                </div>
              {/each}
            </div>
          {/if}
          <div class="home-room-subrow">
            {#if hasPc}
              <button type="button" class="home-mini-opt" disabled={Boolean(pcBusy)} onclick={() => pcCmd("screen")}>Экран ПК</button>
              <button type="button" class="home-mini-opt" disabled={Boolean(pcBusy)} onclick={() => pcCmd("clip_speak")}>Буфер</button>
              <button type="button" class="home-mini-opt" disabled={Boolean(pcBusy)} onclick={() => pcCmd("media_play_pause")}>Медиа</button>
              <button type="button" class="home-mini-opt" disabled={Boolean(pcBusy)} onclick={() => pcCmd("lock_screen")}>Блок</button>
            {:else}
              <a href="/speaker?tab=integrations" class="home-mini-opt">Подключить ПК-компаньон →</a>
            {/if}
            <a href="/studio?tab=schedule" class="home-mini-opt">Расписание →</a>
          </div>
        {:else if roomTab === "scenes"}
          <div class="home-room-choices">
            <button type="button" class="home-rword" class:on={focusRunning} disabled={busy === "focus"} onclick={toggleFocus}>
              {#if focusRunning}<span class="home-rdot" aria-hidden="true"></span>{/if}
              <span>{focusRunning ? `Фокус ${fmtClock(focusRem)}` : "Фокус 25м"}</span>
            </button>
            <button type="button" class="home-rword" disabled={busy === "briefing"} onclick={runBriefing}>
              <span>Брифинг</span>
            </button>
            {#each BASE_SCENES as sc, i (sc.id)}
              <button type="button" class="home-rword" style:--r-delay={`${(i + 2) * 25}ms`} disabled={Boolean(busy)} onclick={() => triggerScene(sc.id)}>
                <span>{sc.label}</span>
              </button>
            {/each}
            {#each $activity.custom_scenarios || [] as sc (sc.id)}
              <button type="button" class="home-rword" disabled={Boolean(busy)} onclick={() => triggerScene(sc.id)}>
                <span>{sc.name}</span>
              </button>
            {/each}
          </div>
        {:else}
          <div class="home-room-choices">
            {#each profiles as p, i (p.id)}
              <button
                type="button"
                class="home-rword"
                class:on={p.id === activeProfile?.id}
                style:--r-delay={`${i * 30}ms`}
                disabled={Boolean(busy)}
                onclick={() => switchProfile(p, "pop")}
              >
                {#if p.id === activeProfile?.id}<span class="home-rdot" aria-hidden="true"></span>{/if}
                <span>{p.name}</span>
              </button>
            {/each}
          </div>
          <div class="home-room-subrow">
            {#if activeProfile}
              <a href={profilePath(activeProfile.id)} class="home-mini-opt">Настроить «{activeProfile.name}» →</a>
            {/if}
            <a href={profilePath("new")} class="home-mini-opt">+ Новый герой</a>
          </div>
        {/if}
      </div>
    </div>
  {/if}

  <!-- 3 живые анимированные кнопки снизу (без рамок) -->
  <div class="home-dock" role="toolbar" aria-label="Основные действия">
    <button
      type="button"
      class="home-act home-act-chat"
      class:on={mode === "chat"}
      aria-pressed={mode === "chat"}
      aria-label="Чат"
      onclick={() => toggleMode("chat")}
    >
      <span class="ic-chat" aria-hidden="true"><i></i><i></i><i></i></span>
      <span class="home-act-label">Чат</span>
    </button>

    <button
      type="button"
      class="home-act home-act-voice"
      class:live={isTalking}
      disabled={busy === "talk"}
      aria-pressed={isTalking}
      aria-label={isTalking ? "Остановить" : "Голос"}
      onclick={toggleTalk}
    >
      <span class="ic-voice" aria-hidden="true"><i></i><i></i><i></i><i></i><i></i></span>
      <span class="home-act-label">{isTalking ? "Слушаю" : "Голос"}</span>
    </button>

    <button
      type="button"
      class="home-act home-act-room"
      class:on={mode === "room"}
      aria-pressed={mode === "room"}
      aria-label="Комната"
      onclick={() => toggleMode("room")}
    >
      <span class="ic-room" aria-hidden="true"><i></i><i></i><i></i><i></i></span>
      <span class="home-act-label">Комната</span>
    </button>
  </div>
</div>

<style>
  .home-stage {
    position: fixed;
    inset: 0;
    overflow: hidden;
    background: var(--bg-window, #131210);
    --home-fg: var(--fg-primary, #f4f1ea);
    --home-fg2: #a8a298;
    --home-sep: rgba(255, 248, 240, 0.10);
    --home-fade-mid: rgba(14, 13, 11, 0.72);
    --home-fade-end: rgba(14, 13, 11, 0.94);
  }
  :global(:root[data-theme="light"]) .home-stage {
    background: var(--bg-stage, #f3f0e8);
    --home-fg: #1d1c19;
    --home-fg2: #4c4943;
    --home-sep: rgba(28, 25, 23, 0.12);
    --home-fade-mid: rgba(243, 240, 232, 0.80);
    --home-fade-end: rgba(243, 240, 232, 0.96);
  }

  .home-wall-glow {
    position: absolute;
    inset: 0;
    pointer-events: none;
    background: radial-gradient(620px 440px at 50% 44%, rgba(var(--hero-rgb) / 0.13) 0%, transparent 72%);
    transition: background 500ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  .home-stage.lit .home-wall-glow {
    background:
      radial-gradient(760px 480px at 50% 56%, rgba(232, 142, 74, 0.24) 0%, transparent 72%),
      radial-gradient(960px 360px at 50% 86%, rgba(232, 118, 54, 0.14) 0%, transparent 66%);
  }

  .home-floor {
    position: absolute;
    left: -10%;
    right: -10%;
    bottom: 0;
    height: 34%;
    background: linear-gradient(180deg, transparent 0%, rgba(var(--hero-rgb) / 0.04) 2%, rgba(24, 22, 20, 0.65) 3%, rgba(15, 14, 13, 0.92) 100%);
    border-top: 1px solid var(--home-sep);
    pointer-events: none;
    overflow: hidden;
  }
  :global(:root[data-theme="light"]) .home-floor {
    background: linear-gradient(180deg, transparent 0%, rgba(var(--hero-rgb) / 0.05) 2%, rgba(232, 227, 217, 0.72) 3%, rgba(222, 216, 204, 0.92) 100%);
  }
  .home-floor::before {
    content: "";
    position: absolute;
    inset: 0;
    background-image:
      linear-gradient(to right, rgba(255, 248, 240, 0.045) 1px, transparent 1px),
      linear-gradient(to bottom, rgba(255, 248, 240, 0.045) 1px, transparent 1px);
    background-size: 72px 44px;
    transform: perspective(360px) rotateX(62deg) scale(1.8);
    transform-origin: center top;
    opacity: 0.7;
  }
  :global(:root[data-theme="light"]) .home-floor::before {
    background-image:
      linear-gradient(to right, rgba(28, 25, 23, 0.065) 1px, transparent 1px),
      linear-gradient(to bottom, rgba(28, 25, 23, 0.065) 1px, transparent 1px);
  }

  /* Тихий статус справа сверху */
  .home-live-whisper {
    position: fixed;
    top: 22px;
    right: 26px;
    z-index: 42;
    display: inline-flex;
    align-items: center;
    gap: 10px;
    font-size: 12.5px;
    color: var(--home-fg2);
  }
  .home-whisper-dot {
    width: 6px;
    height: 6px;
    border-radius: 999px;
    background: rgb(var(--hero-rgb));
    box-shadow: 0 0 8px rgba(var(--hero-rgb) / 0.9);
  }
  .home-whisper-stop {
    border: 0;
    background: transparent;
    padding: 2px 4px;
    font-size: 12px;
    color: var(--status-danger, #e25c54);
    cursor: pointer;
    opacity: 0.85;
  }
  .home-whisper-stop:hover { opacity: 1; }

  /* Сцена персонажа (поднимается при открытии Чата / Комнаты, чтобы текст не перекрывал ноги) */
  .home-actor-wrap {
    position: fixed;
    inset: 0;
    z-index: 12;
    display: flex;
    align-items: center;
    justify-content: center;
    transition: transform 380ms cubic-bezier(0.22, 1, 0.36, 1), opacity 320ms ease;
    will-change: transform;
  }
  .home-actor-wrap.stage-lifted {
    transform: translateY(-64px) scale(0.92);
    opacity: 0.82;
  }
  .home-orb-center {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 16px;
    transform: translateY(-18px);
  }
  .home-hero-name {
    font-size: 13px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--home-fg2);
  }

  /* Безрамочная реплика */
  .home-caption {
    position: fixed;
    left: 50%;
    bottom: 122px;
    transform: translateX(-50%);
    z-index: 28;
    max-width: min(360px, 82vw);
    padding: 0 6px 8px;
    border: 0;
    border-bottom: 1px solid rgba(var(--hero-rgb) / 0.42);
    background: transparent;
    color: var(--home-fg);
    font-size: 13.5px;
    line-height: 1.44;
    text-align: center;
    cursor: pointer;
  }
  .home-caption.is-head-tracked {
    bottom: auto;
    transform: translate(-50%, -100%);
    transition: left 90ms linear, top 90ms linear;
  }
  .home-caption-dismiss {
    position: fixed;
    top: 62px;
    right: 22px;
    z-index: 29;
    width: 28px;
    height: 28px;
    border: 0;
    border-radius: 999px;
    background: transparent;
    color: var(--home-fg2);
    display: grid;
    place-items: center;
    cursor: pointer;
  }
  .home-caption-dismiss:hover { color: var(--home-fg); }
  .home-thinking-dots {
    display: inline-flex;
    gap: 5px;
    padding: 4px 0;
  }
  .home-thinking-dots i {
    width: 5px;
    height: 5px;
    border-radius: 999px;
    background: rgb(var(--hero-rgb));
    animation: chat-wave 1s ease-in-out infinite;
  }
  .home-thinking-dots i:nth-child(2) { animation-delay: 0.15s; }
  .home-thinking-dots i:nth-child(3) { animation-delay: 0.30s; }

  /* Живая звуковая волна */
  .home-voice-wave {
    position: fixed;
    left: 50%;
    bottom: 88px;
    transform: translateX(-50%);
    width: min(460px, 86vw);
    height: 44px;
    pointer-events: none;
    z-index: 30;
    opacity: 0;
    transition: opacity 260ms ease;
  }
  .home-voice-wave.show { opacity: 1; }

  /* Нижнее раскрытие (Чат / Комната) */
  .home-bottom-overlay {
    position: fixed;
    inset: 0;
    z-index: 44;
    background: linear-gradient(180deg, transparent 0%, var(--home-fade-mid) 46%, var(--home-fade-end) 100%);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: flex-end;
    padding: 0 24px 104px;
    animation: home-fade 220ms ease;
  }

  .home-room-stage {
    width: min(620px, 94vw);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 20px;
    animation: home-rise 280ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  .home-room-tabs {
    display: flex;
    gap: 24px;
    flex-wrap: wrap;
    justify-content: center;
  }
  .home-rtab {
    position: relative;
    border: 0;
    background: transparent;
    padding: 0 0 6px;
    font-size: 12px;
    font-weight: 500;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--home-fg2);
    cursor: pointer;
    transition: color 180ms ease;
  }
  .home-rtab:hover,
  .home-rtab.on { color: var(--home-fg); }
  .home-rtab.on::after {
    content: "";
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 1.5px;
    background: rgb(var(--hero-rgb));
  }

  .home-room-choices {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 12px 26px;
  }
  .home-rword {
    border: 0;
    background: transparent;
    font-size: clamp(19px, 2.5vw, 26px);
    font-weight: 450;
    letter-spacing: -0.02em;
    color: var(--home-fg2);
    padding: 2px 4px;
    display: inline-flex;
    align-items: center;
    gap: 10px;
    cursor: pointer;
    transition: color 180ms ease, transform 200ms cubic-bezier(0.22, 1, 0.36, 1);
    animation: home-rise 280ms cubic-bezier(0.22, 1, 0.36, 1) both;
    animation-delay: var(--r-delay, 0ms);
  }
  .home-rword:hover { color: var(--home-fg); transform: translateY(-2px); }
  .home-rword.on { color: var(--home-fg); font-weight: 500; }
  .home-rdot {
    width: 6px;
    height: 6px;
    border-radius: 999px;
    background: rgb(var(--hero-rgb));
    box-shadow: 0 0 10px rgb(var(--hero-rgb));
  }

  .home-room-subrow {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: 12px 20px;
    padding-top: 8px;
    border-top: 1px solid var(--home-sep);
    width: min(540px, 100%);
  }
  .home-vol-wrap {
    display: inline-flex;
    align-items: center;
    gap: 10px;
  }
  .home-vol-wrap input[type="range"] {
    width: 110px;
    accent-color: rgb(var(--hero-rgb));
  }
  .home-sleep-row {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }
  .home-sub-lbl {
    font-size: 12px;
    color: var(--home-fg2);
  }
  .home-mini-opt {
    border: 0;
    background: transparent;
    color: var(--home-fg2);
    font-size: 12.5px;
    padding: 3px 6px;
    border-radius: 6px;
    cursor: pointer;
    text-decoration: none;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    transition: color 150ms ease;
  }
  .home-mini-opt:hover,
  .home-mini-opt.on { color: var(--home-fg); }
  .home-mini-opt.on { border-bottom: 1.5px solid rgb(var(--hero-rgb)); border-radius: 0; }
  .home-mini-opt.danger { color: var(--status-danger, #e25c54); }
  .home-mini-opt :global(.ic) { width: 14px; height: 14px; }

  .home-room-active-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
    width: min(400px, 100%);
  }
  .home-active-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 6px 4px;
    border-bottom: 1px solid var(--home-sep);
    font-size: 13px;
    color: var(--home-fg);
  }
  .home-active-link {
    color: inherit;
    text-decoration: none;
    flex: 1;
  }
  .home-active-val {
    color: rgb(var(--hero-rgb));
    font-weight: 500;
  }

  /* Безрамочный ЧАТ */
  .home-chat-stage {
    width: min(540px, 92vw);
    display: flex;
    flex-direction: column;
    gap: 12px;
    animation: home-rise 260ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  .home-chat-feed {
    max-height: min(42vh, 300px);
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 16px 4px 6px;
    -webkit-mask-image: linear-gradient(180deg, transparent 0%, #000 22%, #000 100%);
    mask-image: linear-gradient(180deg, transparent 0%, #000 22%, #000 100%);
  }
  .home-chat-line {
    font-size: 14.5px;
    line-height: 1.48;
    text-align: center;
    color: var(--home-fg);
    overflow-wrap: anywhere;
  }
  .home-chat-line.user {
    color: var(--home-fg2);
    font-size: 13px;
  }
  .home-chat-line.error {
    color: var(--status-danger, #e25c54);
    font-size: 13px;
  }
  .home-chat-form {
    display: flex;
    align-items: center;
    gap: 8px;
    border-bottom: 1px solid rgba(var(--hero-rgb) / 0.5);
    padding-bottom: 6px;
  }
  .home-chat-form input[type="text"],
  .home-chat-form input {
    flex: 1;
    min-width: 0;
    border: 0 !important;
    border-radius: 0 !important;
    background: transparent !important;
    box-shadow: none !important;
    padding: 8px 4px;
    font-size: 15.5px;
    text-align: center;
    color: var(--home-fg);
    outline: none !important;
    -webkit-appearance: none;
    appearance: none;
  }
  .home-chat-form input::placeholder { color: var(--home-fg2); }
  .home-chat-send {
    width: 32px;
    height: 32px;
    border: 0;
    background: transparent;
    color: var(--home-fg2);
    display: grid;
    place-items: center;
    cursor: pointer;
  }
  .home-chat-send:not(:disabled):hover { color: var(--home-fg); }
  .home-chat-send:disabled { opacity: 0.35; cursor: default; }

  /* 3 живые анимированные кнопки снизу */
  .home-dock {
    position: fixed;
    bottom: calc(22px + env(safe-area-inset-bottom));
    left: 50%;
    transform: translateX(-50%);
    z-index: 62;
    display: flex;
    align-items: center;
    gap: 34px;
    transition: opacity 220ms ease, transform 240ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  :global(#app.gallery-open) .home-dock,
  :global(#app.gallery-open) .home-live-whisper {
    opacity: 0;
    pointer-events: none;
  }

  .home-act {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 7px;
    padding: 8px 14px 6px;
    border: 0;
    background: transparent;
    color: var(--home-fg2);
    cursor: pointer;
    transition: color 200ms ease, transform 220ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  .home-act:hover { color: var(--home-fg); transform: translateY(-2px); }
  .home-act:active { transform: scale(0.92); }
  .home-act.on { color: var(--home-fg); }
  .home-act::before {
    content: "";
    position: absolute;
    left: 50%;
    bottom: -6px;
    width: 68px;
    height: 22px;
    transform: translateX(-50%) scale(0.5);
    border-radius: 999px;
    background: radial-gradient(ellipse, rgba(var(--hero-rgb) / 0.44) 0%, transparent 72%);
    opacity: 0;
    pointer-events: none;
    transition: opacity 260ms ease, transform 300ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  .home-act.on::before { opacity: 1; transform: translateX(-50%) scale(1.1); }
  .home-act.live::before {
    background: radial-gradient(ellipse, rgba(226, 92, 84, 0.5) 0%, transparent 72%);
    opacity: 1;
    transform: translateX(-50%) scale(1.25);
  }
  .home-act-label {
    font-size: 11px;
    font-weight: 500;
    letter-spacing: 0.05em;
    text-transform: uppercase;
  }
  .home-act:hover .home-act-label,
  .home-act.on .home-act-label {
    letter-spacing: 0.07em;
  }

  /* ЧАТ: 3 живые точки */
  .ic-chat { width: 28px; height: 22px; display: flex; align-items: center; justify-content: center; gap: 4.5px; }
  .ic-chat i { width: 5px; height: 5px; border-radius: 999px; background: currentColor; transition: all 240ms cubic-bezier(0.22, 1, 0.36, 1); }
  .home-act-chat:hover .ic-chat i:nth-child(1) { transform: translateY(-3px); }
  .home-act-chat:hover .ic-chat i:nth-child(2) { transform: translateY(1px); }
  .home-act-chat:hover .ic-chat i:nth-child(3) { transform: translateY(-2px); }
  .home-act-chat.on .ic-chat i {
    background: rgb(var(--hero-rgb));
    box-shadow: 0 0 10px rgba(var(--hero-rgb) / 0.8);
    animation: chat-wave 1.1s ease-in-out infinite;
  }
  .home-act-chat.on .ic-chat i:nth-child(2) { animation-delay: 0.16s; }
  .home-act-chat.on .ic-chat i:nth-child(3) { animation-delay: 0.32s; }

  /* ГОЛОС: 5 полос эквалайзера */
  .ic-voice { width: 30px; height: 22px; display: flex; align-items: center; justify-content: center; gap: 3px; }
  .ic-voice i { width: 2.5px; border-radius: 999px; background: currentColor; transition: all 220ms cubic-bezier(0.22, 1, 0.36, 1); }
  .ic-voice i:nth-child(1) { height: 7px; }
  .ic-voice i:nth-child(2) { height: 14px; }
  .ic-voice i:nth-child(3) { height: 20px; }
  .ic-voice i:nth-child(4) { height: 12px; }
  .ic-voice i:nth-child(5) { height: 6px; }
  .home-act-voice:hover .ic-voice i { animation: eq-hover 0.9s ease-in-out infinite alternate; }
  .home-act-voice.live { color: var(--status-danger, #e25c54); }
  .home-act-voice.live .ic-voice i {
    background: var(--status-danger, #e25c54);
    box-shadow: 0 0 10px rgba(226, 92, 84, 0.7);
    animation: eq-live 0.46s ease-in-out infinite alternate;
  }
  .home-act-voice.live .ic-voice i:nth-child(2) { animation-delay: 0.08s; }
  .home-act-voice.live .ic-voice i:nth-child(3) { animation-delay: 0.16s; }

  /* КОМНАТА: 4 точки → ромб-компас */
  .ic-room { position: relative; width: 22px; height: 22px; transition: transform 360ms cubic-bezier(0.22, 1, 0.36, 1); }
  .ic-room i { position: absolute; width: 5.5px; height: 5.5px; border-radius: 1.5px; background: currentColor; transition: all 320ms cubic-bezier(0.22, 1, 0.36, 1); }
  .ic-room i:nth-child(1) { top: 2px; left: 2px; }
  .ic-room i:nth-child(2) { top: 2px; right: 2px; }
  .ic-room i:nth-child(3) { bottom: 2px; left: 2px; }
  .ic-room i:nth-child(4) { bottom: 2px; right: 2px; }
  .home-act-room:hover .ic-room,
  .home-act-room.on .ic-room { transform: rotate(45deg) scale(1.08); }
  .home-act-room.on .ic-room i {
    background: rgb(var(--hero-rgb));
    box-shadow: 0 0 9px rgba(var(--hero-rgb) / 0.78);
    border-radius: 999px;
  }

  @keyframes chat-wave { 0%, 100% { transform: translateY(0); } 50% { transform: translateY(-4px) scale(1.16); } }
  @keyframes eq-hover { from { transform: scaleY(0.65); } to { transform: scaleY(1.15); } }
  @keyframes eq-live { from { height: 5px; } to { height: 22px; } }
  @keyframes home-fade { from { opacity: 0; } to { opacity: 1; } }
  @keyframes home-rise { from { opacity: 0; transform: translateY(14px); } to { opacity: 1; transform: translateY(0); } }

  @media (max-width: 640px) {
    .home-dock { gap: 22px; }
    .home-actor-wrap.stage-lifted {
      transform: translateY(-88px) scale(0.84);
    }
    .home-bottom-overlay { padding: 0 18px 98px; }
    .home-room-choices { gap: 10px 18px; }
    .home-live-whisper { top: 20px; right: 16px; font-size: 12px; }
  }
  @media (prefers-reduced-motion: reduce) {
    .home-act-chat.on .ic-chat i,
    .home-act-voice.live .ic-voice i,
    .home-thinking-dots i { animation: none !important; }
  }
</style>
