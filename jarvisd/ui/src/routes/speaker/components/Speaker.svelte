<script module>
  const timezones = [
    ["Europe/Kaliningrad", "Калининград (UTC+2)"],
    ["Europe/Moscow", "Москва (UTC+3)"],
    ["Europe/Minsk", "Минск (UTC+3)"],
    ["Europe/Kyiv", "Киев"],
    ["Europe/Samara", "Самара (UTC+4)"],
    ["Asia/Yekaterinburg", "Екатеринбург (UTC+5)"],
    ["Asia/Almaty", "Алматы (UTC+5)"],
    ["Asia/Omsk", "Омск (UTC+6)"],
    ["Asia/Novosibirsk", "Новосибирск (UTC+7)"],
    ["Asia/Krasnoyarsk", "Красноярск (UTC+7)"],
    ["Asia/Irkutsk", "Иркутск (UTC+8)"],
    ["Asia/Yakutsk", "Якутск (UTC+9)"],
    ["Asia/Vladivostok", "Владивосток (UTC+10)"],
    ["Asia/Magadan", "Магадан (UTC+11)"],
    ["Asia/Kamchatka", "Камчатка (UTC+12)"],
    ["Europe/Berlin", "Берлин"],
    ["Europe/London", "Лондон"],
    ["UTC", "UTC"],
  ];

  const languages = [["ru", "Русский"], ["en", "English"], ["uk", "Українська"], ["", "Определять самому"]];
  const soundThemes = [
    ["scifi", "Sci-Fi (Джарвис)"],
    ["soft", "Мягкий"],
    ["retro", "Ретро"],
    ["minimal", "Минимал"],
  ];

  const ranges = [
    {
      key: "wake_sensitivity", label: "Чувствительность", min: 1, max: 10, step: 1,
      hint: "Выше — слышит издалека и тихо, но чаще срабатывает зря (например, на разговор в Discord). Ниже — реже ошибается, но звать нужно чётче.",
      low: "осторожно", high: "слышит всё", format: String, message: "Чувствительность сохранена",
    },
    {
      key: "mic_gain_db", label: "Общее усиление микрофона", min: 0, max: 30, step: 3,
      hint: "Для колонок, которые слышат вас только вблизи (так бывает на Станции Мини 2: её обработка отдаёт голос тихо). Усиливает звук для всего: слова активации, ИИ и записей для обучения. Прибавляйте по 6 дБ и проверяйте; слишком много — чаще ложные срабатывания. На Лайт обычно не нужно.",
      low: "как есть", high: "+30 дБ", format: (value) => `+${value} дБ`, message: "Общее усиление микрофона сохранено",
    },
    {
      key: "mic_boost_db", label: "Усиление микрофона для ИИ", min: 0, max: 18, step: 3,
      hint: "Если модель плохо слышит и переспрашивает, хотя вы говорите не тихо (так бывает на Станции Лайт 2: её обработка отдаёт голос тише), прибавьте 6–12 дБ. На слово активации это не влияет. Уровень голоса за каждый разговор пишется в журнал: «микрофон: за разговор голос …».",
      low: "как есть", high: "+18 дБ", format: (value) => `+${value} дБ`, message: "Усиление микрофона сохранено",
    },
    {
      key: "vad_threshold", label: "Порог тишины (VAD)", min: 100, max: 3000, step: 50,
      hint: "Минимальная громкость, при которой классический пайплайн считает звук речью. Поставьте чуть выше фонового шума на индикаторе ниже.",
      low: "тише (100)", high: "громче (3000)", format: String, message: "Порог тишины сохранён",
    },
    {
      key: "vad_silence_ms", label: "Пауза конца фразы", min: 300, max: 2500, step: 100,
      hint: "Сколько ждать тишины после вашей речи перед отправкой в распознавание.",
      low: "быстро (0.3 с)", high: "спокойно (2.5 с)", format: (value) => `${(value / 1000).toFixed(1)} с`, message: "Пауза конца фразы сохранена",
    },
  ];

  const nightDefaults = { enabled: false, from: "23:00", to: "08:00", voice: 20, bright: 10, speaker: 30 };

  const RING_PRESETS = [
    { id: "amber", label: "Янтарь", hex: "#d89b65" },
    { id: "sky", label: "Небо", hex: "#7db4e8" },
    { id: "pine", label: "Хвоя", hex: "#7cc493" },
    { id: "lavender", label: "Лаванда", hex: "#b59ee6" },
  ];
</script>

<script>
  import { onMount, untrack } from "svelte";
  import { goto } from "$app/navigation";
  import { page } from "$app/state";
  import { SvelteSet } from "svelte/reactivity";
  import SystemNav from "#components/Shell/SystemNav.svelte";
  import { api, copyText, icon, jelly, tip, toast } from "#helpers/core.js";
  import { activity } from "#state/activity.js";
  import { S, reload } from "#state/panelState.js";
  import { loadWakeProfiles, modelLabel, selectWakeProfile } from "#helpers/wake-training.js";
  import Lighting from "./Lighting/Lighting.svelte";
  import NightMode from "./NightMode/NightMode.svelte";
  import styles from "./Speaker.module.css";

  const VALID_TABS = new Set(["general", "voice", "light", "integrations"]);
  const controller = new AbortController();
  const { signal } = controller;
  const pending = new SvelteSet();
  let writes = Promise.resolve();
  let state = $state.raw(S);
  let tab = $state("voice");
  let activeJack = $state("pc");
  let scopeCanvas = $state(null);
  let ringPreset = $state("amber");
  let nowClock = $state("");
  let profiles = $state.raw(null);
  let profileError = $state("");
  let selected = $state("");
  let rangesInEdit = $state({});
  let wakeReplies = $state.raw(S.wake_replies || null);
  let showWakeConfirm = $state(false);
  let confirmWakeClear = $state(false);
  let wakeBusy = $state(false);
  let wakeTimer = null;
  let micPeak = $state(0);
  let pcUrlInput = $state(untrack(() => S.settings.pc_agent_url || ""));
  let pcTokenInput = $state("");
  let pcStatus = $state("");
  let pcScreenText = $state("");
  let pcActionBusy = $state("");
  let pcSys = $state(null);
  let pcMacros = $state([]);
  let pcSendInput = $state("");
  let phoneIpInput = $state(untrack(() => S.settings.presence_phone_ip || ""));
  let awayMinInput = $state(untrack(() => S.settings.presence_away_min || 30));
  let greetingInput = $state(untrack(() => S.settings.presence_greeting || ""));
  let arriveScenarioInput = $state(untrack(() => S.settings.presence_arrive_scenario || ""));
  let leaveScenarioInput = $state(untrack(() => S.settings.presence_leave_scenario || ""));
  let notifyAwayTimers = $state(untrack(() => S.settings.presence_notify_away_timers !== false));
  let scenarioChoices = $derived([
    { id: "morning", label: "Утро" },
    { id: "work", label: "Работа" },
    { id: "evening", label: "Вечер" },
    { id: "sleep", label: "Сон" },
    ...($activity.custom_scenarios || []).map((s) => ({ id: s.id, label: s.name })),
  ]);
  let presenceInfo = $state({ state: "unknown" });
  let notesInfo = $state({ available: false, total_notes: 0 });
  let ollamaInfo = $state({ online: false, models: [], default_model: "" });
  let localModelInput = $state(untrack(() => S.settings.local_llm_model || ""));
  let briefingWeather = $state(untrack(() => S.settings.briefing_weather !== false));
  let briefingSchedule = $state(untrack(() => S.settings.briefing_schedule !== false));
  let briefingBooks = $state(untrack(() => S.settings.briefing_books !== false));
  let briefingNotes = $state(untrack(() => S.settings.briefing_notes !== false));
  let briefingCustom = $state(untrack(() => S.settings.briefing_custom || ""));
  let briefingBusy = $state(false);
  let settings = $derived(state.settings);
  let vadThreshold = $derived(rangesInEdit.vad_threshold ?? settings.vad_threshold ?? 600);
  let word = $derived(profiles?.find((profile) => profile.id === selected)?.phrase || settings.wake_word || "Джарвис");
  let timezone = $derived(settings.timezone || "UTC");
  let language = $derived(settings.language ?? "ru");
  let night = $derived({ ...nightDefaults, ...settings.night });
  let vadSilenceSec = $derived(((rangesInEdit.vad_silence_ms ?? settings.vad_silence_ms ?? 1000) / 1000).toFixed(1));

  function cleanVoiceLabel(raw) {
    const s = String(raw || "").trim();
    if (!s || /^[a-f0-9-]{16,}$/i.test(s)) return word;
    return s;
  }
  let tzLabel = $derived(timezones.find(([id]) => id === timezone)?.[1] || timezone);
  let langLabel = $derived(languages.find(([id]) => id === language)?.[1] || "Авто");
  let yandexOn = $derived(settings.home_use?.yandexmusic !== false);

  function updateClock() {
    try {
      nowClock = new Intl.DateTimeFormat("ru-RU", {
        hour: "2-digit",
        minute: "2-digit",
        timeZone: timezone || "UTC",
      }).format(new Date());
    } catch {
      nowClock = new Intl.DateTimeFormat("ru-RU", { hour: "2-digit", minute: "2-digit" }).format(new Date());
    }
  }

  $effect(() => {
    void timezone;
    updateClock();
    const t = setInterval(updateClock, 30000);
    return () => clearInterval(t);
  });

  function selectRing(preset) {
    ringPreset = preset.id;
    if (state.speaker?.leds) {
      void api("POST", "/api/leds/preview", {
        mode: "listening",
        color: preset.hex,
        brightness: 60,
        seconds: 15,
      }, { signal }).catch(() => {});
    }
  }

  function stopWakePoll() {
    if (wakeTimer) {
      clearTimeout(wakeTimer);
      wakeTimer = null;
    }
  }

  async function pollWakeReplies() {
    stopWakePoll();
    try {
      const next = await api("GET", "/api/wake-replies", undefined, { signal });
      if (signal.aborted) return;
      wakeReplies = next;
      if (next?.running) {
        wakeTimer = setTimeout(() => void pollWakeReplies(), 1200);
      } else {
        await refresh();
      }
    } catch {
      if (!signal.aborted) wakeTimer = setTimeout(() => void pollWakeReplies(), 2500);
    }
  }

  $effect(() => {
    const q = page.url.searchParams.get("tab");
    if (q && VALID_TABS.has(q)) tab = q;
    else if (!q) tab = "voice";
  });

  function switchTab(id) {
    tab = id;
    void goto(id === "voice" ? "/speaker" : `/speaker?tab=${id}`, { replaceState: true, keepFocus: true, noScroll: true });
  }

  function applyRoomPreset(sens, vad) {
    void save("room_preset", () => ({ wake_sensitivity: sens, vad_threshold: vad }), `Пресет: чувств. ${sens} · VAD ${vad}`);
  }

  $effect(() => {
    let stopped = false;
    let timer;
    const pollMic = async () => {
      if (document.hidden) {
        if (!stopped && !signal.aborted) timer = setTimeout(() => void pollMic(), 1200);
        return;
      }
      try {
        const res = await api("GET", "/api/mic-level", undefined, { signal });
        if (!stopped && !signal.aborted && typeof res?.peak === "number") micPeak = res.peak;
      } catch { /* ignore */ }
      if (!stopped && !signal.aborted) timer = setTimeout(() => void pollMic(), 300);
    };
    const onVis = () => {
      if (!document.hidden && !stopped && !signal.aborted) {
        clearTimeout(timer);
        void pollMic();
      }
    };
    document.addEventListener("visibilitychange", onVis);
    void pollMic();
    return () => {
      stopped = true;
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", onVis);
    };
  });

  $effect(() => {
    const cv = scopeCanvas;
    if (!cv) return;
    const ctx = cv.getContext("2d");
    if (!ctx) return;
    const reduce = typeof window !== "undefined" && window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    let raf = 0;
    let phase = 0;

    const draw = () => {
      const w = cv.width;
      const h = cv.height;
      ctx.clearRect(0, 0, w, h);
      const isLight = document.documentElement.getAttribute("data-theme") === "light";
      const preset = RING_PRESETS.find((p) => p.id === ringPreset) || RING_PRESETS[0];
      const lineCol = isLight ? "rgba(15, 23, 42, 0.14)" : "rgba(255, 255, 255, 0.11)";

      // VAD threshold dashed line (proportional 100..3000)
      const normVad = Math.max(0.08, Math.min(0.86, vadThreshold / 3000));
      const vadY = h - normVad * (h * 0.82) - 6;
      ctx.strokeStyle = lineCol;
      ctx.lineWidth = 1;
      ctx.setLineDash([4, 6]);
      ctx.beginPath();
      ctx.moveTo(0, vadY);
      ctx.lineTo(w, vadY);
      ctx.stroke();
      ctx.setLineDash([]);

      // Live wave amplitude from micPeak (calm breath when quiet)
      const normPeak = Math.min(1, micPeak / 1200);
      const amp = Math.max(6, normPeak * (h * 0.36));
      ctx.strokeStyle = preset.hex;
      ctx.lineWidth = 2;
      ctx.beginPath();
      for (let x = 0; x < w; x += 4) {
        const env = Math.sin((x / w) * Math.PI);
        const y = h / 2
          + Math.sin(x * 0.032 + phase) * amp * env
          + Math.sin(x * 0.078 - phase * 1.5) * (amp * 0.34) * env;
        if (x === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();

      if (!reduce && !document.hidden) {
        phase += 0.08;
        raf = requestAnimationFrame(draw);
      }
    };

    const onVis = () => {
      if (!document.hidden && !reduce) {
        cancelAnimationFrame(raf);
        raf = requestAnimationFrame(draw);
      }
    };
    document.addEventListener("visibilitychange", onVis);
    draw();
    return () => {
      cancelAnimationFrame(raf);
      document.removeEventListener("visibilitychange", onVis);
    };
  });

  onMount(() => {
    if (settings.wake_training) {
      loadWakeProfiles(signal).then((result) => {
        profiles = result.profiles;
        selected = result.selected;
      }).catch((error) => {
        if (!signal.aborted) profileError = error.message;
      });
    }
    if (wakeReplies?.running) {
      wakeTimer = setTimeout(() => void pollWakeReplies(), 1000);
    }
    void loadExtraStatuses();
    return () => {
      stopWakePoll();
      controller.abort();
    };
  });

  async function loadExtraStatuses() {
    try {
      const [pr, ns, ol] = await Promise.all([
        api("GET", "/api/presence", undefined, { signal }),
        api("GET", "/api/notes/status", undefined, { signal }),
        api("GET", "/api/ollama/models", undefined, { signal }).catch(() => ({ online: false, models: [] })),
      ]);
      if (!signal.aborted) {
        if (pr) presenceInfo = pr;
        if (ns) notesInfo = ns;
        if (ol) ollamaInfo = ol;
      }
    } catch { /* ignore */ }
    if (pcUrlInput.trim()) void loadPcExtras();
  }

  async function loadPcExtras() {
    try {
      const [sys, mac] = await Promise.all([
        api("GET", "/api/pc/system", undefined, { signal }),
        api("GET", "/api/pc/macros", undefined, { signal }),
      ]);
      if (!signal.aborted) {
        if (sys?.ok) pcSys = sys;
        if (Array.isArray(mac?.macros)) pcMacros = mac.macros;
      }
    } catch { /* PC offline */ }
  }

  async function refresh() {
    await reload();
    state = S;
    if (S.wake_replies) wakeReplies = S.wake_replies;
  }

  async function toggleWakeReply(value) {
    await save("wake_reply_enabled", () => ({ wake_reply_enabled: value }), value ? "Быстрый отклик включён" : "Быстрый отклик выключен");
    if (value && wakeReplies && wakeReplies.can_generate && wakeReplies.ready < wakeReplies.total && !wakeReplies.running) {
      showWakeConfirm = true;
    } else if (!value) {
      showWakeConfirm = false;
    }
  }

  async function startWakeGenerate() {
    if (wakeBusy) return;
    wakeBusy = true;
    showWakeConfirm = false;
    try {
      wakeReplies = await api("POST", "/api/wake-replies/generate", undefined, { signal });
      if (wakeReplies?.running) {
        toast("Генерация откликов запущена");
        wakeTimer = setTimeout(() => void pollWakeReplies(), 1000);
      } else {
        toast("Все отклики уже готовы в кеше");
      }
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      wakeBusy = false;
    }
  }

  async function cancelWakeGenerate() {
    if (wakeBusy) return;
    wakeBusy = true;
    try {
      wakeReplies = await api("POST", "/api/wake-replies/cancel", undefined, { signal });
      toast("Останавливаю генерацию откликов");
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      wakeBusy = false;
    }
  }

  async function clearWakeCache() {
    if (wakeBusy) return;
    wakeBusy = true;
    showWakeConfirm = false;
    confirmWakeClear = false;
    try {
      wakeReplies = await api("DELETE", "/api/wake-replies", undefined, { signal });
      toast("Кеш откликов очищен");
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      wakeBusy = false;
    }
  }

  function enqueue(key, write) {
    if (pending.has(key)) return writes;
    pending.add(key);
    const operation = writes.then(write).catch((error) => {
      if (!signal.aborted) toast(error.message, true);
    }).finally(() => pending.delete(key));
    writes = operation;
    return operation;
  }

  function save(key, getChanges, message) {
    return enqueue(key, async () => {
      const changes = getChanges();
      await api("PUT", "/api/settings", changes);
      const next = { ...settings, ...changes };
      if (changes.home_use) next.home_use = { ...settings.home_use, ...changes.home_use };
      state = { ...state, settings: next };
      await refresh();
      if (!signal.aborted) toast(typeof message === "function" ? message(changes) : message);
    });
  }

  function saveToggle(key, value, onMessage, offMessage) {
    void save(key, () => ({ [key]: value }), value ? onMessage : offMessage);
  }

  function saveService(id, name, value) {
    void save(id, () => ({ home_use: { [id]: value } }), `${name}: ${value ? "используется" : "не используется"}`);
  }

  function saveText(event, key) {
    const input = event.currentTarget;
    const value = input.value.trim();
    input.value = value;
    const message = key === "city" ? "Город сохранён" : value ? `Колонка стоит: ${value}` : "Комната колонки не задана";
    void save(key, () => ({ [key]: value }), message);
  }

  function saveTimezone(event) {
    const input = event.currentTarget;
    const value = input.value;
    input.value = timezone;
    void save("timezone", () => ({ timezone: value }), "Часовой пояс сохранён — время в журнале тоже по нему");
  }

  function saveLanguage(value, label) {
    void save("language", () => ({ language: value }), value ? `Язык: ${label}` : "Язык определяется сам");
  }

  function mountRange(node, range) {
    const { key, label, min, max, step, format, message } = range;
    const current = () => rangesInEdit[key] ?? settings[key] ?? min;
    const slider = jelly(node, {
      label, min, max, step, format, value: current(),
      disabled: () => pending.has(key),
      onInput: (value) => { rangesInEdit[key] = value; },
      async onChange(value) {
        if (pending.has(key)) return;
        rangesInEdit[key] = value;
        await save(key, () => ({ [key]: value }), message);
        delete rangesInEdit[key];
        if (node.isConnected) slider.set(settings[key] ?? min);
      },
    });
    return { destroy: () => slider.destroy() };
  }

  function changeProfile(event) {
    const input = event.currentTarget;
    const id = input.value;
    input.value = selected;
    void enqueue("wake_profile", async () => {
      await selectWakeProfile(id);
      selected = id;
      await refresh();
    });
  }

  function saveNight(key, value) {
    return save("night." + key, () => ({ night: { ...night, [key]: value } }), ({ night }) =>
      night.enabled ? `Ночной режим: ${night.from}–${night.to}` : "Ночной режим выключен");
  }

  function generateNotifyToken() {
    const bytes = new Uint8Array(12);
    crypto.getRandomValues(bytes);
    const token = Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
    void save("notify_token", () => ({ notify_token: token }), "Токен уведомлений обновлён");
  }

  async function copyNotifyCurl() {
    const tok = settings.notify_token || "<ТОКЕН>";
    const host = typeof location !== "undefined" ? location.origin : "http://localhost:8080";
    const cmd = `curl -X POST "${host}/api/notify" -H "Authorization: Bearer ${tok}" -H "Content-Type: application/json" -d '{"text":"Готово!"}'`;
    try {
      await copyText(cmd);
      toast("Команда curl скопирована");
    } catch {
      toast("Не удалось скопировать", true);
    }
  }

  async function savePcSettings() {
    const body = { pc_agent_url: pcUrlInput.trim() };
    if (pcTokenInput.trim()) body.pc_agent_token = pcTokenInput.trim();
    await save("pc_agent", () => body, "Настройки ПК-компаньона сохранены");
    pcTokenInput = "";
    if (pcUrlInput.trim()) void loadPcExtras();
  }

  async function pingPc() {
    pcStatus = "Проверяю…";
    try {
      const r = await api("GET", "/api/pc/ping", undefined, { signal });
      pcStatus = `${r.host || "ПК"} (${r.os || ""}) · ${r.capture_backend || "ok"}`;
      toast("ПК на связи");
      void loadPcExtras();
    } catch (e) {
      pcStatus = "";
      pcSys = null;
      toast(e.message, true);
    }
  }

  async function testPcScreen() {
    pcScreenText = "Анализирую экран…";
    try {
      const r = await api("POST", "/api/pc/screen", {}, { signal });
      pcScreenText = r.text || "";
    } catch (e) {
      pcScreenText = "";
      toast(e.message, true);
    }
  }

  async function runPcAction(action, extra = {}) {
    if (pcActionBusy) return;
    pcActionBusy = action;
    try {
      if (action === "clip_speak") {
        await api("POST", "/api/pc/clipboard", { speak: true }, { signal });
        toast("Озвучиваю буфер ПК");
      } else if (action === "open_url") {
        const u = pcSendInput.trim();
        if (!u) return;
        const r = await api("POST", "/api/pc/open-url", { url: u }, { signal });
        pcSendInput = "";
        toast(r.message || "Ссылка открыта на ПК");
      } else if (action === "send_clip") {
        const t = pcSendInput.trim();
        if (!t) return;
        const r = await api("POST", "/api/pc/clipboard", { text: t }, { signal });
        pcSendInput = "";
        toast(r.message || "Скопировано в буфер ПК");
      } else if (action === "macro") {
        const r = await api("POST", "/api/pc/macro", { id: extra.id }, { signal });
        toast(r.message || "Макрос запущен");
      } else {
        const r = await api("POST", "/api/pc/action", { action, ...extra }, { signal });
        toast(r.message || "Выполнено на ПК");
      }
    } catch (e) {
      if (!signal.aborted) toast(e.message, true);
    } finally {
      pcActionBusy = "";
    }
  }

  async function savePresence() {
    await save("presence", () => ({
      presence_phone_ip: phoneIpInput.trim(),
      presence_away_min: Number(awayMinInput) || 30,
      presence_greeting: greetingInput.trim(),
      presence_arrive_scenario: arriveScenarioInput,
      presence_leave_scenario: leaveScenarioInput,
      presence_notify_away_timers: notifyAwayTimers,
    }), "Присутствие сохранено");
    void loadExtraStatuses();
  }

  async function testPresence() {
    try {
      await api("POST", "/api/presence/test", {}, { signal });
      toast("Приветствие озвучено");
    } catch (e) {
      toast(e.message, true);
    }
  }

  async function saveLocalModel(event) {
    const val = event.currentTarget.value;
    localModelInput = val;
    await save("local_llm_model", () => ({ local_llm_model: val }), val ? `Локальная модель: ${val}` : "Локальная модель: авто");
    localModelInput = settings.local_llm_model || "";
  }

  async function saveBriefing() {
    await save("briefing", () => ({
      briefing_weather: briefingWeather,
      briefing_schedule: briefingSchedule,
      briefing_books: briefingBooks,
      briefing_notes: briefingNotes,
      briefing_custom: briefingCustom.trim(),
    }), "Настройки брифинга сохранены");
  }

  async function testBriefing() {
    if (briefingBusy) return;
    briefingBusy = true;
    try {
      await api("POST", "/api/briefing", { speak: true }, { signal });
      toast("Озвучиваю брифинг");
    } catch (e) {
      if (!signal.aborted) toast(e.message, true);
    } finally {
      briefingBusy = false;
    }
  }
</script>

{#snippet switchOnly(key, checked, onChange, ariaLabel)}
  <label class="sw">
    <input type="checkbox" aria-label={ariaLabel} {checked} disabled={pending.has(key)} onchange={(event) => {
      const input = event.currentTarget;
      const next = input.checked;
      input.checked = checked;
      onChange(next);
    }}>
    <span class="tr"></span>
  </label>
{/snippet}

{#snippet toggle(label, key, checked, onChange, hint = "")}
  <label class="sw">
    <input type="checkbox" {checked} disabled={pending.has(key)} onchange={(event) => {
      const input = event.currentTarget;
      const next = input.checked;
      input.checked = checked;
      onChange(next);
    }}>
    <span class="tr"></span>
    {label} {#if hint}{@html tip(hint)}{/if}
  </label>
{/snippet}

<SystemNav current="speaker" />

<section class="deck-chassis" aria-label="Колонка">
  <div class="deck-split">
    <!-- Permanent Left Hardware Rail -->
    <aside class="deck-rail">
      <div class="deck-rail-top">
        <div class="deck-rail-head">
          <div class="deck-brand">
            <span class={["deck-led", state.speaker?.mic ? "ok" : "off"]} aria-hidden="true"></span>
            <span class="deck-engrave deck-engrave-strong">LITE 2</span>
            <span class="deck-engrave">{nowClock || "—:—"}</span>
          </div>
          <span class="deck-ver-badge">{state.speaker?.version || settings.city || "MSK"}</span>
        </div>

        <!-- Live Oscilloscope Module -->
        <div class="deck-mod-box deck-scope-box">
          <div class="deck-scope-head">
            <span class="deck-engrave">{state.speaker?.mic ? "MIC · LIVE" : "MIC · OFF"}</span>
            <span class={["deck-engrave", "deck-accent-txt", `ring-${ringPreset}`]}>
              {micPeak} / {vadThreshold}
            </span>
          </div>
          <canvas bind:this={scopeCanvas} class="deck-scope-cv" width="480" height="68" aria-label="Живая волна микрофона"></canvas>
        </div>

        <!-- 2x3 Mechanical Smoked-Acrylic Keycaps -->
        <div class="deck-rail-group">
          <span class="deck-engrave">Пульт режимов</span>
          <div class="deck-keycaps" role="group" aria-label="Быстрые переключатели">
            <button
              type="button"
              class="deck-keycap"
              class:on={settings.whisper_mode !== false}
              aria-pressed={settings.whisper_mode !== false}
              disabled={pending.has("whisper_mode")}
              onclick={() => saveToggle("whisper_mode", settings.whisper_mode === false, "Авто-режим «Шёпот» включён", "Авто-режим «Шёпот» выключен")}
            >
              <span class={["deck-led", settings.whisper_mode !== false ? `acc ring-${ringPreset}` : "off"]} aria-hidden="true"></span>
              <b>Шёпот</b>
            </button>

            <button
              type="button"
              class="deck-keycap"
              class:on={settings.expressive_mode !== false}
              aria-pressed={settings.expressive_mode !== false}
              disabled={pending.has("expressive_mode")}
              onclick={() => saveToggle("expressive_mode", settings.expressive_mode === false, "Эмоции и эффекты включены", "Эмоции и эффекты выключены")}
            >
              <span class={["deck-led", settings.expressive_mode !== false ? `acc ring-${ringPreset}` : "off"]} aria-hidden="true"></span>
              <b>Эмоции</b>
            </button>

            <button
              type="button"
              class="deck-keycap"
              class:on={settings.thinking_sound !== false}
              aria-pressed={settings.thinking_sound !== false}
              disabled={pending.has("thinking_sound")}
              onclick={() => saveToggle("thinking_sound", settings.thinking_sound === false, "Звук отклика включён", "Звук отклика выключен")}
            >
              <span class={["deck-led", settings.thinking_sound !== false ? `acc ring-${ringPreset}` : "off"]} aria-hidden="true"></span>
              <b>Отклик</b>
            </button>

            <button
              type="button"
              class="deck-keycap"
              class:on={yandexOn}
              aria-pressed={yandexOn}
              disabled={pending.has("yandexmusic")}
              onclick={() => saveService("yandexmusic", "Яндекс Музыка", !yandexOn)}
            >
              <span class={["deck-led", yandexOn ? `acc ring-${ringPreset}` : "off"]} aria-hidden="true"></span>
              <b>Я.Музыка</b>
            </button>

            <button
              type="button"
              class="deck-keycap"
              class:on={!!settings.own_clock}
              aria-pressed={!!settings.own_clock}
              disabled={pending.has("own_clock")}
              onclick={() => saveToggle("own_clock", !settings.own_clock, "Свои часы на табло включены", "Свои часы на табло выключены")}
            >
              <span class={["deck-led", settings.own_clock ? `acc ring-${ringPreset}` : "off"]} aria-hidden="true"></span>
              <b>Часы</b>
            </button>

            <button
              type="button"
              class="deck-keycap"
              class:on={!!night.enabled}
              aria-pressed={!!night.enabled}
              disabled={pending.has("night.enabled")}
              onclick={() => void saveNight("enabled", !night.enabled)}
            >
              <span class={["deck-led", night.enabled ? `acc ring-${ringPreset}` : "off"]} aria-hidden="true"></span>
              <b>Ночь</b>
            </button>
          </div>
        </div>
      </div>

      <!-- LED Swatches Recessed Footer -->
      <div class="deck-rail-led">
        <span class="deck-engrave">Кольцо LED</span>
        <div class="station-swatches" role="group" aria-label="Цвет кольца">
          {#each RING_PRESETS as preset (preset.id)}
            <button
              type="button"
              class={["station-swatch", "deck-swatch", `swatch-${preset.id}`, { on: ringPreset === preset.id }]}
              aria-label={preset.label}
              aria-pressed={ringPreset === preset.id}
              title={preset.label}
              onclick={() => selectRing(preset)}
            ></button>
          {/each}
        </div>
      </div>
    </aside>

    <!-- Right Symmetrical Parameter Deck -->
    <div class="deck-main">
      <div class="deck-main-head">
        <div class="deck-mod-tabs" role="tablist" aria-label="Модули колонки">
          <button type="button" role="tab" aria-selected={tab === "voice"} class="deck-mod-tab" class:on={tab === "voice"} onclick={() => switchTab("voice")}>Акустика</button>
          <button type="button" role="tab" aria-selected={tab === "general"} class="deck-mod-tab" class:on={tab === "general"} onclick={() => switchTab("general")}>Среда</button>
          <button type="button" role="tab" aria-selected={tab === "light"} class="deck-mod-tab" class:on={tab === "light"} onclick={() => switchTab("light")}>Цикл 24ч</button>
          <button type="button" role="tab" aria-selected={tab === "integrations"} class="deck-mod-tab" class:on={tab === "integrations"} onclick={() => switchTab("integrations")}>Разъёмы</button>
        </div>
        <span class="deck-engrave">+{settings.mic_gain_db ?? 0} дБ · «{word}»</span>
      </div>

      <!-- Module Body -->
      {#if tab === "voice"}
        {@const heroRange = ranges[0]}
        {@const heroValue = rangesInEdit[heroRange.key] ?? settings[heroRange.key] ?? heroRange.min}
        <div class="deck-stack">
          <!-- Clean Activation Strip -->
          <div class="deck-act-bar">
            <div class="deck-wake-row">
              <span class="deck-engrave">Активация</span>
              {#if settings.wake_training}
                <select id="s-wake-profile" class="deck-wake-sel" aria-label="Слово активации" value={selected} disabled={!profiles || pending.has("wake_profile")} onchange={changeProfile}>
                  {#each profiles || [] as profile (profile.id)}
                    <option value={profile.id}>{modelLabel(profile)}</option>
                  {:else}
                    <option value={selected}>{word}</option>
                  {/each}
                </select>
                <a class="canvas-text-link" href="/training">Обучить →</a>
              {/if}
            </div>
            {@render toggle("Слушать", "wake_enabled", !!settings.wake_enabled,
              (value) => saveToggle("wake_enabled", value, "Джарвис снова слушает", "Джарвис больше не откликается на слово"))}
          </div>

          {#if profileError}<p class="err" role="alert">{profileError}</p>{/if}

          <!-- Hero Full-Width Sensitivity Slider + Room Presets -->
          <div class="deck-fader deck-hero-slider">
            <div class="deck-hero-head">
              <span class="lbl">
                <span id={"label-" + heroRange.key}>{heroRange.label}</span>
                {@html tip(heroRange.hint)}
              </span>
              <div class="deck-hero-controls">
                <div class="deck-preset-group" role="group" aria-label="Пресеты комнаты">
                  <button type="button" class="deck-preset-btn" class:on={vadThreshold <= 280} disabled={pending.has("room_preset")} onclick={() => applyRoomPreset(7, 240)}>Тихо</button>
                  <button type="button" class="deck-preset-btn" class:on={vadThreshold > 280 && vadThreshold <= 550} disabled={pending.has("room_preset")} onclick={() => applyRoomPreset(6, 380)}>Норма</button>
                  <button type="button" class="deck-preset-btn" class:on={vadThreshold > 550} disabled={pending.has("room_preset")} onclick={() => applyRoomPreset(4, 850)}>Шум</button>
                </div>
                <b class="val" aria-hidden="true">{heroRange.format(heroValue)} / 10</b>
              </div>
            </div>
            <div use:mountRange={heroRange} role="slider" aria-labelledby={"label-" + heroRange.key}
              aria-valuemin={heroRange.min} aria-valuemax={heroRange.max} aria-valuenow={heroValue}
              aria-disabled={pending.has(heroRange.key)}></div>
            <div class={styles.scale}><span>{heroRange.low}</span><span>{heroRange.high}</span></div>
          </div>

          <!-- Symmetrical 2x2 Grid (0 orphan holes) -->
          <div class="deck-sliders-2">
            {#each ranges.slice(1) as range (range.key)}
              {@const value = rangesInEdit[range.key] ?? settings[range.key] ?? range.min}
              <div class="deck-fader f">
                <span class="lbl">
                  <span id={"label-" + range.key}>{range.label}</span>
                  {@html tip(range.hint)}
                  <b class="val" aria-hidden="true">{range.format(value)}</b>
                </span>
                <div use:mountRange={range} role="slider" aria-labelledby={"label-" + range.key}
                  aria-valuemin={range.min} aria-valuemax={range.max} aria-valuenow={value}
                  aria-disabled={pending.has(range.key)}></div>
                <div class={styles.scale}><span>{range.low}</span><span>{range.high}</span></div>
              </div>
            {/each}
          </div>

          {#if !state.speaker.wake_model}
            <p class="note">Модель слова ещё не установлена — пока Джарвиса можно позвать кнопкой «Поговорить».</p>
          {/if}

          <div class="deck-mod-box deck-stack">
            <div class="deck-sub-row">
              <span class="deck-engrave">Звук отклика</span>
              <div class="seg" role="group" aria-label="Звуковая тема отклика">
                {#each soundThemes as [id, label] (id)}
                  {@const currentTheme = settings.sound_theme || "scifi"}
                  <button type="button" class:on={currentTheme === id} aria-pressed={currentTheme === id}
                    disabled={pending.has("sound_theme")}
                    onclick={() => {
                      void save("sound_theme", () => ({ sound_theme: id }), `Звук: ${label}`);
                      void api("POST", "/api/sound-preview", { theme: id }, { signal }).catch(() => {});
                    }}>{id === "scifi" ? "Sci-Fi" : id === "minimal" ? "Мин." : label}</button>
                {/each}
              </div>
            </div>

            <div class="deck-sub-toggles">
              {@render toggle("Перебивать ответ", "wake_interrupt", settings.wake_interrupt !== false,
                (value) => saveToggle("wake_interrupt", value, "Слово активации перебивает ответ", "Слово активации не перебивает ответ"))}
              {@render toggle("Проверка имени (STT)", "wake_check", settings.wake_check !== false,
                (value) => saveToggle("wake_check", value, "Проверка имени перед ответом включена", "Проверка имени отключена"))}
              {@render toggle("Ошибки Алисой", "voice_error_alice", settings.voice_error_alice !== false,
                (value) => saveToggle("voice_error_alice", value, "Алиса сообщит, если голосовой ИИ не ответит", "Голосовые уведомления об ошибках выключены"))}
              {@render toggle("Быстрый отклик", "wake_reply_enabled", settings.wake_reply_enabled !== false,
                (value) => void toggleWakeReply(value))}
            </div>

            {#if wakeReplies && (settings.wake_reply_enabled !== false || wakeReplies.ready > 0 || wakeReplies.running)}
              {@const missingCount = Math.max(0, (wakeReplies.total || 12) - (wakeReplies.ready || 0))}
              {@const voiceLbl = cleanVoiceLabel(wakeReplies.voice)}
              <div class="wr-box">
                <div class="wr-head">
                  <span>
                    {#if wakeReplies.running}
                      Генерирую отклики: <b>{wakeReplies.done} из {wakeReplies.total}</b> · {voiceLbl}
                    {:else}
                      В кеше: <b>{wakeReplies.ready} из {wakeReplies.total}</b> фраз · {voiceLbl}
                    {/if}
                  </span>
                </div>
                {#if wakeReplies.error}<p class="err" role="alert">{wakeReplies.error}</p>{/if}
                {#if !wakeReplies.can_generate && wakeReplies.missing}
                  <p class="note">{wakeReplies.missing}</p>
                {:else if wakeReplies.running}
                  <div class="row">
                    <button type="button" class="btn sm ghost" disabled={wakeBusy} onclick={cancelWakeGenerate}>{@html icon("stop", "solid")}Остановить</button>
                  </div>
                {:else if showWakeConfirm && missingCount > 0}
                  <div class="wr-warn">
                    <p>Будет сгенерировано <b>{missingCount}</b> коротких фраз голосом «{voiceLbl}» через <b>{wakeReplies.engine_name}</b>.</p>
                    <div class="row">
                      <button type="button" class="btn sm primary" disabled={wakeBusy} onclick={startWakeGenerate}>{@html icon("sparkles")}Сгенерировать</button>
                      <button type="button" class="btn sm ghost" disabled={wakeBusy} onclick={() => { showWakeConfirm = false; }}>{@html icon("x")}Не сейчас</button>
                    </div>
                  </div>
                {:else}
                  <div class="row">
                    {#if missingCount > 0}
                      <button type="button" class="btn sm" disabled={wakeBusy} onclick={() => { showWakeConfirm = true; }}>
                        {@html icon("sparkles")}{wakeReplies.ready > 0 ? `Догенерировать (${missingCount})` : `Сгенерировать (${missingCount})`}
                      </button>
                    {/if}
                    {#if wakeReplies.ready > 0}
                      {#if confirmWakeClear}
                        <div class="inline-confirm" role="alert">
                          <span>Очистить кеш?</span>
                          <button type="button" class="btn sm danger" disabled={wakeBusy} onclick={clearWakeCache}>{@html icon("check")}Очистить</button>
                          <button type="button" class="btn sm ghost" disabled={wakeBusy} onclick={() => { confirmWakeClear = false; }}>{@html icon("x")}Отмена</button>
                        </div>
                      {:else}
                        <button type="button" class="btn sm ghost danger" disabled={wakeBusy} onclick={() => { confirmWakeClear = true; }}>{@html icon("trash")}Очистить</button>
                      {/if}
                    {/if}
                  </div>
                {/if}
              </div>
            {/if}
          </div>
        </div>
      {:else if tab === "general"}
        <div class="deck-mod-box deck-stack">
          <div class="deck-env-2">
            <div class="f">
              <label for="s-city" class="deck-engrave">Город</label>
              <input id="s-city" type="text" autocomplete="off" value={settings.city || ""} disabled={pending.has("city")}
                placeholder="Например, Москва" onchange={(event) => saveText(event, "city")}>
            </div>
            <div class="f">
              <label for="s-tz" class="deck-engrave">Часовой пояс</label>
              <select id="s-tz" value={timezone} disabled={pending.has("timezone")} onchange={saveTimezone}>
                {#if !timezones.some(([id]) => id === timezone)}
                  <option value={timezone}>{timezone}</option>
                {/if}
                {#each timezones as [id, label] (id)}<option value={id}>{label}</option>{/each}
              </select>
            </div>
          </div>

          <div class="deck-sub-panel deck-sub-row">
            <span class="deck-engrave">Язык общения</span>
            <div class="seg" role="group" aria-label="Язык общения">
              {#each languages as [id, label] (id)}
                <button type="button" class:on={language === id} aria-pressed={language === id}
                  disabled={pending.has("language")} onclick={() => saveLanguage(id, label)}>{id ? label : "Авто"}</button>
              {/each}
            </div>
          </div>

          <div class="deck-sub-panel deck-sub-row">
            {@render toggle("Отключить микрофон Алисы", "mute_alice_mic", !!settings.mute_alice_mic,
              (value) => saveToggle("mute_alice_mic", value, "Алиса больше не перехватывает голос", "Микрофон Алисы снова включён"),
              "Алиса не реагирует на голос и быстрые команды; Яндекс Музыка работает как раньше.")}
            <div class="row">
              <a class="btn sm ghost" href="/connections">{@html icon("puzzle")} Сервисы и ИИ</a>
              {#if settings.wake_training}
                <a class="btn sm ghost" href="/training">{@html icon("mic")} Обучение</a>
              {/if}
              <a class="btn sm ghost" href="/security">{@html icon("shield")} Бэкап</a>
            </div>
          </div>
        </div>
      {:else if tab === "light"}
        <div class="deck-mod-box deck-stack">
          <div class="deck-circadian-wrap">
            <div class="deck-circadian-head">
              <span class="deck-engrave">00</span>
              <span class="deck-engrave">06</span>
              <span class="deck-engrave">12</span>
              <span class="deck-engrave">18</span>
              <span class="deck-engrave">24 · Ночь {night.from}–{night.to}</span>
            </div>
            <div class="deck-circadian-track" aria-hidden="true">
              <div class={["deck-circadian-fill", `ring-${ringPreset}`]}></div>
              <div class={["deck-circadian-fill-end", `ring-${ringPreset}`]}></div>
            </div>
          </div>

          <NightMode {night} now={settings.night_now} leds={state.speaker.leds} {pending} save={saveNight} embedded={true} />

          <details class="canvas-disc">
            <summary>
              <span class="canvas-disc-title"><span class="canvas-disc-chev" aria-hidden="true">▸</span>Свой цвет, яркость и эффект</span>
              <span class="station-acc-status">Подсветка</span>
            </summary>
            <div class="canvas-disc-body studio-stack"><Lighting /></div>
          </details>
        </div>
      {:else if tab === "integrations"}
        <div class="deck-stack">
          <div class="deck-jacks" role="tablist" aria-label="Разъёмы модулей">
            <button type="button" role="tab" aria-selected={activeJack === "pc"} class="deck-jack" class:on={!!settings.pc_agent_url} class:sel={activeJack === "pc"} onclick={() => { activeJack = "pc"; }}>
              <span>ПК</span>
              <span class={["deck-led", settings.pc_agent_url ? "ok" : "off"]} aria-hidden="true"></span>
            </button>
            <button type="button" role="tab" aria-selected={activeJack === "presence"} class="deck-jack" class:on={presenceInfo.state === "home"} class:sel={activeJack === "presence"} onclick={() => { activeJack = "presence"; }}>
              <span>Дом Wi-Fi</span>
              <span class={["deck-led", presenceInfo.state === "home" ? "ok" : "off"]} aria-hidden="true"></span>
            </button>
            <button type="button" role="tab" aria-selected={activeJack === "briefing"} class="deck-jack" class:on={true} class:sel={activeJack === "briefing"} onclick={() => { activeJack = "briefing"; }}>
              <span>Брифинг</span>
              <span class="deck-led ok" aria-hidden="true"></span>
            </button>
            <button type="button" role="tab" aria-selected={activeJack === "ollama"} class="deck-jack" class:on={ollamaInfo.online} class:sel={activeJack === "ollama"} onclick={() => { activeJack = "ollama"; }}>
              <span>Лок. ИИ</span>
              <span class={["deck-led", ollamaInfo.online ? "ok" : "off"]} aria-hidden="true"></span>
            </button>
            <button type="button" role="tab" aria-selected={activeJack === "notes"} class="deck-jack" class:on={notesInfo.available} class:sel={activeJack === "notes"} onclick={() => { activeJack = "notes"; }}>
              <span>Notes</span>
              <span class={["deck-led", notesInfo.available ? "ok" : "off"]} aria-hidden="true"></span>
            </button>
          </div>

          <div class="deck-mod-box studio-stack">
            {#if activeJack === "pc"}
              {@render pcFields()}
            {:else if activeJack === "presence"}
              {@render presenceFields()}
            {:else if activeJack === "briefing"}
              {@render briefingFields()}
        {:else if activeJack === "ollama"}
          {@render ollamaFields()}
        {:else}
          {@render cybernotesFields()}
          <div class="nav-sep"></div>
          {@render notifyFields()}
        {/if}
      </div>
    </div>
  {/if}
    </div>
  </div>
</section>

{#snippet notifyFields()}
  <div class="f">
    <label for="s-notify-token">Токен для <code>POST /api/notify</code> {@html tip("Позволяет скриптам, iOS Командам, qBittorrent или Uptime Kuma озвучивать уведомления на колонке (ночью пропускается, если не передать force: true).")}</label>
    <div class="row">
      <input id="s-notify-token" type="text" readonly value={settings.notify_token || "не задан"} class="mono">
      <button type="button" class="btn" disabled={pending.has("notify_token")} onclick={generateNotifyToken}>{@html icon("refresh")}Создать</button>
      <button type="button" class="btn primary" disabled={!settings.notify_token} onclick={copyNotifyCurl}>{@html icon("copy")}Копировать curl</button>
    </div>
  </div>
{/snippet}

{#snippet pcFields()}
  <div class="grid g2">
    <div class="f">
      <label for="s-pc-url">URL агента на ПК</label>
      <input id="s-pc-url" type="text" autocomplete="off" name="pc_agent_url" maxlength="160" placeholder="http://192.168.1.50:8770" bind:value={pcUrlInput}>
    </div>
    <div class="f">
      <label for="s-pc-tok">Токен доступа</label>
      <input id="s-pc-tok" type="password" autocomplete="new-password" name="pc_agent_token_secret" maxlength="256" placeholder={settings.pc_agent_token_hint || "Токен из jarvis_pc.py"} bind:value={pcTokenInput}>
    </div>
  </div>
  <div class="row">
    <button type="button" class="btn primary" disabled={pending.has("pc_agent")} onclick={savePcSettings}>{@html icon("save")}Сохранить</button>
    <button type="button" class="btn" disabled={!settings.pc_agent_url} onclick={pingPc}>{@html icon("refresh")}Проверить</button>
    <button type="button" class="btn" disabled={!settings.pc_agent_url} onclick={testPcScreen}>{@html icon("eye")}Экран</button>
  </div>
  {#if settings.pc_agent_url}
    {#if pcSys}
      <div class="pc-sys-bar">
        <span class="chip">{pcSys.host || "ПК"} · {pcSys.os || ""}</span>
        {#if pcSys.ram_total_mb}
          <span class="chip">RAM {pcSys.ram_used_mb ?? "?"}/{pcSys.ram_total_mb} МБ</span>
        {/if}
        {#if pcSys.active_window}
          <span class="chip">{pcSys.active_window}</span>
        {/if}
      </div>
    {/if}
    <div class="row">
      <button type="button" class="btn sm ghost" disabled={!!pcActionBusy} onclick={() => runPcAction("media_play_pause")}>{@html icon("play", "solid")}Медиа</button>
      <button type="button" class="btn sm ghost" disabled={!!pcActionBusy} onclick={() => runPcAction("media_next")}>{@html icon("skip")}След.</button>
      <button type="button" class="btn sm ghost" disabled={!!pcActionBusy} onclick={() => runPcAction("volume_down")}>{@html icon("minus")}Тише</button>
      <button type="button" class="btn sm ghost" disabled={!!pcActionBusy} onclick={() => runPcAction("volume_up")}>{@html icon("plus")}Громче</button>
      <button type="button" class="btn sm ghost" disabled={!!pcActionBusy} onclick={() => runPcAction("screenshot_save")}>{@html icon("camera")}Скриншот</button>
      <button type="button" class="btn sm ghost" disabled={!!pcActionBusy} onclick={() => runPcAction("clip_speak")}>{@html icon("clipboard")}Буфер → вслух</button>
      <button type="button" class="btn sm ghost" disabled={!!pcActionBusy} onclick={() => runPcAction("sleep_timer", { minutes: 30 })}>{@html icon("clock")}Сон 30м</button>
      <button type="button" class="btn sm ghost" disabled={!!pcActionBusy} onclick={() => runPcAction("cancel_sleep")}>{@html icon("x")}Отмена сна</button>
      <button type="button" class="btn sm ghost danger" disabled={!!pcActionBusy} onclick={() => runPcAction("lock_screen")}>{@html icon("lock")}Блок</button>
    </div>
    <div class="pc-send-row">
      <input type="text" maxlength="2000" placeholder="Текст в буфер ПК или ссылка https://…" bind:value={pcSendInput}>
      <button type="button" class="btn sm ghost" disabled={!!pcActionBusy || !pcSendInput.trim()} onclick={() => runPcAction("send_clip")}>{@html icon("clipboard")}В буфер</button>
      <button type="button" class="btn sm ghost" disabled={!!pcActionBusy || !/^https?:\/\//i.test(pcSendInput.trim())} onclick={() => runPcAction("open_url")}>{@html icon("ext")}Открыть URL</button>
    </div>
    {#if pcMacros.length}
      <div class="row">
        {#each pcMacros as mac (mac.id)}
          <button type="button" class="btn sm" disabled={!!pcActionBusy} onclick={() => runPcAction("macro", { id: mac.id })}>
            {@html icon(mac.icon || "bolt")}{mac.name}
          </button>
        {/each}
      </div>
    {/if}
  {/if}
  {#if pcStatus}<p class="note">{pcStatus}</p>{/if}
  {#if pcScreenText}<p class="note">{pcScreenText}</p>{/if}
{/snippet}

{#snippet presenceFields()}
  <div class="grid g2">
    <div class="f">
      <label for="s-pres-ip">IP телефона в Wi-Fi</label>
      <input id="s-pres-ip" type="text" autocomplete="off" maxlength="40" placeholder="192.168.1.50" bind:value={phoneIpInput}>
    </div>
    <div class="f">
      <label for="s-pres-min">Порог ухода (мин)</label>
      <input id="s-pres-min" type="number" min="5" max="240" bind:value={awayMinInput}>
    </div>
  </div>
  <div class="f">
    <label for="s-pres-greet">Своя фраза приветствия (пусто — сгенерирует ИИ)</label>
    <input id="s-pres-greet" type="text" maxlength="200" placeholder="С возвращением домой!" bind:value={greetingInput}>
  </div>
  <div class="station-stack-sm">
    <div class="f">
      <label for="s-pres-arrive">Сценарий при возвращении</label>
      <select id="s-pres-arrive" bind:value={arriveScenarioInput}>
        <option value="">По умолчанию (голосовое приветствие)</option>
        {#each scenarioChoices as sc (sc.id)}
          <option value={sc.id}>{sc.label}</option>
        {/each}
      </select>
    </div>
    <div class="f">
      <label for="s-pres-leave">Сценарий при уходе</label>
      <select id="s-pres-leave" bind:value={leaveScenarioInput}>
        <option value="">Ничего не делать</option>
        {#each scenarioChoices as sc (sc.id)}
          <option value={sc.id}>{sc.label}</option>
        {/each}
      </select>
    </div>
  </div>
  <label class="sw">
    <input type="checkbox" bind:checked={notifyAwayTimers}>
    <span class="tr"></span>
    Дублировать таймеры в Telegram, если не дома
  </label>
  <div class="row">
    <button type="button" class="btn primary" disabled={pending.has("presence")} onclick={savePresence}>{@html icon("save")}Сохранить</button>
    <button type="button" class="btn" onclick={testPresence}>{@html icon("play", "solid")}Тест</button>
    {#if presenceInfo.configured}
      <span class="pill-stat" class:on={presenceInfo.state === "home"}>
        {presenceInfo.state === "home" ? "Дома" : presenceInfo.state === "away" ? "Не дома" : "Проверка"}
      </span>
    {/if}
  </div>
{/snippet}

{#snippet cybernotesFields()}
  {@render toggle("Голосовые заметки CyberNotes", "cybernotes_enabled", settings.cybernotes_enabled !== false,
    (value) => saveToggle("cybernotes_enabled", value, "Интеграция с CyberNotes включена", "Интеграция с CyberNotes выключена"),
    "Команды «запиши идею...» и поиск по вашей базе знаний.")}
  <p class="note">
    {notesInfo.available ? `Подключено · заметок: ${notesInfo.total_notes}` : "Каталог CyberNotes недоступен"}
  </p>
{/snippet}

{#snippet ollamaFields()}
  {@render toggle("Локальный фолбэк", "local_llm_fallback", settings.local_llm_fallback !== false,
    (value) => saveToggle("local_llm_fallback", value, "Локальный фолбэк включён", "Локальный фолбэк выключен"),
    "Если облачный ИИ или VPN недоступны, колонка отвечает через локальный ИИ.")}
  <div class="f">
    <label for="s-ollama-model">Модель</label>
    <div class="row">
      <select id="s-ollama-model" value={localModelInput} disabled={pending.has("local_llm_model")} onchange={saveLocalModel}>
        <option value="">По умолчанию сервера ({ollamaInfo.default_model || "gemma4-26b-a4b:latest"})</option>
        {#each ollamaInfo.models || [] as m (m)}
          <option value={m}>{m}</option>
        {/each}
      </select>
      <span class="pill-stat" class:on={ollamaInfo.online}>
        {ollamaInfo.online ? `Онлайн · ${(ollamaInfo.models || []).length}` : "Офлайн"}
      </span>
    </div>
  </div>
{/snippet}

{#snippet briefingFields()}
  <label class="sw">
    <input type="checkbox" bind:checked={briefingWeather}>
    <span class="tr"></span>
    Погода по городу ({settings.city || "не задан"})
  </label>
  <label class="sw">
    <input type="checkbox" bind:checked={briefingSchedule}>
    <span class="tr"></span>
    Активные таймеры и рутины на сегодня
  </label>
  <label class="sw">
    <input type="checkbox" bind:checked={briefingBooks}>
    <span class="tr"></span>
    Прогресс текущей книги
  </label>
  <label class="sw">
    <input type="checkbox" bind:checked={briefingNotes}>
    <span class="tr"></span>
    Свежие заметки CyberNotes
  </label>
  <div class="f">
    <label for="s-brief-custom">Дополнительная тема (необяз.)</label>
    <input id="s-brief-custom" type="text" maxlength="300" placeholder="Например: напомни пить воду и проверять бэкапы" bind:value={briefingCustom}>
  </div>
  <div class="row">
    <button type="button" class="btn primary" disabled={pending.has("briefing")} onclick={saveBriefing}>{@html icon("save")}Сохранить</button>
    <button type="button" class="btn" disabled={briefingBusy} onclick={testBriefing}>{@html icon("play", "solid")}Озвучить тест</button>
  </div>
{/snippet}
