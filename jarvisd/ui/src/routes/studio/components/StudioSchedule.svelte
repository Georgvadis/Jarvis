<script>
  import { onMount } from "svelte";
  import { api, icon, toast } from "#helpers/core.js";
  import { activity, fmtClock, refreshActivity } from "#state/activity.js";
  import StudioScenarios from "./StudioScenarios.svelte";

  const QUICK_TIMERS = [
    { minutes: 3, label: "3 мин" },
    { minutes: 5, label: "5 мин" },
    { minutes: 10, label: "10 мин" },
    { minutes: 15, label: "15 мин" },
    { minutes: 30, label: "30 мин" },
    { minutes: 60, label: "1 час" },
  ];

  const DAYS = [
    { id: 1, label: "Пн" },
    { id: 2, label: "Вт" },
    { id: 3, label: "Ср" },
    { id: 4, label: "Чт" },
    { id: 5, label: "Пт" },
    { id: 6, label: "Сб" },
    { id: 7, label: "Вс" },
  ];

  const ACTION_META = {
    scenario: { label: "Сценарий", placeholder: "morning / work / evening / sleep" },
    briefing: { label: "Сводка дня", placeholder: "Необязательно: акцент сводки" },
    say: { label: "Фраза", placeholder: "Что произнести вслух" },
    dj: { label: "AI-DJ", placeholder: "Вайб волны, например: Ночной Токио" },
    ambient: { label: "Фоновый звук", placeholder: "rain / fireplace / ocean / lofi" },
  };

  const SCENARIO_PRESETS = [
    { id: "morning", label: "Утро" },
    { id: "work", label: "Работа" },
    { id: "evening", label: "Вечер" },
    { id: "sleep", label: "Сон" },
  ];

  const FALLBACK_AMBIENT_PRESETS = [
    { id: "rain", name: "Дождь" },
    { id: "fireplace", name: "Камин" },
    { id: "ocean", name: "Океан" },
    { id: "white", name: "Белый шум" },
    { id: "lofi", name: "Lo-Fi Radio" },
    { id: "jazz", name: "Jazz Radio" },
    { id: "chill", name: "Space Chill" },
  ];

  let routines = $state([]);
  let loading = $state(true);
  let busy = $state(false);
  let sub = $state("timers");
  let showRoutineForm = $state(false);
  let scenWingOpen = $state(false);
  let confirmDeleteId = $state("");
  let editingId = $state("");

  let timerMinutes = $state(5);
  let timerLabel = $state("");

  let rTime = $state("08:00");
  let rTitle = $state("");
  let rDays = $state([1, 2, 3, 4, 5]);
  let rAction = $state("scenario");
  let rPayload = $state("morning");
  let rVolume = $state("");

  let timers = $derived(Array.isArray($activity.timers) ? $activity.timers : []);
  let activeRoutinesCount = $derived(routines.filter((r) => r.enabled).length);
  let scenarioOptions = $derived([
    ...SCENARIO_PRESETS,
    ...($activity.custom_scenarios || []).map((s) => ({ id: s.id, label: s.name })),
  ]);
  let ambientOptions = $derived(
    Array.isArray($activity.ambient?.presets) && $activity.ambient.presets.length
      ? $activity.ambient.presets
      : FALLBACK_AMBIENT_PRESETS
  );

  function handleWindowKeydown(event) {
    if (event.key !== "Escape") return;
    if (showRoutineForm) resetRoutineForm();
    if (scenWingOpen) scenWingOpen = false;
  }

  function applyStatus(data) {
    if (Array.isArray(data?.routines)) {
      routines = data.routines;
    }
  }

  onMount(() => {
    const ac = new AbortController();
    (async () => {
      try {
        const data = await api("GET", "/api/schedule", undefined, { signal: ac.signal });
        applyStatus(data);
        await refreshActivity();
      } catch (err) {
        if (!ac.signal.aborted) toast(err.message || "Не удалось загрузить расписание", true);
      } finally {
        if (!ac.signal.aborted) loading = false;
      }
    })();
    return () => ac.abort();
  });

  function formatDays(days) {
    if (!Array.isArray(days) || days.length === 0 || days.length === 7) return "Ежедневно";
    const key = [...days].sort((a, b) => a - b).join(",");
    if (key === "1,2,3,4,5") return "Будни";
    if (key === "6,7") return "Выходные";
    return DAYS.filter((d) => days.includes(d.id)).map((d) => d.label).join(", ");
  }

  function formatPayload(action, payload) {
    if (!payload) return "";
    if (action === "scenario") {
      if (payload === "relax") return "Вечер";
      return scenarioOptions.find((s) => s.id === payload)?.label || payload;
    }
    if (action === "ambient") {
      return ambientOptions.find((a) => a.id === payload)?.name || payload;
    }
    return payload;
  }

  function resetRoutineForm() {
    editingId = "";
    showRoutineForm = false;
    rTime = "08:00";
    rTitle = "";
    rDays = [1, 2, 3, 4, 5];
    rAction = "scenario";
    rPayload = "morning";
    rVolume = "";
  }

  function startEdit(r) {
    confirmDeleteId = "";
    editingId = r.id;
    showRoutineForm = true;
    rTime = r.time || "08:00";
    rTitle = r.title || "";
    rDays = Array.isArray(r.days) ? [...r.days] : [];
    rAction = r.action || "say";
    if (rAction === "scenario" && r.payload === "relax") rPayload = "evening";
    else rPayload = r.payload || "";
    rVolume = r.volume ? String(r.volume) : "";
  }

  function toggleDay(dayId) {
    if (rDays.includes(dayId)) rDays = rDays.filter((d) => d !== dayId);
    else rDays = [...rDays, dayId].sort((a, b) => a - b);
  }

  function handleActionChange() {
    if (rAction === "scenario") rPayload = "morning";
    else if (rAction === "dj") rPayload = "Ночной Токио";
    else if (rAction === "ambient") rPayload = "fireplace";
    else rPayload = "";
  }

  async function addQuickTimer(minutes) {
    if (busy) return;
    busy = true;
    try {
      const data = await api("POST", "/api/schedule/timer", {
        minutes,
        label: timerLabel.trim() || `Таймер ${minutes}м`,
      });
      applyStatus(data);
      await refreshActivity();
      toast(`Таймер на ${minutes} мин`);
    } catch (err) {
      toast(err.message, true);
    } finally {
      busy = false;
    }
  }

  async function addCustomTimer() {
    const mins = Number(timerMinutes);
    if (!Number.isFinite(mins) || mins < 1 || mins > 1440) {
      toast("Укажите минуты от 1 до 1440", true);
      return;
    }
    if (busy) return;
    busy = true;
    try {
      const label = timerLabel.trim() || "Напоминание";
      const data = await api("POST", "/api/schedule/timer", { minutes: Math.round(mins), label });
      applyStatus(data);
      timerLabel = "";
      await refreshActivity();
      toast(`Запущено: ${label}`);
    } catch (err) {
      toast(err.message, true);
    } finally {
      busy = false;
    }
  }

  async function cancelTimer(id) {
    if (busy) return;
    busy = true;
    try {
      const data = await api("DELETE", `/api/schedule/timer/${encodeURIComponent(id)}`);
      applyStatus(data);
      await refreshActivity();
      toast("Таймер снят");
    } catch (err) {
      toast(err.message, true);
    } finally {
      busy = false;
    }
  }

  async function submitRoutine() {
    if (!rTime) return toast("Укажите время", true);
    if (rAction === "say" && !rPayload.trim()) return toast("Введите фразу для озвучки", true);
    if (busy) return;
    busy = true;
    try {
      const volNum = rVolume === "" ? null : Number(rVolume);
      const body = {
        title: rTitle.trim(),
        time: rTime,
        days: rDays,
        action: rAction,
        payload: rPayload.trim(),
        volume: Number.isFinite(volNum) ? volNum : null,
      };
      const wasEdit = Boolean(editingId);
      const data = wasEdit
        ? await api("PUT", `/api/schedule/routine/${encodeURIComponent(editingId)}`, body)
        : await api("POST", "/api/schedule/routine", body);
      applyStatus(data);
      resetRoutineForm();
      toast(wasEdit ? "Рутина обновлена" : "Рутина добавлена");
    } catch (err) {
      toast(err.message, true);
    } finally {
      busy = false;
    }
  }

  async function toggleRoutine(r) {
    if (busy) return;
    busy = true;
    try {
      const data = await api("POST", `/api/schedule/routine/${encodeURIComponent(r.id)}/toggle`, { enabled: !r.enabled });
      applyStatus(data);
    } catch (err) {
      toast(err.message, true);
    } finally {
      busy = false;
    }
  }

  async function runRoutineNow(r) {
    if (busy) return;
    busy = true;
    try {
      const res = await api("POST", `/api/schedule/routine/${encodeURIComponent(r.id)}/run`, {});
      await refreshActivity();
      toast(res?.message || `Запущено: ${r.title}`);
    } catch (err) {
      toast(err.message, true);
    } finally {
      busy = false;
    }
  }

  async function deleteRoutine(id) {
    if (busy) return;
    busy = true;
    try {
      const data = await api("DELETE", `/api/schedule/routine/${encodeURIComponent(id)}`);
      applyStatus(data);
      confirmDeleteId = "";
      if (editingId === id) resetRoutineForm();
      toast("Рутина удалена");
    } catch (err) {
      toast(err.message, true);
    } finally {
      busy = false;
    }
  }

  function switchSub(id) {
    sub = id;
    showRoutineForm = false;
    scenWingOpen = false;
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<section class="orbital-air-stage" aria-label="Орбита времени">
  <div class="orbital-air-ring" aria-hidden="true"></div>

  <!-- Top Bar -->
  <div class="orbital-air-top">
    <div class="orbital-air-status">
      {#if timers.length}
        <span class="studio-onair" aria-live="polite">
          <span class="studio-eq live" aria-hidden="true"><i></i><i></i><i></i></span>
          <span>{fmtClock(timers[0].remaining_s)}</span>
        </span>
      {:else}
        <span class="meta">Орбита времени</span>
      {/if}
    </div>

    <div class="seg orbital-air-modes" role="tablist" aria-label="Автоматизации">
      <button type="button" role="tab" aria-selected={sub === "timers"} class:on={sub === "timers"} onclick={() => switchSub("timers")}>
        Таймеры
      </button>
      <button type="button" role="tab" aria-selected={sub === "routines"} class:on={sub === "routines"} onclick={() => switchSub("routines")}>
        Расписание
      </button>
      <button type="button" role="tab" aria-selected={sub === "scenarios"} class:on={sub === "scenarios"} onclick={() => switchSub("scenarios")}>
        Сценарии
      </button>
    </div>

    <div class="orbital-air-right">
      {#if sub === "routines"}
        <button type="button" class="orbital-archive-trigger" class:on={showRoutineForm} onclick={() => { if (showRoutineForm) resetRoutineForm(); else showRoutineForm = true; }}>
          {@html icon("plus")}
          <span>Рутина</span>
        </button>
      {:else if sub === "scenarios"}
        <button type="button" class="orbital-archive-trigger" class:on={scenWingOpen} onclick={() => { scenWingOpen = !scenWingOpen; }}>
          {@html icon("wand")}
          <span>Конструктор</span>
        </button>
      {:else}
        <span class="meta">{activeRoutinesCount} активных рутин</span>
      {/if}
    </div>
  </div>

  {#if sub === "timers"}
    <div class="orbital-air-center">
      {#if timers.length}
        <div class="chrono-active-row">
          {#each timers as t (t.id)}
            <div class="chrono-card">
              <span class="chrono-card-label">{t.label}</span>
              <span class="chrono-digits">{fmtClock(t.remaining_s)}</span>
              <button type="button" class="btn sm ghost" disabled={busy} onclick={() => cancelTimer(t.id)}>
                {@html icon("x")} Снять
              </button>
            </div>
          {/each}
        </div>
      {:else}
        <div class="chrono-idle">
          <span class="chrono-idle-digits">00:00</span>
          <small>Выберите быстрый таймер или задайте свой ниже</small>
        </div>
      {/if}

      <div class="chrono-presets">
        {#each QUICK_TIMERS as qt (qt.minutes)}
          <button type="button" class="chrono-preset-btn" disabled={busy} onclick={() => addQuickTimer(qt.minutes)}>
            {qt.label}
          </button>
        {/each}
      </div>
    </div>

    <div class="orbital-composer-wrap">
      <form class="orbital-composer-capsule" onsubmit={(e) => { e.preventDefault(); addCustomTimer(); }}>
        <div class="game-launch-row">
          <input type="number" min="1" max="1440" step="1" class="chrono-timer-min" aria-label="Минуты" bind:value={timerMinutes} disabled={busy}>
          <input type="text" maxlength="80" class="game-launch-input" placeholder="Подпись (например: Проверить духовку)…" bind:value={timerLabel} disabled={busy}>
          <button type="submit" class="btn primary" disabled={busy}>{@html icon("bell")} Запустить</button>
        </div>
      </form>
    </div>
  {:else if sub === "routines"}
    <div class="orbital-air-center">
      {#if loading}
        <div class="studio-archive-empty"><span class="spin" aria-hidden="true"></span><small>Загрузка…</small></div>
      {:else if !routines.length}
        <div class="studio-archive-empty">
          <b>Расписание пока пусто</b>
          <small>Настройте автозапуск сценариев, сводки или звукового фона по дням недели.</small>
          <button type="button" class="btn sm primary" onclick={() => { showRoutineForm = true; }}>
            {@html icon("plus")} Добавить рутину
          </button>
        </div>
      {:else}
        <div class="chrono-routine-list">
          {#each routines as r (r.id)}
            <div class="chrono-routine-row" class:dimmed={!r.enabled}>
              <label class="sw" title={r.enabled ? "Отключить" : "Включить"}>
                <input type="checkbox" checked={r.enabled} disabled={busy} onchange={() => toggleRoutine(r)}>
                <span class="tr"></span>
              </label>
              <span class="chrono-routine-time">{r.time}</span>
              <div class="chrono-routine-info">
                <div class="chrono-routine-title">
                  <b>{r.title || ACTION_META[r.action]?.label || r.action}</b>
                  {#if r.volume}<span class="badge">гр. {r.volume}%</span>{/if}
                </div>
                <div class="chrono-routine-meta">
                  <span>{ACTION_META[r.action]?.label || r.action}</span>
                  {#if r.payload}<span>· {formatPayload(r.action, r.payload)}</span>{/if}
                  <span>· {formatDays(r.days)}</span>
                </div>
              </div>
              <div class="chrono-scen-acts">
                {#if confirmDeleteId === r.id}
                  <button type="button" class="ib danger" disabled={busy} aria-label="Подтвердить удаление" onclick={() => deleteRoutine(r.id)}>{@html icon("check")}</button>
                  <button type="button" class="ib" disabled={busy} aria-label="Отмена" onclick={() => { confirmDeleteId = ""; }}>{@html icon("x")}</button>
                {:else}
                  <button type="button" class="ib" disabled={busy} title="Запустить" aria-label="Запустить" onclick={() => runRoutineNow(r)}>{@html icon("play", "solid")}</button>
                  <button type="button" class="ib" disabled={busy} title="Изменить" aria-label="Изменить" onclick={() => startEdit(r)}>{@html icon("edit")}</button>
                  <button type="button" class="ib danger" disabled={busy} title="Удалить" aria-label="Удалить" onclick={() => { confirmDeleteId = r.id; }}>{@html icon("trash")}</button>
                {/if}
              </div>
            </div>
          {/each}
        </div>
      {/if}
    </div>

    <div class="orbital-composer-wrap">
      <div class="orbital-composer-capsule">
        <div class="orbital-composer-bar">
          <span class="meta">Сценарии, музыка, фон и сводка по дням недели</span>
          <button type="button" class="btn primary" onclick={() => { showRoutineForm = true; }}>
            {@html icon("plus")} Новая рутина
          </button>
        </div>
      </div>
    </div>

    {#if showRoutineForm}
      <button type="button" class="orbital-archive-scrim" aria-label="Закрыть форму рутины" onclick={resetRoutineForm}></button>
    {/if}

    <aside class="orbital-archive-wing" class:open={showRoutineForm} aria-label="Редактор рутины" aria-hidden={!showRoutineForm}>
      <div class="orbital-archive-head">
        <h2>{@html icon("bell")} {editingId ? "Изменить рутину" : "Новая рутина"}</h2>
        <button type="button" class="ib" title="Закрыть" aria-label="Закрыть" onclick={resetRoutineForm}>
          {@html icon("x")}
        </button>
      </div>
      <div class="orbital-archive-body">
        <form class="chrono-wing-form" onsubmit={(e) => { e.preventDefault(); submitRoutine(); }}>
          <div class="f">
            <label for="sched-r-time">Время</label>
            <input id="sched-r-time" type="time" bind:value={rTime} disabled={busy}>
          </div>
          <div class="f">
            <label for="sched-r-title">Название</label>
            <input id="sched-r-title" type="text" maxlength="80" placeholder="Доброе утро" bind:value={rTitle} disabled={busy}>
          </div>

          <div class="f">
            <span class="lbl">Дни недели</span>
            <div class="day-pills">
              {#each DAYS as d (d.id)}
                <button type="button" class="day-pill" class:active={rDays.includes(d.id)} disabled={busy} onclick={() => toggleDay(d.id)}>{d.label}</button>
              {/each}
              <button type="button" class="day-pill ghost-pill" class:active={rDays.length === 0 || rDays.length === 7} disabled={busy} onclick={() => { rDays = []; }}>Все</button>
              <button type="button" class="day-pill ghost-pill" class:active={rDays.join(",") === "1,2,3,4,5"} disabled={busy} onclick={() => { rDays = [1, 2, 3, 4, 5]; }}>Будни</button>
            </div>
          </div>

          <div class="f">
            <label for="sched-r-act">Действие</label>
            <select id="sched-r-act" bind:value={rAction} onchange={handleActionChange} disabled={busy}>
              {#each Object.entries(ACTION_META) as [val, meta] (val)}
                <option value={val}>{meta.label}</option>
              {/each}
            </select>
          </div>

          <div class="f">
            <label for="sched-r-vol">Громкость</label>
            <select id="sched-r-vol" bind:value={rVolume} disabled={busy}>
              <option value="">Текущая</option>
              {#each [10, 20, 25, 30, 40, 50, 60, 70, 80, 90, 100] as v (v)}
                <option value={String(v)}>{v}%</option>
              {/each}
            </select>
          </div>

          {#if rAction === "scenario"}
            <div class="f">
              <label for="sched-r-scen">Сценарий</label>
              <select id="sched-r-scen" bind:value={rPayload} disabled={busy}>
                {#each scenarioOptions as sc (sc.id)}<option value={sc.id}>{sc.label}</option>{/each}
              </select>
            </div>
          {:else if rAction === "ambient"}
            <div class="f">
              <label for="sched-r-amb">Звуковой фон</label>
              <select id="sched-r-amb" bind:value={rPayload} disabled={busy}>
                {#each ambientOptions as amb (amb.id)}<option value={amb.id}>{amb.name || amb.label}</option>{/each}
              </select>
            </div>
          {:else if rAction !== "briefing"}
            <div class="f">
              <label for="sched-r-pay">Параметры</label>
              <input id="sched-r-pay" type="text" maxlength="300" placeholder={ACTION_META[rAction]?.placeholder || ""} bind:value={rPayload} disabled={busy}>
            </div>
          {/if}

          <button type="submit" class="btn primary" disabled={busy}>
            {@html icon(editingId ? "save" : "plus")} {editingId ? "Сохранить" : "Добавить рутину"}
          </button>
        </form>
      </div>
    </aside>
  {:else}
    <StudioScenarios bind:builderOpen={scenWingOpen} />
  {/if}
</section>
