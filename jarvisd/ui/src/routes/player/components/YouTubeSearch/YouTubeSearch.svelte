<script>
  import { onMount } from "svelte";
  import { icon, toast } from "#helpers/core.js";
  import { speaker } from "#state/panelState.js";
  import {
    music,
    playMusicAction,
    playOptimisticTrack,
    setYoutubeLike,
    subscribeLikes,
    youtubeSearch,
  } from "#state/player.js";
  import qStyles from "../PlayerQueue/PlayerQueue.module.css";
  import styles from "./YouTubeSearch.module.css";

  let query = $state("");
  let lastQuery = $state("");
  let kind = $state("video");
  let sort = $state("relevance");
  let date = $state("");
  let duration = $state("");
  let live = $state(false);
  let showFilters = $state(false);
  let items = $state.raw([]);
  let loading = $state(false);
  let error = $state("");
  let busy = $state(false);
  let likedSet = $state.raw(new Set());
  let searchSeq = 0;
  let searchCtrl = null;

  let pluginReady = $derived(Boolean($speaker?.youtube?.plugin));
  let youtubeSigned = $derived(
    Boolean($speaker?.youtube?.plugin && ($speaker?.youtube?.account?.signed_in || $speaker?.youtube?.set)),
  );
  let hasFilters = $derived(
    kind !== "video" || sort !== "relevance" || date !== "" || (kind !== "playlist" && (duration !== "" || live)),
  );

  onMount(() => {
    const unsubLikes = subscribeLikes((ids) => {
      likedSet = new Set(ids);
    });
    return () => {
      searchCtrl?.abort();
      unsubLikes();
    };
  });

  async function runSearch(raw = query) {
    const q = String(raw || "").trim();
    if (!q || !pluginReady) return;
    lastQuery = q;
    searchCtrl?.abort();
    const ctrl = new AbortController();
    searchCtrl = ctrl;
    const seq = ++searchSeq;
    loading = true;
    error = "";
    try {
      const data = await youtubeSearch(
        { q, type: kind, sort, date, duration, live },
        { signal: ctrl.signal },
      );
      if (seq !== searchSeq) return;
      items = data?.items || [];
    } catch (failure) {
      if (ctrl.signal.aborted || seq !== searchSeq) return;
      error = failure?.message || "Не удалось выполнить поиск";
    } finally {
      if (seq === searchSeq) loading = false;
    }
  }

  function submit(event) {
    event.preventDefault();
    void runSearch(query);
  }

  function onFilterChange() {
    const activeQuery = query.trim() || lastQuery;
    if (activeQuery) {
      void runSearch(activeQuery);
    }
  }

  function resetFilters() {
    kind = "video";
    sort = "relevance";
    date = "";
    duration = "";
    live = false;
    onFilterChange();
  }

  function clearSearch() {
    searchCtrl?.abort();
    query = "";
    lastQuery = "";
    items = [];
    error = "";
    loading = false;
  }

  async function playVideo(item) {
    if (!item?.ID || busy) return;
    busy = true;
    try {
      await playOptimisticTrack(item, {
        action: "id",
        query: item.ID,
        title: item.Title || "",
        author: item.Author || "",
      });
    } finally {
      busy = false;
    }
  }

  function queueVideo(item) {
    if (!item?.ID || busy) return;
    busy = true;
    void (async () => {
      try {
        const ok = await music({
          action: "queue",
          query: item.ID,
          title: item.Title || "",
          author: item.Author || "",
        });
        if (ok) toast("Добавлено в очередь");
      } finally {
        busy = false;
      }
    })();
  }

  async function playPlaylist(item, shuffle = false) {
    if (!item?.ID || busy) return;
    busy = true;
    try {
      await playMusicAction({ action: "playlist", id: item.ID, shuffle });
    } finally {
      busy = false;
    }
  }

  function toggleLike(item, event) {
    if (!item?.ID || busy || !youtubeSigned) return;
    const nextLiked = !likedSet.has(item.ID);
    busy = true;
    void (async () => {
      try {
        await setYoutubeLike(item.ID, nextLiked, item, event?.currentTarget);
      } finally {
        busy = false;
      }
    })();
  }

  const WAVE_TILES = [
    { mood: "", label: "Моя волна", sub: "Под твой вкус", ic: "radio", grad: "radial-gradient(200px 140px at 25% 20%, rgba(217,155,112,0.40), rgba(30,24,20,0.86))" },
    { mood: "sleep", label: "Сон", sub: "Тихий эмбиент", ic: "moon", grad: "radial-gradient(200px 140px at 25% 20%, rgba(124,196,246,0.34), rgba(20,24,34,0.86))" },
    { mood: "chill", label: "Релакс", sub: "Тёплый чиллаут", ic: "waves", grad: "radial-gradient(200px 140px at 25% 20%, rgba(111,212,192,0.34), rgba(18,28,26,0.86))" },
    { mood: "focus", label: "Фокус", sub: "Без слов", ic: "sparkles", grad: "radial-gradient(200px 140px at 25% 20%, rgba(192,174,236,0.36), rgba(24,20,34,0.86))" },
    { mood: "energy", label: "Энергия", sub: "Быстрый ритм", ic: "bolt", grad: "radial-gradient(200px 140px at 25% 20%, rgba(242,193,102,0.34), rgba(32,26,18,0.86))" },
    { mood: "party", label: "Хиты", sub: "Проверенное", ic: "music", grad: "radial-gradient(200px 140px at 25% 20%, rgba(240,122,143,0.34), rgba(32,20,24,0.86))" },
  ];

  async function startWave(mood = "", fresh = false) {
    if (busy || !pluginReady) return;
    busy = true;
    try {
      await playMusicAction({ action: "wave", mood, fresh });
    } finally {
      busy = false;
    }
  }

  function itemMeta(item) {
    if (item.kind === "playlist") {
      return [item.Author, item.Count || "Плейлист YouTube"].filter(Boolean).join(" · ");
    }
    return [item.Author, item.Views, item.Published].filter(Boolean).join(" · ");
  }
</script>

{#if pluginReady}
  <div class="ms-stage" aria-label="Поиск на YouTube">
    <form class="ms-search-row" onsubmit={submit}>
      <label class="mq-field">
        {@html icon("search")}
        <input
          type="text"
          placeholder="Запрос на YouTube или ссылка…"
          autocomplete="off"
          aria-label="Поиск на YouTube"
          bind:value={query}
        />
        {#if query || lastQuery}
          <button
            class="ms-clear"
            type="button"
            aria-label="Очистить поиск"
            onclick={clearSearch}
          >
            {@html icon("x")}
          </button>
        {/if}
      </label>

      <button
        type="button"
        class="mq-icon-btn ms-filter-btn"
        class:on={showFilters || hasFilters}
        aria-label="Фильтры поиска"
        aria-expanded={showFilters}
        data-tip="Фильтры"
        onclick={() => { showFilters = !showFilters; }}
      >
        <svg class="ic" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
          <path d="M4 7h10M18 7h2M4 17h4M12 17h8" />
          <circle cx="16" cy="7" r="2" />
          <circle cx="10" cy="17" r="2" />
        </svg>
        {#if hasFilters}<span class="ms-filter-dot" aria-hidden="true"></span>{/if}
      </button>

      <button
        class="dj-btn-go"
        type="submit"
        disabled={loading || !query.trim()}
      >
        <span>{loading ? "Ищу…" : "Найти"}</span>
      </button>
    </form>

    {#if showFilters}
      <div class="ms-filters">
        <div class="dj-sleep-seg" role="group" aria-label="Тип результатов">
          {#each [["video", "Видео"], ["playlist", "Плейлисты"], ["all", "Всё"]] as [value, label] (value)}
            <button
              type="button"
              class="dj-sbtn"
              class:on={kind === value}
              aria-pressed={kind === value}
              onclick={() => {
                if (kind === value) return;
                kind = value;
                if (kind === "playlist") {
                  duration = "";
                  live = false;
                }
                onFilterChange();
              }}
            >
              {label}
            </button>
          {/each}
        </div>

        <select class="ms-select" aria-label="Сортировка" bind:value={sort} onchange={onFilterChange}>
          <option value="relevance">По релевантности</option>
          <option value="date">По дате</option>
          <option value="views">По просмотрам</option>
          <option value="rating">По рейтингу</option>
        </select>

        <select class="ms-select" aria-label="Дата загрузки" bind:value={date} onchange={onFilterChange}>
          <option value="">За всё время</option>
          <option value="hour">За час</option>
          <option value="today">Сегодня</option>
          <option value="week">За неделю</option>
          <option value="month">За месяц</option>
          <option value="year">За год</option>
        </select>

        {#if kind !== "playlist"}
          <select class="ms-select" aria-label="Длительность" bind:value={duration} onchange={onFilterChange}>
            <option value="">Любая длина</option>
            <option value="short">До 4 мин</option>
            <option value="medium">4–20 мин</option>
            <option value="long">Более 20 мин</option>
          </select>

          <button
            type="button"
            class="ms-chip"
            class:on={live}
            aria-pressed={live}
            onclick={() => {
              live = !live;
              onFilterChange();
            }}
          >
            {@html icon("radio")}<span>Эфиры</span>
          </button>
        {/if}

        {#if hasFilters}
          <button type="button" class="ms-chip" onclick={resetFilters}>Сбросить</button>
        {/if}
      </div>
    {/if}

    {#if error}
      <p class={styles.errorNote}>{error}</p>
    {/if}

    {#if loading && !items.length}
      <p class="mq-empty">Ищу на YouTube…</p>
    {:else if items.length}
      {@const featured = items[0]}
      {@const sideItems = items.slice(1, 3)}
      {@const restItems = items.slice(3)}
      <div class="ms-mosaic">
        <button
          type="button"
          class="ms-mosaic-big"
          disabled={busy || !featured.ID}
          onclick={() => (featured.kind === "playlist" ? playPlaylist(featured, false) : playVideo(featured))}
        >
          {#if featured.Thumb}<img src={featured.Thumb} alt="" loading="lazy" />{/if}
          <span class="ms-scrim" aria-hidden="true"></span>
          {#if featured.Duration || featured.Count}
            <span class="ms-dur">{featured.Duration || featured.Count}</span>
          {/if}
          <span class="ms-tile-txt">
            <b>{featured.Title || featured.ID}</b>
            <small>{itemMeta(featured)}</small>
          </span>
        </button>

        <div class="ms-mosaic-side">
          {#each sideItems as item (`${item.kind}:${item.ID}`)}
            <button
              type="button"
              class="ms-mosaic-sm"
              disabled={busy || !item.ID}
              onclick={() => (item.kind === "playlist" ? playPlaylist(item, false) : playVideo(item))}
            >
              {#if item.Thumb}<img src={item.Thumb} alt="" loading="lazy" />{/if}
              <span class="ms-scrim" aria-hidden="true"></span>
              <span class="ms-tile-txt">
                <b>{item.Title || item.ID}</b>
                <small>{item.Author || item.Duration || item.Count || ""}</small>
              </span>
            </button>
          {/each}
        </div>
      </div>

      {#if restItems.length}
        <div class="ms-rest-grid">
          {#each restItems as item (`${item.kind}:${item.ID}`)}
            {@const liked = item.kind === "video" && likedSet.has(item.ID)}
            <div class="ms-rest-card">
              <button
                type="button"
                class="ms-rest-hit"
                disabled={busy || !item.ID}
                onclick={() => (item.kind === "playlist" ? playPlaylist(item, false) : playVideo(item))}
              >
                <span class="ms-rest-art">
                  {#if item.Thumb}<img src={item.Thumb} alt="" loading="lazy" />{:else}{@html icon("music")}{/if}
                </span>
                <span class="ms-rest-meta">
                  <b>{item.Title || item.ID}</b>
                  <small>{itemMeta(item)}</small>
                </span>
              </button>
              <div class="ms-rest-acts">
                {#if item.kind !== "playlist" && youtubeSigned}
                  <button type="button" class={["tl-act", { liked }]} disabled={busy}
                    aria-label={liked ? "Убрать лайк" : "Поставить лайк"}
                    onclick={(event) => toggleLike(item, event)}>
                    {@html icon("heart")}
                  </button>
                {/if}
                {#if item.kind !== "playlist"}
                  <button type="button" class="tl-act" disabled={busy}
                    aria-label="В очередь" onclick={() => queueVideo(item)}>
                    {@html icon("plus")}
                  </button>
                {/if}
              </div>
            </div>
          {/each}
        </div>
      {/if}
    {:else if lastQuery && !loading && !error}
      <p class="mq-empty">По запросу «{lastQuery}» ничего не найдено</p>
    {:else}
      <div class="ms-mosaic" role="group" aria-label="Радиоволна YouTube Music">
        <button
          type="button"
          class="ms-mosaic-big wave-hero"
          disabled={busy}
          onclick={() => startWave("", false)}
        >
          <span class="ms-wave-ic" aria-hidden="true">{@html icon("radio")}</span>
          <span class="ms-tile-txt">
            <b>Моя волна</b>
            <small>Под твой вкус · YouTube Music</small>
          </span>
        </button>

        <div class="ms-mosaic-side">
          <button
            type="button"
            class="ms-mosaic-sm wave-side focus"
            disabled={busy}
            onclick={() => startWave("focus", false)}
          >
            <span class="ms-wave-ic" aria-hidden="true">{@html icon("sparkles")}</span>
            <span class="ms-tile-txt">
              <b>Фокус</b>
              <small>Без слов и лишнего шума</small>
            </span>
          </button>

          <button
            type="button"
            class="ms-mosaic-sm wave-side energy"
            disabled={busy}
            onclick={() => startWave("energy", false)}
          >
            <span class="ms-wave-ic" aria-hidden="true">{@html icon("bolt")}</span>
            <span class="ms-tile-txt">
              <b>Энергия</b>
              <small>Быстрый ритм и драйв</small>
            </span>
          </button>
        </div>
      </div>

      <div class="ms-waves" role="group" aria-label="Другие настроения">
        <button type="button" class="ms-chip" disabled={busy} onclick={() => startWave("sleep", false)}>
          {@html icon("moon")}<span>Сон</span>
        </button>
        <button type="button" class="ms-chip" disabled={busy} onclick={() => startWave("chill", false)}>
          {@html icon("waves")}<span>Релакс</span>
        </button>
        <button type="button" class="ms-chip" disabled={busy} onclick={() => startWave("party", false)}>
          {@html icon("music")}<span>Хиты</span>
        </button>
        <button type="button" class="ms-chip" disabled={busy} onclick={() => startWave("other", true)}>
          {@html icon("shuffle")}<span>Другая</span>
        </button>
      </div>
    {/if}
  </div>
{:else}
  <section class="plg-empty">
    <p class="muted">Плагин YouTube не подключён или выключен.</p>
    <a class="dj-btn-go" href="/connections/youtube">{@html icon("music")} <span>Подключить YouTube</span></a>
  </section>
{/if}
