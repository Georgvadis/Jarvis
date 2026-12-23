<script>
  import { onMount } from "svelte";
  import { api, icon, toast, toastProgress, upload } from "#helpers/core.js";
  import { activity, refreshActivity } from "#state/activity.js";
  import { S, speaker } from "#state/panelState.js";

  const controller = new AbortController();
  const { signal } = controller;
  const epDateFmt = new Intl.DateTimeFormat("ru-RU", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });

  const MODES = [
    { id: "notebook", label: "NotebookLM", ic: "podcast" },
    { id: "debate", label: "Спор", ic: "sparkles" },
    { id: "bedtime", label: "Сказка", ic: "moon" },
    { id: "translator", label: "Переводчик", ic: "globe" },
  ];

  const LANGUAGES = [
    { id: "английский", label: "Английский", code: "EN" },
    { id: "немецкий", label: "Немецкий", code: "DE" },
    { id: "испанский", label: "Испанский", code: "ES" },
    { id: "французский", label: "Французский", code: "FR" },
    { id: "итальянский", label: "Итальянский", code: "IT" },
    { id: "японский", label: "Японский", code: "JA" },
    { id: "китайский", label: "Китайский", code: "ZH" },
    { id: "корейский", label: "Корейский", code: "KO" },
    { id: "турецкий", label: "Турецкий", code: "TR" },
  ];

  const NOTEBOOK_SPARKS = [
    "Разбор главных идей статьи за 2 минуты",
    "Тренды локального ИИ и приватности",
    "Короткий ликбез по квантовым компьютерам",
  ];

  const DEBATE_SPARKS = [
    "Кофе или чай?",
    "Книга лучше экранизации?",
    "Свобода выбора или полный комфорт?",
  ];

  const BEDTIME_SPARKS = [
    "Уютный маяк у ночного океана",
    "Поезд сквозь заснеженный лес",
    "Лавка старинных часов в Токио",
  ];

  let modeTab = $state("notebook");
  let profiles = $derived($speaker?.profiles || S?.profiles || []);
  let nbUrl = $state("");
  let nbText = $state("");
  let nbFile = $state(null);
  let nbTurns = $state(6);
  let showUrl = $state(false);
  let p1 = $state(S.profiles?.[0]?.id || "");
  let p2 = $state(S.profiles?.[1]?.id || "");
  let openPicker = $state(""); // "" | "p1" | "p2"
  let wingOpen = $state(false);
  let dragOver = $state(false);

  let debateTopic = $state("");
  let debateRounds = $state(2);
  let bedtimeTopic = $state("");
  let transLang = $state("английский");
  let busy = $state(false);
  let episodes = $state.raw([]);
  let epLoading = $state(true);
  let epBusy = $state("");
  let expandedEpId = $state("");
  let expandedEpData = $state(null);
  let confirmEpId = $state("");

  let activeMode = $derived($activity.modes?.mode || "normal");
  let activeLang = $derived($activity.modes?.lang || "");
  let sameTransLang = $derived(activeMode === "translator" && activeLang === transLang);
  let debateActive = $derived(Boolean($activity.debate_active));
  let isLiveMode = $derived(debateActive || (modeTab === "translator" && activeMode === "translator") || (modeTab === "bedtime" && activeMode === "bedtime"));
  let selectedLangMeta = $derived(LANGUAGES.find((l) => l.id === transLang) || LANGUAGES[0]);

  $effect(() => {
    if (!profiles.length) return;
    if (!p1 || !profiles.some((p) => p.id === p1)) {
      p1 = profiles[0].id;
    }
    if (profiles.length >= 2 && (!p2 || !profiles.some((p) => p.id === p2))) {
      p2 = profiles.find((p) => p.id !== p1)?.id || profiles[1].id;
    }
  });

  let host1 = $derived(profiles.find((p) => p.id === p1) || profiles[0] || null);
  let host2 = $derived(profiles.find((p) => p.id === p2) || profiles[1] || profiles[0] || null);

  function initialOf(p) {
    return ((p?.name || "?").trim()[0] || "?").toUpperCase();
  }

  function swapHosts() {
    const prev1 = p1;
    p1 = p2;
    p2 = prev1;
    openPicker = "";
  }

  function pickHost(slot, id) {
    if (slot === "p1") p1 = id;
    else p2 = id;
    openPicker = "";
  }

  function handleWindowClick(event) {
    if (!openPicker) return;
    if (!event.target?.closest?.(".orbital-host")) {
      openPicker = "";
    }
  }

  function handleWindowKeydown(event) {
    if (event.key !== "Escape") return;
    if (openPicker) {
      openPicker = "";
    } else if (wingOpen) {
      wingOpen = false;
    }
  }

  async function loadEpisodes() {
    epLoading = true;
    try {
      const res = await api("GET", "/api/podcasts", undefined, { signal });
      if (!signal.aborted && Array.isArray(res?.episodes)) episodes = res.episodes;
    } catch (e) {
      if (!signal.aborted && e?.name !== "AbortError") {
        toast(e?.message || "Не удалось загрузить подкасты", "err");
      }
    } finally {
      if (!signal.aborted) epLoading = false;
    }
  }

  onMount(() => {
    void loadEpisodes();
    return () => controller.abort();
  });

  async function toggleEpTranscript(id) {
    if (expandedEpId === id) {
      expandedEpId = "";
      expandedEpData = null;
      return;
    }
    epBusy = id;
    try {
      const res = await api("GET", `/api/podcasts/${encodeURIComponent(id)}`, undefined, { signal });
      if (!signal.aborted) {
        expandedEpId = id;
        expandedEpData = res;
      }
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      epBusy = "";
    }
  }

  async function playEpisode(id) {
    if (epBusy) return;
    epBusy = id;
    try {
      await api("POST", `/api/podcasts/${encodeURIComponent(id)}/play`, {}, { signal });
      await refreshActivity();
      toast("Воспроизвожу выпуск на колонке");
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      epBusy = "";
    }
  }

  async function sendEpisodeTelegram(ep) {
    if (epBusy) return;
    epBusy = ep.id;
    const prog = toastProgress("Рендерю MP3 и отправляю в Telegram…");
    try {
      await api("POST", `/api/podcasts/${encodeURIComponent(ep.id)}/telegram`, {}, { signal });
      prog.finish("MP3 отправлен в Telegram");
      void loadEpisodes();
    } catch (error) {
      prog.finish(error.message || "Ошибка отправки MP3", true);
    } finally {
      epBusy = "";
    }
  }

  async function saveEpisodeNote(ep) {
    if (epBusy) return;
    epBusy = ep.id;
    try {
      const data = expandedEpData?.id === ep.id
        ? expandedEpData
        : await api("GET", `/api/podcasts/${encodeURIComponent(ep.id)}`, undefined, { signal });
      const lines = (data.turns || []).map((t) => `**${t.speaker || "Ведущий"}:** ${t.text}`);
      await api("POST", "/api/notes/save", {
        title: ep.title,
        content: lines.join("\n\n"),
        tags: ["подкаст"],
        folder: "Подкасты",
      }, { signal });
      toast("Сохранено в CyberNotes");
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      epBusy = "";
    }
  }

  async function deleteEpisode(id) {
    confirmEpId = "";
    if (epBusy) return;
    epBusy = id;
    try {
      await api("DELETE", `/api/podcasts/${encodeURIComponent(id)}`, undefined, { signal });
      episodes = episodes.filter((e) => e.id !== id);
      if (expandedEpId === id) {
        expandedEpId = "";
        expandedEpData = null;
      }
      toast("Выпуск удалён");
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      epBusy = "";
    }
  }

  function onDropFile(event) {
    event.preventDefault();
    dragOver = false;
    const f = event.dataTransfer?.files?.[0];
    if (f) nbFile = f;
  }

  async function submitNotebook(event) {
    event.preventDefault();
    if (busy) return;
    busy = true;
    try {
      if (nbFile) {
        const qs = new URLSearchParams({
          filename: nbFile.name || "doc.txt",
          turns: String(nbTurns),
          ...(p1 ? { p1_id: p1 } : {}),
          ...(p2 && p2 !== p1 ? { p2_id: p2 } : {}),
        }).toString();
        await upload("POST", "/api/notebook/upload?" + qs, nbFile, { signal });
        if (signal.aborted) return;
        nbFile = null;
      } else {
        const url = nbUrl.trim();
        const text = nbText.trim();
        if (!url && !text) {
          busy = false;
          return toast("Укажите ссылку, текст или загрузите файл", true);
        }
        await api("POST", "/api/notebook", {
          url,
          text,
          ...(p1 ? { p1_id: p1 } : {}),
          ...(p2 && p2 !== p1 ? { p2_id: p2 } : {}),
          turns: nbTurns,
        }, { signal });
      }
      if (signal.aborted) return;
      nbUrl = "";
      nbText = "";
      showUrl = false;
      await refreshActivity();
      if (!signal.aborted) toast("Подкаст запущен");
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  async function submitDebate(event) {
    event.preventDefault();
    if (busy) return;
    const topic = debateTopic.trim() || "Что лучше — кофе или чай?";
    busy = true;
    try {
      await api("POST", "/api/debate", {
        topic,
        rounds: debateRounds,
        ...(p1 ? { p1_id: p1 } : {}),
        ...(p2 && p2 !== p1 ? { p2_id: p2 } : {}),
      }, { signal });
      if (signal.aborted) return;
      debateTopic = "";
      await refreshActivity();
      if (!signal.aborted) toast("Мини-спор запущен");
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  async function submitBedtime(event) {
    event.preventDefault();
    if (busy) return;
    busy = true;
    try {
      await api("POST", "/api/modes", { mode: "bedtime", topic: bedtimeTopic.trim() || "уютный маяк у ночного океана" }, { signal });
      if (signal.aborted) return;
      bedtimeTopic = "";
      await refreshActivity();
      if (!signal.aborted) toast("История на ночь запущена");
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  async function toggleTranslator() {
    if (busy) return;
    busy = true;
    const next = activeMode === "translator" && activeLang === transLang ? "off" : "translator";
    try {
      await api("POST", "/api/modes", { mode: next, lang: transLang }, { signal });
      if (signal.aborted) return;
      await refreshActivity();
      if (!signal.aborted) toast(next === "off" ? "Переводчик выключен" : "Переводчик включён");
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  function applySpark(text) {
    if (modeTab === "notebook") nbText = text;
    else if (modeTab === "debate") debateTopic = text;
    else if (modeTab === "bedtime") bedtimeTopic = text;
  }

  let currentSparks = $derived(
    modeTab === "notebook" ? NOTEBOOK_SPARKS
    : modeTab === "debate" ? DEBATE_SPARKS
    : modeTab === "bedtime" ? BEDTIME_SPARKS
    : []
  );
</script>

<svelte:window onclick={handleWindowClick} onkeydown={handleWindowKeydown} />

<section class="orbital-air-stage" aria-label="Орбитальный эфир">
  <div class="orbital-air-ring" aria-hidden="true"></div>

  <!-- Top Bar -->
  <div class="orbital-air-top">
    <div class="orbital-air-status">
      {#if debateActive}
        <span class="studio-onair" aria-live="polite">
          <span class="studio-eq live" aria-hidden="true"><i></i><i></i><i></i></span>
          <span>В эфире</span>
        </span>
      {:else if activeMode === "translator"}
        <span class="badge ok">Переводчик · {activeLang}</span>
      {:else if activeMode === "bedtime"}
        <span class="badge acc">Сказка на ночь</span>
      {/if}
    </div>

    <div class="seg orbital-air-modes" role="tablist" aria-label="Режим эфира">
      {#each MODES as m (m.id)}
        <button
          type="button"
          role="tab"
          aria-selected={modeTab === m.id}
          class:on={modeTab === m.id}
          onclick={() => { modeTab = m.id; openPicker = ""; }}
        >
          {m.label}
        </button>
      {/each}
    </div>

    <button
      type="button"
      class="orbital-archive-trigger"
      class:on={wingOpen}
      aria-expanded={wingOpen}
      onclick={() => { wingOpen = !wingOpen; openPicker = ""; }}
    >
      {@html icon("archive")}
      <span>Архив</span>
      <span class="studio-count">{episodes.length}</span>
    </button>
  </div>

  <!-- Center Stage -->
  <div class="orbital-air-center">
    {#if (modeTab === "notebook" || modeTab === "debate") && profiles.length >= 2}
      <div class="orbital-duet" aria-label="Ведущие эфира">
        <div class="orbital-host">
          <button
            type="button"
            class={"orbital-orb-btn c" + (host1?.color || 1)}
            class:open={openPicker === "p1"}
            class:speaking={debateActive}
            disabled={busy}
            aria-label={`Выбрать ведущего 1: ${host1?.name || ""}`}
            onclick={() => { openPicker = openPicker === "p1" ? "" : "p1"; }}
          >
            {#if host1?.avatar}
              <img src={host1.avatar} alt={host1.name} />
            {:else}
              <span>{initialOf(host1)}</span>
            {/if}
            <span class="orbital-orb-dome" aria-hidden="true"></span>
          </button>

          <div class="orbital-orb-meta">
            <b>{host1?.name || "Ведущий 1"}</b>
            <small>{host1?.tagline || (modeTab === "debate" ? "Участник 1" : "Ведущий 1")}</small>
          </div>

          {#if openPicker === "p1"}
            <div class="host-picker-pop orbital-picker-pop" role="listbox" aria-label="Выбрать ведущего 1">
              {#each profiles as p (p.id)}
                <button type="button" class="host-picker-opt" class:on={p.id === p1} onclick={() => pickHost("p1", p.id)}>
                  <span class={"host-avatar c" + (p.color || 1)}>
                    {#if p.avatar}
                      <img src={p.avatar} alt={p.name} />
                    {:else}
                      {initialOf(p)}
                    {/if}
                  </span>
                  <span>{p.name}</span>
                  {#if p.id === p1}{@html icon("check")}{/if}
                </button>
              {/each}
            </div>
          {/if}
        </div>

        <div class="orbital-bridge">
          <span class="orbital-wave" class:live={isLiveMode} aria-hidden="true">
            <i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i>
          </span>
          <button
            type="button"
            class="orbital-swap-btn"
            title="Поменять ведущих местами"
            aria-label="Поменять ведущих местами"
            onclick={swapHosts}
          >
            {#if modeTab === "debate"}
              <span class="host-vs-label">VS</span>
            {:else}
              {@html icon("repeat")}
            {/if}
          </button>
        </div>

        <div class="orbital-host">
          <button
            type="button"
            class={"orbital-orb-btn c" + (host2?.color || 2)}
            class:open={openPicker === "p2"}
            class:speaking={debateActive}
            disabled={busy}
            aria-label={`Выбрать ведущего 2: ${host2?.name || ""}`}
            onclick={() => { openPicker = openPicker === "p2" ? "" : "p2"; }}
          >
            {#if host2?.avatar}
              <img src={host2.avatar} alt={host2.name} />
            {:else}
              <span>{initialOf(host2)}</span>
            {/if}
            <span class="orbital-orb-dome" aria-hidden="true"></span>
          </button>

          <div class="orbital-orb-meta">
            <b>{host2?.name || "Ведущий 2"}</b>
            <small>{host2?.tagline || (modeTab === "debate" ? "Участник 2" : "Ведущий 2")}</small>
          </div>

          {#if openPicker === "p2"}
            <div class="host-picker-pop orbital-picker-pop" role="listbox" aria-label="Выбрать ведущего 2">
              {#each profiles as p (p.id)}
                <button type="button" class="host-picker-opt" class:on={p.id === p2} onclick={() => pickHost("p2", p.id)}>
                  <span class={"host-avatar c" + (p.color || 1)}>
                    {#if p.avatar}
                      <img src={p.avatar} alt={p.name} />
                    {:else}
                      {initialOf(p)}
                    {/if}
                  </span>
                  <span>{p.name}</span>
                  {#if p.id === p2}{@html icon("check")}{/if}
                </button>
              {/each}
            </div>
          {/if}
        </div>
      </div>
    {:else if modeTab === "bedtime"}
      <div class="orbital-narrator">
        <span class="orbital-narrator-orb" class:speaking={activeMode === "bedtime"} aria-hidden="true">
          {@html icon("moon")}
        </span>
        <div class="orbital-orb-meta">
          <b>Сказка на ночь</b>
          <small>Мягкий голос и спокойный темп</small>
        </div>
      </div>
    {:else if modeTab === "translator"}
      <div class="orbital-trans-stage">
        <div class="orbital-trans-ring">
          <span class="orbital-trans-badge">RU</span>
          <span class="orbital-wave" class:live={activeMode === "translator"} aria-hidden="true">
            <i></i><i></i><i></i><i></i><i></i><i></i><i></i>
          </span>
          <span class="orbital-trans-badge target">{selectedLangMeta.code}</span>
        </div>

        <div class="orbital-lang-pills" role="radiogroup" aria-label="Язык синхронного перевода">
          {#each LANGUAGES as lang (lang.id)}
            <button
              type="button"
              role="radio"
              aria-checked={transLang === lang.id}
              class="orbital-lang-pill"
              class:on={transLang === lang.id}
              disabled={busy}
              onclick={() => { transLang = lang.id; }}
            >
              <span>{lang.label}</span>
              <small>{lang.code}</small>
            </button>
          {/each}
        </div>
      </div>
    {/if}
  </div>

  <!-- Bottom Floating Composer Capsule -->
  <div class="orbital-composer-wrap">
    {#if currentSparks.length}
      <div class="studio-sparks" aria-label="Быстрые идеи">
        {#each currentSparks as spark (spark)}
          <button type="button" class="studio-spark" disabled={busy} onclick={() => applySpark(spark)}>
            {spark}
          </button>
        {/each}
      </div>
    {/if}

    {#if modeTab === "notebook"}
      <form
        class="orbital-composer-capsule"
        class:over={dragOver}
        onsubmit={submitNotebook}
        ondragover={(e) => { e.preventDefault(); dragOver = true; }}
        ondragleave={() => { dragOver = false; }}
        ondrop={onDropFile}
      >
        <textarea
          id="nb-text"
          class="orbital-composer-input"
          rows="2"
          maxlength="10000"
          placeholder="Вставьте тезисы, текст или перетащите PDF, EPUB, FB2, TXT прямо сюда…"
          bind:value={nbText}
          disabled={busy}
        ></textarea>

        {#if showUrl || nbUrl}
          <label class="orbital-url-row" for="nb-url">
            {@html icon("link")}
            <input id="nb-url" type="text" maxlength="500" placeholder="https://youtube.com/… или ссылка на статью" bind:value={nbUrl} disabled={busy}>
          </label>
        {/if}

        <div class="orbital-composer-bar">
          <div class="orbital-composer-tools">
            {#if nbFile}
              <span class="composer-file-pill" title={nbFile.name}>
                <span>{nbFile.name}</span>
                <button type="button" aria-label="Убрать файл" onclick={() => { nbFile = null; }}>
                  {@html icon("x")}
                </button>
              </span>
            {:else}
              <label class="orbital-tool-btn">
                {@html icon("upload")}
                <span>Файл</span>
                <input type="file" accept=".pdf,.epub,.fb2,.txt,.md" hidden onchange={(e) => { nbFile = e.currentTarget.files?.[0] || null; e.currentTarget.value = ""; }}>
              </label>
            {/if}

            <button
              type="button"
              class="orbital-tool-btn"
              class:on={showUrl || Boolean(nbUrl)}
              onclick={() => { showUrl = !showUrl; }}
            >
              {@html icon("link")}
              <span>Ссылка</span>
            </button>
          </div>

          <div class="orbital-composer-cta">
            <div class="seg sm studio-turn-seg" role="group" aria-label="Число реплик">
              {#each [4, 6, 8] as t (t)}
                <button type="button" class:on={nbTurns === t} onclick={() => { nbTurns = t; }}>{t} {t === 4 ? "реплики" : "реплик"}</button>
              {/each}
            </div>
            <button type="submit" class="btn primary" disabled={busy || debateActive}>
              {@html icon("play", "solid")} В эфир
            </button>
          </div>
        </div>
      </form>
    {:else if modeTab === "debate"}
      <form class="orbital-composer-capsule" onsubmit={submitDebate}>
        <input
          id="deb-topic"
          class="orbital-composer-input"
          type="text"
          maxlength="300"
          placeholder="О чём поспорят ведущие? Например: Кофе или чай?"
          bind:value={debateTopic}
          disabled={busy}
        >
        <div class="orbital-composer-bar">
          <div class="seg sm studio-turn-seg" role="group" aria-label="Раунды">
            {#each [2, 3, 4] as r (r)}
              <button type="button" class:on={debateRounds === r} onclick={() => { debateRounds = r; }}>{r} раунда</button>
            {/each}
          </div>
          <button type="submit" class="btn primary" disabled={busy || debateActive}>
            {@html icon("play", "solid")} Запустить спор
          </button>
        </div>
      </form>
    {:else if modeTab === "bedtime"}
      <form class="orbital-composer-capsule" onsubmit={submitBedtime}>
        <input
          id="bed-topic"
          class="orbital-composer-input"
          type="text"
          maxlength="200"
          placeholder="Сюжет истории на ночь…"
          bind:value={bedtimeTopic}
          disabled={busy}
        >
        <div class="orbital-composer-bar">
          <span class="meta">Спокойный голос и автозатухание</span>
          <button type="submit" class="btn primary" disabled={busy}>
            {@html icon("moon")} Слушать сказку
          </button>
        </div>
      </form>
    {:else}
      <div class="orbital-composer-capsule">
        <div class="orbital-composer-bar">
          <span class="meta">
            {activeMode === "translator" ? `Активен синхронный перевод: ${activeLang}` : "Говорите фразы — колонка переведёт вслух"}
          </span>
          <button type="button" class="btn" class:primary={!sameTransLang} disabled={busy} onclick={toggleTranslator}>
            {@html icon(sameTransLang ? "stop" : "play", "solid")}
            {sameTransLang ? "Выключить" : activeMode === "translator" ? "Переключить язык" : "Включить переводчик"}
          </button>
        </div>
      </div>
    {/if}
  </div>

  <!-- Slide-Out Frosted Archive Wing (L2) -->
  {#if wingOpen}
    <button type="button" class="orbital-archive-scrim" aria-label="Закрыть архив" onclick={() => { wingOpen = false; }}></button>
  {/if}

  <aside class="orbital-archive-wing" class:open={wingOpen} aria-label="Архив эфиров" aria-hidden={!wingOpen}>
    <div class="orbital-archive-head">
      <h2>
        {@html icon("archive")} Архив эфиров
        {#if episodes.length}
          <span class="studio-count">{episodes.length}</span>
        {/if}
      </h2>
      <div class="orbital-archive-head-acts">
        <button type="button" class="ib" title="Обновить архив" aria-label="Обновить архив" disabled={epLoading} onclick={loadEpisodes}>
          {@html icon("refresh")}
        </button>
        <button type="button" class="ib" title="Закрыть" aria-label="Закрыть архив" onclick={() => { wingOpen = false; }}>
          {@html icon("x")}
        </button>
      </div>
    </div>

    <div class="orbital-archive-body">
      {#if epLoading}
        <div class="studio-archive-empty">
          <span class="spin" aria-hidden="true"></span>
          <small>Загружаю архив…</small>
        </div>
      {:else if !episodes.length}
        <div class="studio-archive-empty">
          <div class="studio-archive-art" aria-hidden="true">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">
              <rect x="2" y="5" width="20" height="14" rx="3" />
              <circle cx="8" cy="12" r="2.2" />
              <circle cx="16" cy="12" r="2.2" />
              <line x1="10.2" y1="12" x2="13.8" y2="12" />
            </svg>
          </div>
          <b>Архив пока пуст</b>
          <small>Готовые подкасты и споры автоматически сохраняются здесь вместе с MP3.</small>
        </div>
      {:else}
        <div class="studio-ep-list">
          {#each episodes as ep (ep.id)}
            {@const isOpen = expandedEpId === ep.id}
            <article class="studio-ep-row">
              <div class="studio-ep-main">
                <button
                  type="button"
                  class="studio-ep-play"
                  title="Прослушать на колонке"
                  aria-label="Прослушать на колонке"
                  disabled={debateActive || epBusy === ep.id}
                  onclick={() => playEpisode(ep.id)}
                >
                  {@html icon("play", "solid")}
                </button>

                <div class="studio-ep-meta">
                  <b title={ep.title}>{ep.title}</b>
                  <small>
                    <span>{ep.kind === "debate" ? "Спор" : "Подкаст"}</span>
                    <span>· {ep.turns_count} репл.</span>
                    {#if ep.created_at}<span>· {epDateFmt.format(new Date(ep.created_at * 1000))}</span>{/if}
                    {#if ep.has_mp3}<span class="badge ok">MP3</span>{/if}
                  </small>
                </div>

                <div class="studio-ep-acts">
                  <button type="button" class="ib" class:on={isOpen} title="Текст выпуска" aria-label="Текст выпуска" disabled={epBusy === ep.id} onclick={() => toggleEpTranscript(ep.id)}>
                    {@html icon("eye")}
                  </button>
                  <a class="ib" href={`/api/podcasts/${encodeURIComponent(ep.id)}/mp3`} download={`podcast-${ep.id}.mp3`} title="Скачать MP3" aria-label="Скачать MP3">
                    {@html icon("download")}
                  </a>
                  <button type="button" class="ib" title="Отправить MP3 в Telegram" aria-label="Отправить MP3 в Telegram" disabled={epBusy === ep.id} onclick={() => sendEpisodeTelegram(ep)}>
                    {@html icon("send")}
                  </button>
                  <button type="button" class="ib" title="Сохранить в CyberNotes" aria-label="Сохранить в CyberNotes" disabled={epBusy === ep.id} onclick={() => saveEpisodeNote(ep)}>
                    {@html icon("note")}
                  </button>
                  {#if confirmEpId === ep.id}
                    <button type="button" class="ib danger" aria-label="Подтвердить удаление" onclick={() => deleteEpisode(ep.id)}>{@html icon("check")}</button>
                    <button type="button" class="ib" aria-label="Отмена" onclick={() => { confirmEpId = ""; }}>{@html icon("x")}</button>
                  {:else}
                    <button type="button" class="ib danger" title="Удалить выпуск" aria-label="Удалить выпуск" onclick={() => { confirmEpId = ep.id; }}>{@html icon("trash")}</button>
                  {/if}
                </div>
              </div>

              <div class="studio-ep-drawer" class:open={isOpen && Boolean(expandedEpData?.turns?.length)}>
                <div class="studio-ep-drawer-inner">
                  {#if isOpen && expandedEpData?.turns?.length}
                    <div class="studio-ep-turns">
                      {#each expandedEpData.turns as t, idx (idx)}
                        <p class="studio-ep-turn"><b>{t.speaker || "Ведущий"}:</b> {t.text}</p>
                      {/each}
                    </div>
                  {/if}
                </div>
              </div>
            </article>
          {/each}
        </div>
      {/if}
    </div>
  </aside>
</section>
