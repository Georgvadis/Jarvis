<script>
  import { untrack } from "svelte";
  import { api, icon, toast } from "#helpers/core.js";
  import { activity, refreshActivity } from "#state/activity.js";
  import { S, reload } from "#state/panelState.js";
  import { musicData } from "#state/player.js";

  const SCALES = [
    {
      id: "night",
      label: "Ночь и Неон",
      axes: { left: "Спокойно", right: "Энергия", top: "Неон", bottom: "Тёплое" },
      buildMood(x, y) {
        const energy = x < 42 ? "спокойный" : x > 62 ? "энергичный" : "ровный";
        const tone = y < 42 ? "неоновый" : y > 62 ? "тёплый" : "атмосферный";
        return `${energy} ${tone} микс`;
      },
      stations: [
        { name: "Дарк Джаз", color: "#9ee0a8", x: 24, y: 26 },
        { name: "Синтвейв 80-х", color: "#d18cff", x: 78, y: 20 },
        { name: "Ночной Токио", color: "#d99b70", x: 68, y: 39 },
        { name: "Лоу-фай для кода", color: "#7cc4f6", x: 24, y: 74 },
        { name: "Киберпанк", color: "#f2c166", x: 80, y: 62 },
        { name: "Аниме OST", color: "#f07a8f", x: 64, y: 81 },
      ],
    },
    {
      id: "focus",
      label: "Фокус и Уют",
      axes: { left: "Тихо", right: "Ритм", top: "Космос", bottom: "Акустика" },
      buildMood(x, y) {
        const pace = x < 42 ? "тихий" : x > 62 ? "ритмичный" : "плавный";
        const space = y < 42 ? "космический" : y > 62 ? "акустический" : "мягкий";
        return `${pace} ${space} фон`;
      },
      stations: [
        { name: "Эмбиент космоса", color: "#7cc4f6", x: 25, y: 24 },
        { name: "Пост-рок", color: "#c0aeec", x: 77, y: 24 },
        { name: "Классика для работы", color: "#e5c49f", x: 25, y: 62 },
        { name: "Акустический инди", color: "#9ee0a8", x: 26, y: 81 },
        { name: "Чиллаут", color: "#6fd4c0", x: 78, y: 62 },
        { name: "Кофейня и джаз", color: "#d99b70", x: 74, y: 81 },
      ],
    },
    {
      id: "drive",
      label: "Драйв и Рок",
      axes: { left: "Мелодика", right: "Тяжесть", top: "Модерн", bottom: "Ретро" },
      buildMood(x, y) {
        const grit = x < 42 ? "мелодичный" : x > 62 ? "тяжёлый" : "драйвовый";
        const era = y < 42 ? "современный" : y > 62 ? "ретро" : "плотный";
        return `${grit} ${era} рок`;
      },
      stations: [
        { name: "Игровой саундтрек", color: "#7cc4f6", x: 25, y: 24 },
        { name: "Фонк и дрифт", color: "#d18cff", x: 77, y: 24 },
        { name: "Альтернатива", color: "#f2c166", x: 24, y: 62 },
        { name: "Классический рок", color: "#d99b70", x: 26, y: 81 },
        { name: "Метал и драйв", color: "#f07a8f", x: 78, y: 62 },
        { name: "Панк-энергия", color: "#9ee0a8", x: 74, y: 81 },
      ],
    },
  ];
  const vibeHints = ["Поспокойнее", "Энергичнее", "Больше электроники", "Атмосферный инди"];

  let scaleId = $state("night");
  let scale = $derived(SCALES.find((s) => s.id === scaleId) || SCALES[0]);
  let mood = $state("ночной Токио синтвейв");
  let savedPresets = $state(untrack(() => S.settings?.dj_presets || []));
  let busy = $state(false);
  let px = $state(68);
  let py = $state(39);
  let dragging = $state(false);
  let padEl = $state();

  let dj = $derived($activity.dj || { active: false, station: "", current_title: "", mood: "", likes: [], music_sleep_s: 0 });
  let musicSleepS = $derived(Number(dj.music_sleep_s || 0));
  let activeSleep = $derived(musicSleepS > 0 ? Math.round(musicSleepS / 60) : 0);

  function selectScale(id) {
    scaleId = id;
    const next = SCALES.find((s) => s.id === id);
    if (next?.stations?.[0]) {
      px = next.stations[0].x;
      py = next.stations[0].y;
    }
  }

  function updatePad(ev) {
    if (!padEl) return;
    const r = padEl.getBoundingClientRect();
    if (!r.width || !r.height) return;
    const nx = Math.max(8, Math.min(92, ((ev.clientX - r.left) / r.width) * 100));
    const ny = Math.max(10, Math.min(90, ((ev.clientY - r.top) / r.height) * 100));
    px = nx;
    py = ny;
    mood = scale.buildMood(nx, ny);
  }

  function onPadDown(ev) {
    if (ev.target.closest(".dj-beacon") || busy) return;
    dragging = true;
    padEl?.setPointerCapture?.(ev.pointerId);
    updatePad(ev);
  }

  function onPadMove(ev) {
    if (!dragging) return;
    updatePad(ev);
  }

  function onPadUp(ev) {
    if (!dragging) return;
    dragging = false;
    padEl?.releasePointerCapture?.(ev.pointerId);
    void startDj(mood);
  }

  function pickStation(st) {
    px = st.x;
    py = st.y;
    mood = st.name;
    void startDj(st.name);
  }

  async function saveDjPresets(nextList, msg) {
    if (busy) return;
    busy = true;
    try {
      await api("PUT", "/api/settings", { dj_presets: nextList });
      savedPresets = nextList;
      await reload();
      toast(msg);
    } catch (error) {
      toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  function addPreset() {
    const clean = mood.trim();
    if (!clean) return toast("Введите название волны", true);
    if (savedPresets.includes(clean)) return toast("Такая волна уже сохранена");
    void saveDjPresets([...savedPresets, clean].slice(0, 24), `Волна «${clean}» сохранена`);
  }

  function removePreset(name) {
    void saveDjPresets(savedPresets.filter((x) => x !== name), "Волна удалена");
  }

  async function setMusicSleep(mins) {
    if (busy) return;
    busy = true;
    try {
      await api("POST", "/api/music/sleep", { minutes: mins });
      await refreshActivity();
      toast(mins ? `Плавный сон музыки: ${mins} мин` : "Таймер сна отменён");
    } catch (error) {
      toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  async function startDj(targetMood = mood) {
    if (busy) return;
    busy = true;
    try {
      await api("POST", "/api/dj/start", { mood: targetMood.trim() || "ночной Токио синтвейв" });
      await refreshActivity();
      toast("AI-DJ вышел в эфир");
    } catch (error) {
      toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  async function djAction(action) {
    if (busy) return;
    busy = true;
    try {
      const res = await api("POST", `/api/dj/${action}`, {});
      await refreshActivity();
      void musicData();
      if (res?.message) toast(res.message);
      else if (action === "next") toast("Переключаю трек…");
    } catch (error) {
      toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  async function tweakVibe(hint) {
    if (busy) return;
    busy = true;
    try {
      await api("POST", "/api/dj/vibe", { hint });
      await refreshActivity();
      toast(`Подстройка: ${hint}`);
    } catch (error) {
      toast(error.message, true);
    } finally {
      busy = false;
    }
  }
</script>

<div class="dj-stage">
  <form class="dj-prompt-row" onsubmit={(e) => { e.preventDefault(); startDj(mood); }}>
    <input id="dj-mood" class="dj-input" type="text" maxlength="140" placeholder="Опишите вайб…" aria-label="Свой запрос настроения" bind:value={mood} disabled={busy}>
    <button type="button" class="dj-btn-save" disabled={busy || !mood.trim()} onclick={addPreset} title="Сохранить волну в избранное" aria-label="Сохранить волну">{@html icon("plus")}</button>
    <button type="submit" class="dj-btn-go" disabled={busy}>{@html icon("play", "solid")}<span>Эфир</span></button>
  </form>

  <div class="dj-scale-bar" role="tablist" aria-label="Шкала настроений">
    {#each SCALES as s (s.id)}
      <button
        type="button"
        role="tab"
        aria-selected={scaleId === s.id}
        class="dj-scale-btn"
        class:on={scaleId === s.id}
        onclick={() => selectScale(s.id)}
      >{s.label}</button>
    {/each}
  </div>

  <div
    class="dj-pad"
    bind:this={padEl}
    role="application"
    aria-label={`Карта настроений: ${scale.label}`}
    onpointerdown={onPadDown}
    onpointermove={onPadMove}
    onpointerup={onPadUp}
    onpointercancel={onPadUp}
  >
    <div class="dj-axis-x" aria-hidden="true"></div>
    <div class="dj-axis-y" aria-hidden="true"></div>
    <span class="dj-pad-lbl" style="left:14px;top:50%;transform:translateY(-130%)">{scale.axes.left}</span>
    <span class="dj-pad-lbl" style="right:14px;top:50%;transform:translateY(-130%)">{scale.axes.right}</span>
    <span class="dj-pad-lbl" style="left:50%;top:10px;transform:translateX(-50%)">{scale.axes.top}</span>
    <span class="dj-pad-lbl" style="left:50%;bottom:10px;transform:translateX(-50%)">{scale.axes.bottom}</span>

    {#each scale.stations as st (st.name)}
      <button
        type="button"
        class="dj-beacon"
        class:on={dj.active && (dj.station === st.name || dj.mood === st.name)}
        style={`left:${st.x}%;top:${st.y}%`}
        disabled={busy}
        onclick={() => pickStation(st)}
      >
        <span class="dj-dot" style={`background:${st.color}`}></span>
        <span>{st.name}</span>
      </button>
    {/each}

    <div class="dj-puck" class:dragging style={`left:${px}%;top:${py}%`} aria-hidden="true"></div>
  </div>

  {#if dj.active}
    <div class="dj-onair">
      <div class="dj-onair-top">
        <div class="dj-onair-meta">
          <span class="dj-pulse" aria-hidden="true"></span>
          <div class="dj-onair-txt">
            <b>{dj.station || "AI-DJ"}</b>
            <small>{dj.current_title || dj.mood}</small>
          </div>
        </div>
        <div class="dj-onair-actions">
          <button type="button" class="ib" title="Лайк" aria-label="Лайк треку" disabled={busy} onclick={() => djAction("like")}>{@html icon("heart")}</button>
          <button type="button" class="ib" title="Следующий" aria-label="Следующий трек" disabled={busy} onclick={() => djAction("next")}>{@html icon("skip")}</button>
          <button type="button" class="ib danger" title="Стоп" aria-label="Остановить DJ" disabled={busy} onclick={() => djAction("stop")}>{@html icon("stop", "solid")}</button>
        </div>
      </div>

      <div class="dj-hints">
        {#each vibeHints as hint (hint)}
          <button type="button" class="dj-hint" disabled={busy} onclick={() => tweakVibe(hint)}>{hint}</button>
        {/each}
      </div>

      {#if dj.likes?.length}
        <div class="chips">
          {#each dj.likes as track (track)}
            <span class="chip">{track}</span>
          {/each}
        </div>
      {/if}
    </div>
  {/if}

  {#if savedPresets.length}
    <div class="dj-saved-row" aria-label="Сохранённые волны">
      {#each savedPresets as p (p)}
        <div class="dj-saved-pill">
          <button type="button" class="dj-saved-play" disabled={busy} onclick={() => { mood = p; startDj(p); }}>
            {@html icon("heart")}
            <span>{p}</span>
          </button>
          <button type="button" class="dj-saved-x" disabled={busy} onclick={() => removePreset(p)} title="Удалить волну" aria-label={`Удалить волну ${p}`}>
            {@html icon("x")}
          </button>
        </div>
      {/each}
    </div>
  {/if}

  <div class="dj-sleep-row">
    <span class="dj-sleep-lbl">{@html icon("moon")}<span>{musicSleepS > 0 ? `Плавный сон: ${Math.ceil(musicSleepS / 60)} мин` : "Таймер сна музыки"}</span></span>
    <div class="dj-sleep-seg" role="group" aria-label="Таймер сна музыки">
      {#each [0, 15, 30, 60] as m (m)}
        <button
          type="button"
          class="dj-sbtn"
          class:on={activeSleep === m && (m > 0 || musicSleepS === 0)}
          disabled={busy}
          onclick={() => setMusicSleep(m)}
        >{m === 0 ? "Выкл" : `${m}м`}</button>
      {/each}
    </div>
  </div>
</div>
