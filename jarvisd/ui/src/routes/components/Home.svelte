<script>
  import { onMount, tick } from "svelte";
  import AvatarOrb3D from "#components/AvatarOrb3D/AvatarOrb3D.svelte";
  import { onAvatar3DChange, resolveAvatar3DMeta } from "#helpers/avatar3d.js";
  import { api, icon, toast } from "#helpers/core.js";
  import { profilePath } from "#helpers/paths.js";
  import { activity, fmtClock, refreshActivity, runActivityNext, runScenario, stopActivityItem, summarizeActivity } from "#state/activity.js";
  import { getPanel } from "#state/panelContext.js";
  import { S, journal, readOrb, reload, speaker } from "#state/panelState.js";
  import HomeAmbient from "./HomeAmbient/HomeAmbient.svelte";
  import HomeChat from "./HomeChat/HomeChat.svelte";
  import FloatingWidget from "./FloatingWidget.svelte";
  import { readOverview } from "./HomeOverview/overview.js";

  const BASE_SCENES = [
    { id: "morning", label: "Утро", hint: "Джаз · бодрый старт", ic: "sun" },
    { id: "work", label: "Работа", hint: "Фокус · тихий Lo-Fi", ic: "briefcase" },
    { id: "evening", label: "Вечер", hint: "Уют · мягкий свет", ic: "coffee" },
    { id: "sleep", label: "Сон", hint: "Океан · таймер 20м", ic: "moon" },
  ];

  const dateFmt = new Intl.DateTimeFormat("ru-RU", { weekday: "long", day: "numeric", month: "long" });
  const timeFmt = new Intl.DateTimeFormat("ru-RU", { hour: "2-digit", minute: "2-digit" });

  function posRadial(node, pos) {
    const apply = (p) => {
      if (!p) return;
      node.style.left = `${p.x}px`;
      node.style.top = `${p.y}px`;
    };
    apply(pos);
    return { update: apply };
  }

  const synced3dProfiles = new Set();
  let AvatarModel3DCmp = $state.raw(null);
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

  function portalToBody(node) {
    if (typeof document !== "undefined") {
      document.body.appendChild(node);
    }
    return {
      destroy() {
        if (node.parentNode) node.parentNode.removeChild(node);
      },
    };
  }

  function portalIf(node, enabled) {
    const parent = node.parentNode;
    const next = node.nextSibling;
    const apply = (on) => {
      if (typeof document === "undefined") return;
      if (on) {
        if (node.parentNode !== document.body) document.body.appendChild(node);
      } else if (parent && node.parentNode !== parent) {
        parent.insertBefore(node, next);
      }
    };
    apply(enabled);
    return {
      update(on) {
        apply(on);
      },
      destroy() {
        if (node.parentNode === document.body) document.body.removeChild(node);
      },
    };
  }

  const { poll, onPoll } = getPanel();
  let overview = $state.raw(readOverview(S));
  let profiles = $state.raw(S.profiles || []);
  let activeProfile = $state.raw(S.profiles.find((p) => p.id === S.active) || S.profiles[0] || null);
  let chat = $state();
  let now = $state(new Date());

  // Независимые плавающие интерактивные виджеты (drag + resize + z-index)
  let openWidgets = $state({ ambient: false, tools: false, chat: false, scenes: false });
  let widgetOrder = $state([]);
  let leftPanel = $derived(openWidgets.ambient ? "ambient" : openWidgets.tools ? "tools" : null);
  let rightPanel = $derived(openWidgets.chat ? "chat" : openWidgets.scenes ? "scenes" : null);
  let chatExpanded = $state(false);
  let quickDraft = $state("");
  let busy = $state("");
  let pcBusy = $state("");
  let isMobile = $state(false);
  let orbState = $state(readOrb().state);
  let switchDir = $state("");
  let lastAnswer = $state({ key: "", text: "" });
  let dismissedBubbleKey = $state("");
  let orbitBloomed = $state(false);
  let bloomTimer = null;
  let lastWheelAt = 0;
  let promptOpen = $state(false);
  let quickInputEl = $state();

  let isBloomActive = $derived(orbitBloomed || Boolean(leftPanel || rightPanel) || isMobile);
  let isPromptExpanded = $derived(promptOpen || quickDraft.trim().length > 0);

  let isLiveAnswerStreaming = $derived(
    Boolean(Array.isArray(journal) && journal[0]?.live && String(journal[0]?.answer || "").trim()),
  );

  let showComicBubble = $derived(
    rightPanel !== "chat"
      && (orbState === "thinking" || (Boolean(lastAnswer.text) && lastAnswer.key !== dismissedBubbleKey)),
  );

  function readLastAnswer() {
    const list = Array.isArray(journal) ? journal : [];
    for (const turn of list) {
      if (turn?.route === "ложное срабатывание") continue;
      if (turn?.answer && String(turn.answer).trim()) {
        const text = String(turn.answer).trim();
        return { key: String(turn.id ?? turn.ts ?? ""), text };
      }
    }
    return { key: "", text: "" };
  }

  let hasMusicLive = $derived(liveItems.some((i) => i.id === "music"));
  let activeLedColor = $derived.by(() => {
    const raw = String(activeProfile?.led?.color || "").trim();
    if (/^#[a-f\d]{6}$/i.test(raw)) return raw;
    const fallbacks = { 1: "#d99b70", 2: "#94d6b0", 3: "#e2b86d", 4: "#eb9e96", 5: "#9cc4f2", 6: "#c0aeec" };
    return fallbacks[Number(activeProfile?.color || 1)] || "#d99b70";
  });
  let ambActive = $derived($activity.ambient?.active || "");
  let fireplaceOn = $derived(ambActive === "fireplace");
  let focusRunning = $derived(Boolean($activity.focus?.running));
  let focusRem = $derived(Number($activity.focus?.remaining_s || 0));
  let isTalking = $state(Boolean(S.speaker?.talking));
  let hasPc = $derived(Boolean($speaker?.settings?.pc_agent_url?.trim()));

  let liveItems = $derived(summarizeActivity($activity));
  let nonAmbientLive = $derived(liveItems.filter((i) => i.id !== "ambient"));
  let activeTimers = $derived(Array.isArray($activity.timers) ? $activity.timers : []);
  let anyActive = $derived(Boolean(liveItems.length || isTalking));

  let neighborProfiles = $derived(
    profiles.filter((p) => p.id !== activeProfile?.id).slice(0, 4),
  );
  let leftNeighbors = $derived(neighborProfiles.filter((_, i) => i % 2 === 0));
  let rightNeighbors = $derived(neighborProfiles.filter((_, i) => i % 2 === 1));

  let clockText = $derived(timeFmt.format(now));
  let dateText = $derived(dateFmt.format(now));
  let avatar3dTick = $state(0);
  let avatar3dFailed = $state(false);
  let avatarAction = $state(S.avatar_action || null);
  let stageFx = $state(S.stage_fx || null);
  let mouthLevel = $state(Number(S.speaker?.mouth) || 0);
  let speakerEmotion = $state(String(S.speaker?.face_emotion || ""));
  let radialOpen = $state(false);
  let radialPos = $state({ x: 50, y: 50 });
  let waveCanvas = $state();
  let stageWrapEl = $state();
  let speechCloudEl = $state();
  let lastGlanceDir = $state(0);
  let glanceTimer = null;
  let headScreen = { x: 720, y: 220 };
  let avatar3dMeta = $derived.by(() => {
    void avatar3dTick;
    return resolveAvatar3DMeta(activeProfile);
  });
  let isFullStage = $derived(Boolean(avatar3dMeta?.enabled && avatar3dMeta?.frame === "full" && !avatar3dFailed));
  let dockLifted = $derived(Boolean(anyActive || ambActive || liveItems.length || isTalking || orbState === "listening" || orbState === "thinking" || orbState === "speaking"));

  let bubbleSide = "right";
  let lastBubbleX = -9999;
  let lastBubbleY = -9999;

  function applySpeechPos() {
    const el = speechCloudEl;
    if (!el || typeof window === "undefined") return;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    if (bubbleSide === "right" && headScreen.x > vw * 0.62) {
      bubbleSide = "left";
    } else if (bubbleSide === "left" && headScreen.x < vw * 0.48) {
      bubbleSide = "right";
    }
    const flipLeft = bubbleSide === "left";
    const offset = isMobile ? 72 : 138;
    const x = Math.round(flipLeft
      ? Math.max(220, Math.min(vw - 24, headScreen.x - offset))
      : Math.max(24, Math.min(vw - 336, headScreen.x + offset)));
    const y = Math.round(Math.max(58, Math.min(vh - 180, headScreen.y - 18)));
    if (Math.hypot(x - lastBubbleX, y - lastBubbleY) < 3 && el.dataset.side === bubbleSide) {
      return;
    }
    lastBubbleX = x;
    lastBubbleY = y;
    el.style.left = `${x}px`;
    el.style.top = `${y}px`;
    el.dataset.side = bubbleSide;
  }

  function updateHeadPos(x, y) {
    headScreen.x = x;
    headScreen.y = y;
    applySpeechPos();
  }

  $effect(() => {
    if (speechCloudEl && showComicBubble) applySpeechPos();
  });
  let roamBounds = $derived(
    leftPanel && rightPanel
      ? { min: -0.22, max: 0.22 }
      : rightPanel
        ? { min: -0.95, max: 0.12 }
        : leftPanel
          ? { min: -0.12, max: 0.95 }
          : { min: -0.95, max: 0.95 },
  );

  function openRadialAt(event) {
    if (!event) {
      radialPos = { x: window.innerWidth * 0.5, y: window.innerHeight * 0.5 };
      radialOpen = true;
      return;
    }
    const vw = typeof window !== "undefined" ? window.innerWidth : 1440;
    const vh = typeof window !== "undefined" ? window.innerHeight : 900;
    const px = Math.max(132, Math.min(vw - 132, event.clientX));
    const py = Math.max(132, Math.min(vh - 132, event.clientY));
    radialPos = { x: px, y: py };
    radialOpen = true;
  }

  $effect(() => {
    if (!isFullStage || typeof window === "undefined") return;
    const onGlobalContextMenu = (e) => {
      e.preventDefault();
      if (e.target?.closest?.(".fw-window, .orbital-quick-form, input, textarea, select")) return;
      openRadialAt(e);
    };
    window.addEventListener("contextmenu", onGlobalContextMenu);
    return () => window.removeEventListener("contextmenu", onGlobalContextMenu);
  });

  function closeRadial() {
    radialOpen = false;
  }

  function nextProfile() {
    if (!neighborProfiles.length) return;
    void switchProfile(neighborProfiles[0], "pop");
    radialOpen = false;
  }

  $effect(() => {
    const c = waveCanvas;
    if (!c || !isFullStage) return;
    const ctx = c.getContext("2d");
    if (!ctx) return;
    const reduceMotion = window.matchMedia?.("(prefers-reduced-motion: reduce)")?.matches;
    let raf = 0;
    let disposed = false;
    const start = performance.now();
    const COLOR_RGB = {
      1: "217, 155, 112",
      2: "148, 214, 176",
      3: "226, 184, 109",
      4: "235, 158, 150",
      5: "156, 196, 242",
      6: "192, 174, 236",
    };

    const draw = (now) => {
      if (disposed) return;
      const t = reduceMotion ? 0.5 : (now - start) * 0.001;
      const w = c.width;
      const h = c.height;
      const rgb = COLOR_RGB[Number(activeProfile?.color || 1)] || COLOR_RGB[1];
      const activeVoice = orbState === "speaking" || orbState === "listening" || isTalking;
      const amp = orbState === "speaking"
        ? 4.0 + Math.max(0.25, mouthLevel) * 9.0
        : activeVoice
          ? 9.5
          : promptOpen
            ? 4.5
            : 3.0;
      const speed = activeVoice ? 8.0 : 2.1;

      ctx.clearRect(0, 0, w, h);
      ctx.save();
      ctx.lineCap = "round";
      ctx.lineWidth = activeVoice ? 2.4 : 1.8;
      const g = ctx.createLinearGradient(0, 0, w, 0);
      g.addColorStop(0, `rgba(${rgb}, 0)`);
      g.addColorStop(0.5, `rgba(${rgb}, 0.95)`);
      g.addColorStop(1, `rgba(${rgb}, 0)`);
      ctx.strokeStyle = g;
      ctx.beginPath();
      for (let x = 0; x <= w; x += 4) {
        const env = Math.sin((x / w) * Math.PI);
        const y = h * 0.5 + Math.sin(x * 0.065 + t * speed) * amp * env * (0.65 + 0.35 * Math.cos(x * 0.03 - t * 3.1));
        if (x === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();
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
  let arcTagline = $derived.by(() => {
    const raw = (activeProfile?.tagline || "").trim();
    if (!raw) return "";
    return raw.length > 44 ? raw.slice(0, 43).trimEnd() + "…" : raw;
  });

  onMount(() => {
    const offPoll = onPoll(refresh);
    const offAvatar3D = onAvatar3DChange((pid) => {
      if (!pid || pid === activeProfile?.id) {
        avatar3dFailed = false;
        avatar3dTick += 1;
      }
    });
    const onOpenPrompt = () => { void openPrompt(); };
    window.addEventListener("jarvis:open-prompt", onOpenPrompt);
    const clockTimer = setInterval(() => { now = new Date(); }, 15000);
    const mq = window.matchMedia("(max-width: 860px)");
    isMobile = mq.matches;
    const onMq = (e) => { isMobile = e.matches; };
    mq.addEventListener("change", onMq);
    return () => {
      offPoll();
      offAvatar3D();
      window.removeEventListener("jarvis:open-prompt", onOpenPrompt);
      clearInterval(clockTimer);
      if (bloomTimer) clearTimeout(bloomTimer);
      mq.removeEventListener("change", onMq);
    };
  });

  function refresh() {
    overview = readOverview(S);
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
    chat?.refresh();
  }

  function openBloom() {
    if (bloomTimer) {
      clearTimeout(bloomTimer);
      bloomTimer = null;
    }
    orbitBloomed = true;
  }

  function closeBloomSoon() {
    if (bloomTimer) clearTimeout(bloomTimer);
    bloomTimer = setTimeout(() => {
      orbitBloomed = false;
      bloomTimer = null;
    }, 240);
  }

  function cycleProfile(delta) {
    if (profiles.length < 2 || busy) return;
    const idx = profiles.findIndex((p) => p.id === activeProfile?.id);
    const next = profiles[(idx + delta + profiles.length) % profiles.length];
    void switchProfile(next, delta > 0 ? "right" : "left");
  }

  function handleOrbitWheel(event) {
    if (isMobile || profiles.length < 2) return;
    const mag = Math.abs(event.deltaY) + Math.abs(event.deltaX);
    if (mag < 12) return;
    event.preventDefault();
    const nowTs = Date.now();
    if (nowTs - lastWheelAt < 420 || busy) return;
    lastWheelAt = nowTs;
    const delta = (Math.abs(event.deltaY) >= Math.abs(event.deltaX) ? event.deltaY : event.deltaX) > 0 ? 1 : -1;
    cycleProfile(delta);
  }

  async function openPrompt() {
    promptOpen = true;
    await tick();
    quickInputEl?.focus();
  }

  function handleKeydown(event) {
    const tag = event.target?.tagName;
    const typing = tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || event.target?.isContentEditable;
    if (event.key === "Escape") {
      if (radialOpen) {
        radialOpen = false;
        return;
      }
      if (promptOpen && !quickDraft.trim()) {
        promptOpen = false;
        event.target?.blur?.();
        return;
      }
      if (widgetOrder.length) {
        closeWidget(widgetOrder[widgetOrder.length - 1]);
      }
      return;
    }
    if (!typing && !event.metaKey && !event.ctrlKey && !event.altKey) {
      if (event.key === "/") {
        event.preventDefault();
        void openPrompt();
      } else if (event.key === "ArrowLeft") {
        event.preventDefault();
        cycleProfile(-1);
      } else if (event.key === "ArrowRight") {
        event.preventDefault();
        cycleProfile(1);
      }
    }
  }

  function focusWidget(id) {
    widgetOrder = [...widgetOrder.filter((k) => k !== id), id];
  }

  function closeWidget(id) {
    openWidgets = { ...openWidgets, [id]: false };
    widgetOrder = widgetOrder.filter((k) => k !== id);
    if (id === "chat") chatExpanded = false;
  }

  function toggleWidget(id) {
    if (openWidgets[id]) {
      closeWidget(id);
      return;
    }
    if (isMobile) {
      openWidgets = { ambient: false, tools: false, chat: false, scenes: false, [id]: true };
      widgetOrder = [id];
    } else {
      openWidgets = { ...openWidgets, [id]: true };
      focusWidget(id);
      lastGlanceDir = id === "ambient" || id === "tools" ? -1 : 1;
      if (glanceTimer) clearTimeout(glanceTimer);
      glanceTimer = setTimeout(() => { lastGlanceDir = 0; glanceTimer = null; }, 1400);
    }
  }

  function widgetZ(id) {
    const idx = widgetOrder.indexOf(id);
    return 40 + (idx >= 0 ? idx * 2 : 0);
  }

  function toggleLeft(id) {
    toggleWidget(id);
  }

  function toggleRight(id) {
    toggleWidget(id);
  }

  async function sendQuick(event) {
    event?.preventDefault();
    const text = quickDraft.trim();
    if (!text || busy) return;
    busy = "say";
    try {
      quickDraft = "";
      promptOpen = false;
      rightPanel = "chat";
      if (isMobile) leftPanel = null;
      await api("POST", "/api/say", { text, speak: true });
      await poll();
    } catch (e) {
      toast(e.message, true);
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

<div class="orbital-home" class:lit={fireplaceOn}>
  <!-- Верхняя тихая строка контекста комнаты (без шума CPU/GPU на главной) -->
  <div class="orbital-meta-row">
    <div class="hearth-horizon-pill" aria-label="Статус комнаты">
      <span class="dot" class:on={overview.micOnline} class:off={!overview.micOnline} id="home-dot"></span>
      <span id="home-sub">{overview.micOnline ? "На связи" : "Микрофон выкл"}</span>
      <span class="sep">·</span>
      <span class="tabular-nums">{clockText}</span>
      {#if ambActive}
        <span class="sep">·</span>
        <span class="horizon-item">{@html icon("flame")}<span>Уют</span></span>
      {/if}
      {#if activeTimers.length}
        <span class="sep">·</span>
        <span class="horizon-item tabular-nums">{@html icon("clock")}<span>{fmtClock(activeTimers[0].remaining_s)}</span></span>
      {:else if focusRunning}
        <span class="sep">·</span>
        <span class="horizon-item tabular-nums">{@html icon("bolt")}<span>{fmtClock(focusRem)}</span></span>
      {/if}
      <span class="sep horizon-led-sep">·</span>
      <span class="horizon-led" title="Цвет LED-кольца" style:background={activeLedColor} style:box-shadow={`0 0 8px ${activeLedColor}`}></span>
    </div>
  </div>

  <!-- Постоянно центрированный ассистент ИЛИ полноэкранная живая сцена для режима «Рост» -->
  <section class="orbital-hero" class:is-full-stage={isFullStage} aria-label="Активный ассистент">
    {#if isFullStage}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="living-stage-wrap" bind:this={stageWrapEl} use:portalToBody onkeydown={(e) => { if (e.key === "Escape") closeRadial(); }}>
        {#key `${activeProfile?.id || "default"}:${avatar3dMeta?.url || ""}:${avatar3dMeta?.updatedAt || 0}`}
          {#if AvatarModel3DCmp}
            <AvatarModel3DCmp
              profile={activeProfile}
              {orbState}
              size={320}
              meta={avatar3dMeta}
              roam={avatar3dMeta?.roam !== false}
              fullStage={true}
              {roamBounds}
              {avatarAction}
              {stageFx}
              speechText={lastAnswer.text}
              {mouthLevel}
              {speakerEmotion}
              musicPlaying={Boolean(ambActive || liveItems.some((i) => i.id === "music"))}
              promptFocused={isPromptExpanded}
              isNight={Boolean(S.settings?.night_now)}
              glanceDir={lastGlanceDir}
              title=""
              oncontextmenu={openRadialAt}
              onheadpos={updateHeadPos}
              onclick={(e) => {
                if (radialOpen) {
                  closeRadial();
                  return;
                }
                if (isMobile) openRadialAt(e);
              }}
              onerror={() => { avatar3dFailed = true; }}
            />
          {/if}
        {/key}

        {#if radialOpen}
          <button type="button" class="radial-backdrop" use:portalToBody aria-label="Закрыть меню" onclick={closeRadial}></button>
          <div
            class="radial-menu open"
            use:portalToBody
            use:posRadial={radialPos}
            role="menu"
            aria-label="Радиальный компас"
          >
            <button type="button" class="radial-petal radial-petal-1 glass-over-media" onclick={() => { closeRadial(); toggleLeft("ambient"); }}>
              {@html icon("flame")}<span>Уют</span>
            </button>
            <button type="button" class="radial-petal radial-petal-2 glass-over-media" onclick={() => { closeRadial(); toggleRight("chat"); }}>
              {@html icon("send")}<span>Диалог</span>
            </button>
            <button type="button" class="radial-petal radial-petal-3 glass-over-media" onclick={() => { closeRadial(); toggleRight("scenes"); }}>
              {@html icon("sparkles")}<span>Сцены</span>
            </button>
            <button type="button" class="radial-petal radial-petal-4 glass-over-media" onclick={nextProfile}>
              {@html icon("users")}<span>Герои</span>
            </button>
            <button type="button" class="radial-petal radial-petal-5 glass-over-media" onclick={() => { closeRadial(); toggleLeft("tools"); }}>
              {@html icon("clock")}<span>Таймер</span>
            </button>
            <button
              type="button"
              class="radial-core"
              class:live={isTalking}
              onclick={() => { closeRadial(); toggleTalk(); }}
              title={isTalking ? "Остановить" : "Говорить"}
              aria-label={isTalking ? "Остановить" : "Говорить"}
            >
              {@html icon(isTalking ? "stop" : "mic", isTalking ? "solid" : "")}
            </button>
          </div>
        {/if}

        {#if showComicBubble}
          <div class="living-speech-cloud" bind:this={speechCloudEl} use:portalToBody role="status" aria-live="polite">
            <button
              type="button"
              class="speech-cloud-body"
              onclick={() => toggleRight("chat")}
            >
              {#if orbState === "thinking" && !isLiveAnswerStreaming}
                <span class="comic-dots" aria-label="Думает"><i></i><i></i><i></i></span>
              {:else}
                {#if orbState === "speaking" || isLiveAnswerStreaming}
                  <span class="caption-live-row"><span class="caption-live-dot" aria-hidden="true"></span><span>Говорит</span></span>
                {/if}
                <p class="speech-cloud-text">{lastAnswer.text}</p>
              {/if}
            </button>
            {#if orbState !== "thinking" || isLiveAnswerStreaming}
              <div class="caption-chips" role="group" aria-label="Контекстные действия">
                {#if hasMusicLive}
                  <a href="/player" class="caption-chip">{@html icon("music")}<span>Медиа</span></a>
                {/if}
                {#if activeTimers.length}
                  <button type="button" class="caption-chip tabular-nums" onclick={() => toggleLeft("tools")}>{@html icon("clock")}<span>{fmtClock(activeTimers[0].remaining_s)}</span></button>
                {/if}
                {#if ambActive}
                  <button type="button" class="caption-chip" onclick={() => toggleLeft("ambient")}>{@html icon("flame")}<span>Атмосфера</span></button>
                {/if}
                <button type="button" class="caption-chip ghost" onclick={() => toggleRight("chat")}>{@html icon("send")}<span>Диалог</span></button>
              </div>
              <button
                type="button"
                class="speech-cloud-close"
                aria-label="Скрыть реплику"
                onclick={(e) => { e.stopPropagation(); dismissedBubbleKey = lastAnswer.key; }}
              >{@html icon("x")}</button>
            {/if}
          </div>
        {/if}
      </div>

      <!-- Магнитные грани экрана (десктоп): портал в body, чтобы position: fixed всегда привязывался к окну -->
      {#if !isMobile}
        <div class="mag-edges-portal" use:portalToBody>
          <div class="mag-edge left" aria-label="Уют и таймеры">
            <span class="mag-line" aria-hidden="true"></span>
            <div class="mag-rail glass-over-media">
              <button type="button" class="mag-item" class:on={openWidgets.ambient} onclick={() => toggleWidget("ambient")}>
                {@html icon("flame")}<span>Уют</span>
                {#if ambActive}<span class="sdot ok"></span>{/if}
              </button>
              <button type="button" class="mag-item" class:on={openWidgets.tools} onclick={() => toggleWidget("tools")}>
                {@html icon("clock")}<span>Таймеры</span>
              </button>
            </div>
          </div>

          <div class="mag-edge right" aria-label="Диалог и сценарии">
            <span class="mag-line" aria-hidden="true"></span>
            <div class="mag-rail glass-over-media">
              <button type="button" class="mag-item" class:on={openWidgets.chat} onclick={() => toggleWidget("chat")}>
                {@html icon("send")}<span>Диалог</span>
              </button>
              <button type="button" class="mag-item" class:on={openWidgets.scenes} onclick={() => toggleWidget("scenes")}>
                {@html icon("sparkles")}<span>Сцены</span>
              </button>
            </div>
          </div>

          <div class="mag-edge top" aria-label="Персонажи">
            <span class="mag-line" aria-hidden="true"></span>
            <div class="mag-rail mag-top-rail glass-over-media">
              {#each profiles as p (p.id)}
                <button
                  type="button"
                  class="mag-item mag-hero"
                  class:on={p.id === activeProfile?.id}
                  disabled={Boolean(busy)}
                  onclick={() => switchProfile(p, "pop")}
                >
                  <span class={"sdot c" + (p.color || 1)} class:ok={p.id === activeProfile?.id}></span>
                  <span>{p.name}</span>
                </button>
              {/each}
              <a class="mag-item" href={profilePath("new")} title="Новый ассистент" aria-label="Новый ассистент">
                {@html icon("plus")}
              </a>
              {#if anyActive}
                <button type="button" class="mag-item danger-soft" disabled={busy === "stopall"} onclick={stopAll}>
                  {@html icon("stop", "solid")}<span>Стоп</span>
                </button>
              {/if}
            </div>
          </div>
        </div>
      {/if}

      <!-- Призрачная звуковая волна (скрывается, когда активен SpeakerDock, чтобы не перекрывать ноги) -->
      {#if !isPromptExpanded && !dockLifted}
        <div class="ghost-wave-wrap" use:portalToBody>
          <button
            type="button"
            class="ghost-wave-btn"
            onclick={openPrompt}
            aria-label="Открыть ввод команды"
          >
            <canvas bind:this={waveCanvas} width="220" height="32" class="ghost-wave-canvas"></canvas>
          </button>
          <span class="ghost-hint">{activeProfile?.name || "Jarvis"}</span>
        </div>
      {/if}
    {:else}
    <div
      class="orbital-focal"
      class:bloomed={isBloomActive}
      role="region"
      aria-label="Орбита управления ассистентом"
      onpointerenter={openBloom}
      onpointerleave={closeBloomSoon}
      onfocusin={openBloom}
      onfocusout={(e) => { if (!e.currentTarget.contains(e.relatedTarget)) closeBloomSoon(); }}
      onwheel={handleOrbitWheel}
    >
      <!-- Левая дуга орбиты: Уют · Соседи · Таймеры -->
      <div class="orbital-arc left">
        <button type="button" class="orbital-sat-btn arc-end" class:on={leftPanel === "ambient"} onclick={() => toggleLeft("ambient")} aria-pressed={leftPanel === "ambient"}>
          {@html icon("flame")}<span>Уют</span>
          {#if ambActive}<span class="sdot ok"></span>{/if}
        </button>

        <div class="orbital-arc-mid">
          {#each leftNeighbors as p (p.id)}
            <button
              type="button"
              class="orbital-neighbor"
              disabled={Boolean(busy)}
              title={`Переключиться на «${p.name}»`}
              onclick={() => switchProfile(p, "left")}
            >
              <span class="neighbor-orb">
                <span class={"av c" + (p.color || 1)} class:av-img={Boolean(p.avatar)}>
                  {#if p.avatar}<img src={p.avatar} alt="">{:else}{(p.name || "?")[0]}{/if}
                </span>
                <span class="neighbor-orb-dome" aria-hidden="true"></span>
              </span>
              <span class="orbital-neighbor-name">{p.name}</span>
            </button>
          {/each}
        </div>

        <button type="button" class="orbital-sat-btn arc-end" class:on={leftPanel === "tools"} onclick={() => toggleLeft("tools")} aria-pressed={leftPanel === "tools"}>
          {@html icon("clock")}<span>Таймеры</span>
          {#if activeTimers.length || nonAmbientLive.length}<span class="sdot"></span>{/if}
        </button>
      </div>

      <div class="orbital-orb-stage">
        {#if arcTagline}
          {#key activeProfile?.id || "default"}
            <svg class="orbital-astrolabe-svg" class:dimmed={showComicBubble} viewBox="0 0 320 320" aria-hidden="true">
              <defs>
                <path id="orbital-tagline-arc" d="M 22,160 A 138,138 0 1,1 298,160" />
              </defs>
              <text class="orbital-astrolabe-text">
                <textPath href="#orbital-tagline-arc" startOffset="50%" text-anchor="middle">{arcTagline.toUpperCase()}</textPath>
              </text>
            </svg>
          {/key}
        {/if}
        {#key activeProfile?.id || "default"}
          <AvatarOrb3D
            profile={activeProfile}
            orbState={orbState}
            switchDir={switchDir}
            {avatarAction}
            {stageFx}
            speechText={lastAnswer.text}
            {mouthLevel}
            {speakerEmotion}
            size={isMobile ? 176 : 248}
            title={isTalking ? "Остановить разговор" : "Нажмите, чтобы поговорить"}
            onclick={toggleTalk}
          />
        {/key}

        {#if showComicBubble}
          <div class="comic-bubble glass-over-media" role="status" aria-live="polite">
            <button
              type="button"
              class="comic-bubble-body"
              title="Открыть полный диалог"
              onclick={() => toggleRight("chat")}
            >
              {#if orbState === "thinking" && !isLiveAnswerStreaming}
                <span class="comic-dots" aria-label="Думает"><i></i><i></i><i></i></span>
              {:else}
                {#if orbState === "speaking" || isLiveAnswerStreaming}
                  <span class="caption-live-row"><span class="caption-live-dot" aria-hidden="true"></span><span>Говорит</span></span>
                {/if}
                <p class="comic-text">{lastAnswer.text}</p>
              {/if}
            </button>
            {#if orbState !== "thinking" || isLiveAnswerStreaming}
              <div class="caption-chips" role="group" aria-label="Контекстные действия">
                {#if hasMusicLive}
                  <a href="/player" class="caption-chip">{@html icon("music")}<span>Медиа</span></a>
                {/if}
                {#if activeTimers.length}
                  <button type="button" class="caption-chip tabular-nums" onclick={() => toggleLeft("tools")}>{@html icon("clock")}<span>{fmtClock(activeTimers[0].remaining_s)}</span></button>
                {/if}
                {#if ambActive}
                  <button type="button" class="caption-chip" onclick={() => toggleLeft("ambient")}>{@html icon("flame")}<span>Атмосфера</span></button>
                {/if}
                <button type="button" class="caption-chip ghost" onclick={() => toggleRight("chat")}>{@html icon("send")}<span>Диалог</span></button>
              </div>
              <button
                type="button"
                class="comic-close"
                aria-label="Скрыть реплику"
                onclick={(e) => { e.stopPropagation(); dismissedBubbleKey = lastAnswer.key; }}
              >{@html icon("x")}</button>
            {/if}
          </div>
        {/if}
      </div>

      <!-- Правая дуга орбиты: Диалог · Соседи · Сценарии -->
      <div class="orbital-arc right">
        <button type="button" class="orbital-sat-btn arc-end" class:on={rightPanel === "chat"} onclick={() => toggleRight("chat")} aria-pressed={rightPanel === "chat"}>
          {@html icon("send")}<span>Диалог</span>
        </button>

        <div class="orbital-arc-mid">
          {#each rightNeighbors as p (p.id)}
            <button
              type="button"
              class="orbital-neighbor"
              disabled={Boolean(busy)}
              title={`Переключиться на «${p.name}»`}
              onclick={() => switchProfile(p, "right")}
            >
              <span class="neighbor-orb">
                <span class={"av c" + (p.color || 1)} class:av-img={Boolean(p.avatar)}>
                  {#if p.avatar}<img src={p.avatar} alt="">{:else}{(p.name || "?")[0]}{/if}
                </span>
                <span class="neighbor-orb-dome" aria-hidden="true"></span>
              </span>
              <span class="orbital-neighbor-name">{p.name}</span>
            </button>
          {/each}
          {#if rightNeighbors.length < leftNeighbors.length || neighborProfiles.length < 2}
            <a class="orbital-neighbor add" href={profilePath("new")} title="Новый ассистент">
              <span class="orbital-neighbor-plus">{@html icon("plus")}</span>
              <span class="orbital-neighbor-name">Новый</span>
            </a>
          {/if}
        </div>

        <button type="button" class="orbital-sat-btn arc-end" class:on={rightPanel === "scenes"} onclick={() => toggleRight("scenes")} aria-pressed={rightPanel === "scenes"}>
          {@html icon("sparkles")}<span>Сценарии</span>
          {#if focusRunning}<span class="sdot ok"></span>{/if}
        </button>
      </div>
    </div>

    {#key activeProfile?.id || "default"}
      <div class="orbital-identity swap-fade">
      <h1>{activeProfile?.name || "Jarvis"}</h1>
      {#if liveItems.length > 0}
        <button type="button" class="btn sm hearth-pill-btn danger-soft" disabled={busy === "stopall"} onclick={stopAll}>
          {@html icon("stop", "solid")}
          <span>Стоп всё</span>
        </button>
      {/if}
    </div>
    {/key}

    <!-- Мобильный переключатель ассистентов + пульт под большим пальцем -->
    {#if neighborProfiles.length}
      <div class="orbital-mobile-roster thin-scroll">
        {#each neighborProfiles as p (p.id)}
          <button type="button" class="orbital-mini-chip" disabled={Boolean(busy)} onclick={() => switchProfile(p)}>
            <span class={"av sm c" + (p.color || 1)} class:av-img={Boolean(p.avatar)}>
              {#if p.avatar}<img src={p.avatar} alt="">{:else}{(p.name || "?")[0]}{/if}
            </span>
            <span>{p.name}</span>
          </button>
        {/each}
      </div>
    {/if}

    <div class="orbital-mobile-deck">
      <div class="orbital-mobile-sats" role="tablist" aria-label="Панели вокруг ассистента">
        <button type="button" role="tab" aria-selected={leftPanel === "ambient"} class="orbital-sat-btn" class:on={leftPanel === "ambient"} onclick={() => toggleLeft("ambient")}>
          {@html icon("flame")}<span>Уют</span>
          {#if ambActive}<span class="sdot ok"></span>{/if}
        </button>
        <button type="button" role="tab" aria-selected={leftPanel === "tools"} class="orbital-sat-btn" class:on={leftPanel === "tools"} onclick={() => toggleLeft("tools")}>
          {@html icon("clock")}<span>Таймеры</span>
        </button>
        <button type="button" role="tab" aria-selected={rightPanel === "chat"} class="orbital-sat-btn" class:on={rightPanel === "chat"} onclick={() => toggleRight("chat")}>
          {@html icon("send")}<span>Диалог</span>
        </button>
        <button type="button" role="tab" aria-selected={rightPanel === "scenes"} class="orbital-sat-btn" class:on={rightPanel === "scenes"} onclick={() => toggleRight("scenes")}>
          {@html icon("sparkles")}<span>Сценарии</span>
        </button>
      </div>
      {#if !isPromptExpanded}
        <div class="orbital-mobile-remote-row">
          <button type="button" class="orbital-mobile-write" onclick={openPrompt} aria-label="Написать ассистенту">
            {@html icon("send")}
            <span>Написать {activeProfile?.name || "ассистенту"}</span>
          </button>
          <button type="button" class="orbital-mobile-voice" class:live={isTalking} disabled={busy === "talk"} onclick={toggleTalk} aria-label={isTalking ? "Остановить" : "Голос"}>
            {@html icon(isTalking ? "stop" : "mic", isTalking ? "solid" : "")}
            <span>{isTalking ? "Стоп" : "Голос"}</span>
          </button>
        </div>
      {/if}
    </div>
    {/if}

    <!-- Сворачиваемая строка команды: покой -> тихая кнопка, по клику или «/» -> полная капсула -->
    {#if isPromptExpanded}
      <form
        class="orbital-quick-form glass-island"
        class:is-floating={isFullStage}
        class:dock-lifted={dockLifted}
        use:portalIf={isFullStage}
        onsubmit={sendQuick}
        onfocusout={(e) => { if (!e.currentTarget.contains(e.relatedTarget) && !quickDraft.trim()) promptOpen = false; }}
      >
        <a class="ib orb-cap-ib" href={profilePath(activeProfile?.id || "new")} title="Характер и голос" aria-label="Характер и голос">
          {@html icon("sliders")}
        </a>
        <input
          bind:this={quickInputEl}
          type="text"
          bind:value={quickDraft}
          placeholder={`Написать ${activeProfile?.name || "ассистенту"}…`}
          aria-label="Быстрое сообщение"
        />
        <button type="button" class="ib orb-cap-ib" class:live={isTalking} disabled={busy === "talk"} onclick={toggleTalk} title={isTalking ? "Остановить" : "Голосовой режим"} aria-label={isTalking ? "Остановить" : "Голосовой режим"}>
          {@html icon(isTalking ? "stop" : "mic", isTalking ? "solid" : "")}
        </button>
        <button type="submit" class="btn primary sm" disabled={!quickDraft.trim() || busy === "say"} aria-label="Отправить">
          {@html icon("send")}
        </button>
      </form>
    {:else if !isFullStage}
      <button type="button" class="orbital-prompt-trigger" onclick={openPrompt} aria-label="Написать ассистенту">
        {@html icon("send")}
        <span>Написать {activeProfile?.name || "ассистенту"}</span>
        <kbd>/</kbd>
      </button>
    {/if}
  </section>

  <!-- Интерактивные плавающие виджеты (drag + resize + localStorage) -->
  {#if openWidgets.ambient}
    <FloatingWidget
      id="ambient"
      title="Уют и атмосфера"
      iconName="flame"
      defaultX={24}
      defaultY={76}
      defaultW={376}
      defaultH={505}
      minW={330}
      minH={430}
      zIndex={widgetZ("ambient")}
      {isMobile}
      onFocus={focusWidget}
      onClose={closeWidget}
    >
      <HomeAmbient embedded={true} />
    </FloatingWidget>
  {/if}

  {#if openWidgets.tools}
    <FloatingWidget
      id="tools"
      title="Таймеры и дом"
      iconName="clock"
      defaultX={24}
      defaultY={76}
      defaultW={348}
      defaultH={218}
      minW={300}
      minH={190}
      zIndex={widgetZ("tools")}
      {isMobile}
      onFocus={focusWidget}
      onClose={closeWidget}
    >
      <div class="fw-tools-stack">
      <div class="lounge-section-lbl">
        <span>Быстрый таймер</span>
        <a class="quick-link" href="/studio?tab=schedule">Расписание {@html icon("right")}</a>
      </div>
      <div class="timer-quick-row">
        {#each [5, 15, 30] as m (m)}
          <button type="button" class="scen-btn" disabled={Boolean(busy)} onclick={() => quickTimer(m)}>
            {@html icon("clock")}
            <span>{m} мин</span>
          </button>
        {/each}
      </div>

      {#if activeTimers.length}
        <div class="lounge-section-lbl"><span>Идут сейчас</span></div>
        <div class="sched-list">
          {#each activeTimers as t (t.id)}
            <div class="timer-row">
              <span class="timer-ic">{@html icon("clock")}</span>
              <div class="timer-main"><strong>{t.label}</strong></div>
              <span class="badge ok timer-clock">{fmtClock(t.remaining_s)}</span>
              <button type="button" class="ib" aria-label="Снять таймер" onclick={() => cancelTimer(t.id)}>{@html icon("x")}</button>
            </div>
          {/each}
        </div>
      {/if}

      {#if nonAmbientLive.length}
        <div class="lounge-section-lbl"><span>Активные режимы</span></div>
        <div class="live-deck-list">
          {#each nonAmbientLive as item (item.id)}
            <div class="live-row">
              <a class="live-link" href={item.href}>
                <b>{item.title}</b>
                {#if item.subtitle}<small>{item.subtitle}</small>{/if}
              </a>
              <div class="live-acts">
                {#if item.canNext}
                  <button type="button" class="ib" title={item.nextLabel || "Далее"} aria-label={item.nextLabel || "Далее"} onclick={() => void runActivityNext(item)}>
                    {@html icon("skip")}
                  </button>
                {/if}
                <button type="button" class="ib danger" title="Остановить" aria-label="Остановить" onclick={() => void stopActivityItem(item)}>
                  {@html icon("stop", "solid")}
                </button>
              </div>
            </div>
          {/each}
        </div>
      {/if}

      {#if hasPc}
        <div class="lounge-section-lbl"><span>ПК-компаньон</span></div>
        <div class="pc-bar" aria-label="Управление ПК">
          <span class="pc-bar-lbl">{@html icon("monitor")} ПК</span>
          <div class="pc-bar-btns">
            <button type="button" class="ib" disabled={!!pcBusy} onclick={() => pcCmd("screen")} title="Посмотреть экран" aria-label="Посмотреть экран">{@html icon("eye")}</button>
            <button type="button" class="ib" disabled={!!pcBusy} onclick={() => pcCmd("clip_speak")} title="Озвучить буфер ПК" aria-label="Озвучить буфер ПК">{@html icon("clipboard")}</button>
            <button type="button" class="ib" disabled={!!pcBusy} onclick={() => pcCmd("media_play_pause")} title="Медиа плей/пауза" aria-label="Медиа плей/пауза">{@html icon("play", "solid")}</button>
            <button type="button" class="ib" disabled={!!pcBusy} onclick={() => pcCmd("screenshot_save")} title="Сохранить скриншот" aria-label="Сохранить скриншот">{@html icon("camera")}</button>
            <button type="button" class="ib" disabled={!!pcBusy} onclick={() => pcCmd("lock_screen")} title="Заблокировать экран ПК" aria-label="Заблокировать экран ПК">{@html icon("lock")}</button>
          </div>
        </div>
      {:else}
        <a class="lounge-pc-cta" href="/speaker?tab=integrations">
          {@html icon("monitor")}
          <span>Подключить ПК-компаньон</span>
          {@html icon("right")}
        </a>
      {/if}
      </div>
    </FloatingWidget>
  {/if}

  {#if openWidgets.chat}
    <FloatingWidget
      id="chat"
      title="Диалог"
      iconName="send"
      defaultX={typeof window !== "undefined" ? window.innerWidth - 424 : 1016}
      defaultY={76}
      defaultW={400}
      defaultH={520}
      minW={340}
      minH={360}
      noHeader={true}
      zIndex={widgetZ("chat")}
      {isMobile}
      onFocus={focusWidget}
      onClose={closeWidget}
    >
      <section class="tg fw-chat-inner" id="home-chat" aria-label="Переписка с ассистентом">
        <HomeChat
          {poll}
          expanded={chatExpanded}
          onToggleExpand={() => { chatExpanded = !chatExpanded; }}
          onClose={() => closeWidget("chat")}
          bind:this={chat}
        />
      </section>
    </FloatingWidget>
  {/if}

  {#if openWidgets.scenes}
    <FloatingWidget
      id="scenes"
      title="Сценарии дома"
      iconName="sparkles"
      defaultX={typeof window !== "undefined" ? window.innerWidth - 372 : 1068}
      defaultY={76}
      defaultW={348}
      defaultH={404}
      minW={300}
      minH={300}
      zIndex={widgetZ("scenes")}
      {isMobile}
      onFocus={focusWidget}
      onClose={closeWidget}
    >
      <div class="fw-scenes-stack">
      <div class="orbital-scenes-head">
        <button type="button" class="btn hearth-pill-btn" class:on={focusRunning} disabled={busy === "focus"} onclick={toggleFocus}>
          {@html icon("bolt")}
          <span>{focusRunning ? `Фокус ${fmtClock(focusRem)}` : "Фокус 25м"}</span>
        </button>
        <button type="button" class="btn hearth-pill-btn" disabled={busy === "briefing"} onclick={runBriefing}>
          {@html icon("sparkles")}
          <span>Брифинг</span>
        </button>
      </div>
      <div class="orbital-scenes-stack fw-scenes-grid">
        {#each BASE_SCENES as sc (sc.id)}
          <button type="button" class="scene-tile" data-sc={sc.id} disabled={Boolean(busy)} onclick={() => triggerScene(sc.id)}>
            <span class="scene-badge">{@html icon(sc.ic)}</span>
            <span class="scene-copy">
              <b>{sc.label}</b>
              <small>{sc.hint}</small>
            </span>
          </button>
        {/each}
        {#each $activity.custom_scenarios || [] as sc (sc.id)}
          <button type="button" class="scene-tile" data-sc="custom" disabled={Boolean(busy)} onclick={() => triggerScene(sc.id)}>
            <span class="scene-badge">{@html icon(sc.icon || "sparkles")}</span>
            <span class="scene-copy">
              <b>{sc.name}</b>
              <small>{sc.phrase ? `«${sc.phrase}»` : `Шагов: ${sc.steps_count || 1}`}</small>
            </span>
          </button>
        {/each}
      </div>
      </div>
    </FloatingWidget>
  {/if}
</div>

<style>
  .orbital-hero.is-full-stage {
    width: 100%;
    max-width: none;
    gap: 6px;
    padding-top: 0;
  }
  .living-stage-wrap {
    position: fixed;
    inset: 0;
    width: 100vw;
    height: 100dvh;
    z-index: 2;
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: hidden;
  }
  /* Head-following Speech Cloud (portaled to body, never squashed by .comic-bubble) */
  :global(.living-speech-cloud) {
    position: fixed;
    z-index: 34;
    width: max-content;
    min-width: 96px;
    max-width: min(320px, calc(100vw - 40px));
    padding: 11px 40px 11px 15px;
    border-radius: 14px;
    border: 1px solid rgba(var(--tint-rgb, 217 155 112) / 0.34);
    background: rgba(20, 18, 16, 0.82);
    -webkit-backdrop-filter: blur(22px) saturate(165%);
    backdrop-filter: blur(22px) saturate(165%);
    box-shadow: 0 16px 38px rgba(0, 0, 0, 0.45);
    color: var(--fg-primary, #f4f1ea);
    text-align: left;
    box-sizing: border-box;
    animation: speech-cloud-pop 220ms cubic-bezier(0.22, 1, 0.36, 1) both;
  }
  @keyframes speech-cloud-pop {
    from { opacity: 0; }
    to   { opacity: 1; }
  }
  :global(.living-speech-cloud[data-side="left"]) {
    transform: translateX(-100%);
  }
  :global(.living-speech-cloud::before) {
    content: "";
    position: absolute;
    top: 20px;
    width: 10px;
    height: 10px;
    background: rgba(20, 18, 16, 0.82);
    transform: rotate(45deg);
    pointer-events: none;
  }
  :global(.living-speech-cloud[data-side="right"]::before) {
    left: -6px;
    border-left: 1px solid rgba(var(--tint-rgb, 217 155 112) / 0.34);
    border-bottom: 1px solid rgba(var(--tint-rgb, 217 155 112) / 0.34);
  }
  :global(.living-speech-cloud[data-side="left"]::before) {
    right: -6px;
    border-right: 1px solid rgba(var(--tint-rgb, 217 155 112) / 0.34);
    border-top: 1px solid rgba(var(--tint-rgb, 217 155 112) / 0.34);
  }
  :global(:root[data-theme="light"] .living-speech-cloud) {
    background: rgba(250, 248, 244, 0.88);
    border-color: rgba(15, 23, 42, 0.14);
    color: #181613;
    box-shadow: 0 16px 34px rgba(15, 23, 42, 0.14);
  }
  :global(:root[data-theme="light"] .living-speech-cloud::before) {
    background: rgba(250, 248, 244, 0.88);
    border-color: rgba(15, 23, 42, 0.14);
  }
  :global(.speech-cloud-body) {
    display: block;
    width: 100%;
    border: 0;
    background: transparent;
    padding: 0;
    color: inherit;
    text-align: left;
    font: inherit;
    font-size: 13.5px;
    line-height: 1.42;
    cursor: pointer;
  }
  :global(.speech-cloud-text) {
    margin: 0;
    overflow-wrap: anywhere;
  }
  :global(.speech-cloud-close) {
    position: absolute;
    top: 6px;
    right: 6px;
    width: 28px;
    height: 28px;
    border: 0;
    border-radius: 8px;
    background: transparent;
    color: var(--fg-muted, #9e978c);
    display: grid;
    place-items: center;
    cursor: pointer;
  }
  :global(.speech-cloud-close:hover) {
    background: rgba(255, 248, 240, 0.10);
    color: var(--fg-primary, #f4f1ea);
  }

  /* Radial Pie Compass */
  .radial-backdrop {
    position: fixed;
    inset: 0;
    z-index: 70;
    border: 0;
    padding: 0;
    background: transparent;
    cursor: default;
  }
  .radial-menu {
    position: fixed;
    width: 224px;
    height: 224px;
    transform: translate(-50%, -50%) scale(1);
    z-index: 72;
    pointer-events: auto;
  }
  .radial-petal {
    position: absolute;
    width: 74px;
    height: 48px;
    transform: translate(-50%, -50%);
    border-radius: 12px;
    border: 1px solid var(--glass-border, rgba(255, 248, 240, 0.12));
    color: var(--fg-primary, #f4f1ea);
    font-size: 12px;
    font-weight: 500;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 2px;
    cursor: pointer;
    transition: transform 0.18s cubic-bezier(0.22, 1, 0.36, 1), border-color 0.15s ease, background 0.15s ease;
  }
  .radial-petal-1 { left: 50%; top: 10%; }
  .radial-petal-2 { left: 89%; top: 39%; }
  .radial-petal-3 { left: 75%; top: 84%; }
  .radial-petal-4 { left: 25%; top: 84%; }
  .radial-petal-5 { left: 11%; top: 39%; }
  .radial-petal:hover {
    transform: translate(-50%, -50%) scale(1.08);
    border-color: rgba(var(--tint-rgb, 217 155 112) / 0.55);
    background: rgba(var(--tint-rgb, 217 155 112) / 0.18);
  }
  .radial-core {
    position: absolute;
    left: 50%;
    top: 50%;
    width: 56px;
    height: 56px;
    transform: translate(-50%, -50%);
    border-radius: 999px;
    display: grid;
    place-items: center;
    cursor: pointer;
    border: 1px solid rgba(var(--tint-rgb, 217 155 112) / 0.45);
    background: rgba(var(--tint-rgb, 217 155 112) / 0.22);
    color: var(--fg-primary, #f4f1ea);
    box-shadow: 0 0 28px rgba(var(--tint-rgb, 217 155 112) / 0.34);
  }
  .radial-core.live {
    background: rgba(226, 92, 84, 0.32);
    border-color: rgba(226, 92, 84, 0.65);
  }

  /* Magnetic Screen Edges (pinned to true viewport edges) */
  .mag-edges-portal {
    display: contents;
  }
  .mag-edge {
    position: fixed;
    z-index: 25;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .mag-edge.left { left: 0; top: 120px; bottom: 120px; width: 56px; justify-content: flex-start; padding-left: 12px; overflow: visible; }
  .mag-edge.right { right: 0; top: 120px; bottom: 120px; width: 56px; justify-content: flex-end; padding-right: 12px; overflow: visible; }
  .mag-edge.top { top: 0; right: 24px; left: auto; width: 220px; height: 52px; justify-content: flex-end; align-items: flex-start; padding-top: 10px; overflow: visible; }

  .mag-line {
    position: absolute;
    border-radius: 999px;
    background: rgba(var(--tint-rgb, 217 155 112) / 0.50);
    box-shadow: 0 0 12px rgba(var(--tint-rgb, 217 155 112) / 0.55);
    transition: opacity 0.2s ease;
    pointer-events: none;
  }
  .mag-edge.left .mag-line { left: 6px; width: 3px; height: 52px; }
  .mag-edge.right .mag-line { right: 6px; width: 3px; height: 52px; }
  .mag-edge.top .mag-line { top: 8px; right: 16px; left: auto; height: 3px; width: 48px; }

  .mag-rail {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 6px;
    border-radius: 12px;
    border: 1px solid var(--glass-border, rgba(255, 248, 240, 0.11));
    opacity: 0;
    pointer-events: none;
    transition: transform 0.22s cubic-bezier(0.22, 1, 0.36, 1), opacity 0.18s ease;
  }
  .mag-top-rail {
    flex-direction: row;
    align-items: center;
    border-radius: 999px;
    padding: 4px 6px;
  }
  .mag-edge.left .mag-rail { transform: translateX(-16px); }
  .mag-edge.right .mag-rail { transform: translateX(16px); }
  .mag-edge.top .mag-rail { transform: translateY(-16px); }
  .mag-edge:hover .mag-rail {
    opacity: 1;
    pointer-events: auto;
    transform: translate(0, 0);
  }
  .mag-edge:hover .mag-line { opacity: 0; }

  .mag-item {
    height: 30px;
    padding: 0 10px;
    border-radius: 8px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--fg-secondary, #cdc7bc);
    font-size: 12px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    cursor: pointer;
    white-space: nowrap;
    text-decoration: none;
    transition: background 0.14s ease, color 0.14s ease;
  }
  .mag-hero { border-radius: 999px; }
  .mag-item:hover, .mag-item.on {
    background: rgba(255, 248, 240, 0.10);
    color: var(--fg-primary, #f4f1ea);
  }

  /* Ghost Audio-Wave Line */
  .ghost-wave-wrap {
    position: fixed;
    bottom: 18px;
    left: 0;
    right: 0;
    margin: 0 auto;
    width: fit-content;
    transform: none;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    z-index: 26;
    transition: bottom 240ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  .ghost-wave-btn {
    border: 0;
    background: transparent;
    padding: 4px 12px;
    cursor: pointer;
    border-radius: 999px;
    transition: transform 0.18s ease;
  }
  .ghost-wave-btn:hover { transform: scale(1.06); }
  .ghost-wave-canvas { display: block; width: 220px; height: 32px; }
  .ghost-hint {
    font-size: 11px;
    color: var(--fg-muted, #9e978c);
    opacity: 0.58;
    letter-spacing: 0.02em;
    pointer-events: none;
  }

  /* Interactive floating widget inner tweaks */
  :global(.fw-body .timer-quick-row .scen-btn) {
    flex-direction: row;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 10px 8px;
    white-space: nowrap;
  }
  :global(.fw-body .fw-tools-stack) {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  :global(.fw-body .fw-tools-stack .lounge-section-lbl) {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin: 0;
  }
  :global(.fw-body .fw-scenes-stack) {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  :global(.fw-body .fw-scenes-grid) {
    display: grid;
    grid-template-columns: 1fr;
    gap: 8px;
  }
  @container (min-width: 440px) {
    :global(.fw-body .fw-scenes-grid) {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }
  :global(.fw-body .fw-chat-inner) {
    height: 100%;
    min-height: 0;
    border: 0;
    border-radius: 0;
    box-shadow: none;
    background: transparent;
  }
  :global(.orbital-quick-form) {
    position: relative;
    z-index: 32;
  }
  :global(.orbital-quick-form.is-floating) {
    position: fixed;
    bottom: 24px;
    left: 0;
    right: 0;
    margin: 0 auto;
    width: min(92vw, 480px);
    max-width: 480px;
    transform: none;
    z-index: 38;
    transition: bottom 240ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  :global(.orbital-quick-form.is-floating.dock-lifted) {
    bottom: 88px;
  }

  @media (max-width: 860px) {
    .ghost-wave-wrap {
      bottom: 72px;
    }
  }
</style>
