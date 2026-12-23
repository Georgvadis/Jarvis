<script>
  import { onMount } from "svelte";
  import { icon, toast } from "#helpers/core.js";
  import { speaker } from "#state/panelState.js";
  import {
    playMusicAction,
    playOptimisticTrack,
    readCachedExplore,
    readCachedHome,
    setYoutubeLike,
    subscribeLikes,
    youtubeArtist,
    youtubeExplore,
    youtubeHome,
    youtubePlaylistItems,
    youtubeRelated,
    youtubeSearch,
    youtubeSuggest,
    youtubeVibe,
  } from "#state/player.js";
  import styles from "./YouTubeSearch.module.css";

  const RECENT_KEY = "yt_recent_searches_v1";

  const MAIN_TABS = [
    { id: "home", label: "Для вас" },
    { id: "explore", label: "Навигатор" },
  ];

  const SEARCH_TABS = [
    { id: "all", label: "Всё" },
    { id: "songs", label: "Треки" },
    { id: "artists", label: "Исполнители" },
    { id: "albums", label: "Альбомы" },
    { id: "playlists", label: "Плейлисты" },
    { id: "videos", label: "Видео" },
  ];

  const VIBE_PRESETS = [
    "Ночной синтвейв для дороги",
    "Бодрый русский рок 2000-х",
    "Как Animal Джаз, но поспокойнее",
    "Тёплый джаз и лоу-фай для вечера",
    "Энергичная электроника для работы",
  ];

  function readRecent() {
    if (typeof localStorage === "undefined") return [];
    try {
      const arr = JSON.parse(localStorage.getItem(RECENT_KEY) || "[]");
      return Array.isArray(arr) ? arr.filter((s) => typeof s === "string" && s.trim()).slice(0, 8) : [];
    } catch {
      return [];
    }
  }

  function persistRecent(next) {
    recent = next;
    if (typeof localStorage === "undefined") return;
    try {
      localStorage.setItem(RECENT_KEY, JSON.stringify(next));
    } catch {}
  }

  function saveRecent(q) {
    const clean = String(q || "").trim();
    if (!clean) return;
    persistRecent([clean, ...recent.filter((x) => x.toLowerCase() !== clean.toLowerCase())].slice(0, 8));
  }

  function removeRecent(item, event) {
    event?.stopPropagation();
    persistRecent(recent.filter((x) => x !== item));
  }

  function clearRecent(event) {
    event?.stopPropagation();
    persistRecent([]);
  }

  // Primary navigation
  let mainTab = $state("home"); // "home" | "explore"
  let navStack = $state.raw([]); // [{ type: "artist"|"collection"|"category"|"similar"|"vibe", ... }]
  let activeView = $derived(navStack.length ? navStack[navStack.length - 1] : null);

  // Search bar & rich autocomplete
  let query = $state("");
  let lastQuery = $state("");
  let searchFilter = $state("all");
  let recent = $state.raw(readRecent());
  let searchWrapEl = $state(null);
  let popoverOpen = $state(false);
  let suggestTexts = $state.raw([]);
  let suggestEntities = $state.raw([]);
  let suggestLoading = $state(false);
  let activeSuggestIdx = $state(-1);

  // Structured search results
  let searchData = $state.raw(null);
  let searchLoading = $state(false);
  let searchError = $state("");

  // Home (FEmusic_home)
  const initialHome = readCachedHome();
  let homeShelves = $state.raw(initialHome?.shelves || []);
  let homeCont = $state(initialHome?.continuation || "");
  let homeLoading = $state(false);
  let homeMoreLoading = $state(false);
  let homeError = $state("");
  let sentinelEl = $state(null);

  // Explore (FEmusic_explore + moods & genres)
  const initialExplore = readCachedExplore();
  let exploreShelves = $state.raw(initialExplore?.shelves || []);
  let categoryGroups = $state.raw(initialExplore?.category_groups || []);
  let exploreLoading = $state(false);
  let exploreError = $state("");

  // Current playing track related
  let currentSimilar = $state.raw([]);
  let currentSimilarSeedId = $state("");

  // AI Vibe
  let vibePrompt = $state("");
  let vibeLastPrompt = $state("");
  let vibeSource = $state("");
  let vibeTracks = $state.raw([]);
  let vibeLoading = $state(false);
  let vibeError = $state("");

  // Bio expand for Artist page
  let bioExpanded = $state(false);

  let busy = $state(false);
  let likedSet = $state.raw(new Set());
  let searchSeq = 0;
  let suggestSeq = 0;
  let homeSeq = 0;
  let exploreSeq = 0;
  let viewSeq = 0;
  let vibeSeq = 0;
  let currentSimilarSeq = 0;
  let searchCtrl = null;
  let suggestCtrl = null;
  let debounceTimer = null;
  let suggestTimer = null;

  let pluginReady = $derived(Boolean($speaker?.youtube?.plugin));
  let youtubeSigned = $derived(
    Boolean($speaker?.youtube?.plugin && ($speaker?.youtube?.account?.signed_in || $speaker?.youtube?.set)),
  );
  let currentTrack = $derived($speaker?.music?.track?.ID ? $speaker.music.track : null);
  let playingId = $derived($speaker?.music?.track?.ID || "");
  let qActive = $derived(Boolean(lastQuery.trim()));

  let dropdownTexts = $derived(query.trim().length >= 2 ? suggestTexts : recent);
  let dropdownEntities = $derived(query.trim().length >= 2 ? suggestEntities : []);
  let showPopover = $derived(
    popoverOpen && pluginReady && (dropdownTexts.length > 0 || dropdownEntities.length > 0 || (query.trim().length >= 2 && suggestLoading)),
  );

  $effect(() => {
    const id = currentTrack?.ID || "";
    if (!pluginReady || !id) {
      currentSimilarSeedId = "";
      currentSimilar = [];
      return;
    }
    if (id !== currentSimilarSeedId) {
      void loadCurrentSimilar(id);
    }
  });

  $effect(() => {
    if (!sentinelEl || !homeCont || mainTab !== "home" || qActive || activeView) return;
    const io = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting) && !homeMoreLoading && homeCont) {
          void loadMoreHome();
        }
      },
      { rootMargin: "240px" },
    );
    io.observe(sentinelEl);
    return () => io.disconnect();
  });

  onMount(() => {
    const unsubLikes = subscribeLikes((ids) => {
      likedSet = new Set(ids);
    });
    const onDocClick = (event) => {
      if (searchWrapEl && !searchWrapEl.contains(event.target)) {
        popoverOpen = false;
        activeSuggestIdx = -1;
      }
    };
    document.addEventListener("pointerdown", onDocClick);

    if (pluginReady) {
      void loadHome(false);
    }

    return () => {
      document.removeEventListener("pointerdown", onDocClick);
      searchCtrl?.abort();
      suggestCtrl?.abort();
      clearTimeout(debounceTimer);
      clearTimeout(suggestTimer);
      unsubLikes();
    };
  });

  async function loadCurrentSimilar(id) {
    currentSimilarSeedId = id;
    const seq = ++currentSimilarSeq;
    try {
      const data = await youtubeRelated(id);
      if (seq !== currentSimilarSeq) return;
      currentSimilar = Array.isArray(data?.tracks) ? data.tracks : [];
    } catch {
      if (seq === currentSimilarSeq) currentSimilar = [];
    }
  }

  async function loadHome(refresh = false) {
    if (!pluginReady) return;
    const seq = ++homeSeq;
    if (!homeShelves.length || refresh) homeLoading = true;
    homeError = "";
    try {
      const data = await youtubeHome({ refresh });
      if (seq !== homeSeq) return;
      homeShelves = Array.isArray(data?.shelves) ? data.shelves : [];
      homeCont = data?.continuation || "";
    } catch (err) {
      if (seq !== homeSeq) return;
      if (!homeShelves.length) {
        homeError = err?.message || "Не удалось загрузить главную YouTube Music";
      }
    } finally {
      if (seq === homeSeq) homeLoading = false;
    }
  }

  async function loadMoreHome() {
    if (!pluginReady || !homeCont || homeMoreLoading) return;
    homeMoreLoading = true;
    const token = homeCont;
    try {
      const data = await youtubeHome({ continuation: token });
      const more = Array.isArray(data?.shelves) ? data.shelves : [];
      if (more.length) {
        homeShelves = [...homeShelves, ...more];
      }
      homeCont = data?.continuation && data.continuation !== token ? data.continuation : "";
    } catch {
      homeCont = "";
    } finally {
      homeMoreLoading = false;
    }
  }

  async function loadExplore(refresh = false) {
    if (!pluginReady) return;
    const seq = ++exploreSeq;
    if (!exploreShelves.length || refresh) exploreLoading = true;
    exploreError = "";
    try {
      const data = await youtubeExplore({ refresh });
      if (seq !== exploreSeq) return;
      exploreShelves = Array.isArray(data?.shelves) ? data.shelves : [];
      categoryGroups = Array.isArray(data?.category_groups) ? data.category_groups : [];
    } catch (err) {
      if (seq !== exploreSeq) return;
      if (!exploreShelves.length) {
        exploreError = err?.message || "Не удалось загрузить навигатор YouTube Music";
      }
    } finally {
      if (seq === exploreSeq) exploreLoading = false;
    }
  }

  async function fetchSuggestions(raw) {
    const q = String(raw || "").trim();
    if (!pluginReady || q.length < 2) {
      suggestTexts = [];
      suggestEntities = [];
      suggestLoading = false;
      return;
    }
    suggestCtrl?.abort();
    const ctrl = new AbortController();
    suggestCtrl = ctrl;
    const seq = ++suggestSeq;
    suggestLoading = true;
    try {
      const data = await youtubeSuggest(q, { signal: ctrl.signal });
      if (seq !== suggestSeq) return;
      suggestTexts = Array.isArray(data?.items) ? data.items : [];
      suggestEntities = Array.isArray(data?.entities) ? data.entities : [];
      activeSuggestIdx = -1;
    } catch {
      if (ctrl.signal.aborted || seq !== suggestSeq) return;
      suggestTexts = [];
      suggestEntities = [];
    } finally {
      if (seq === suggestSeq) suggestLoading = false;
    }
  }

  async function runSearch(raw = query, filter = searchFilter) {
    const q = String(raw || "").trim();
    if (!q || !pluginReady) return;
    clearTimeout(debounceTimer);
    clearTimeout(suggestTimer);
    popoverOpen = false;
    activeSuggestIdx = -1;
    navStack = [];
    lastQuery = q;
    searchFilter = filter;
    searchCtrl?.abort();
    const ctrl = new AbortController();
    searchCtrl = ctrl;
    const seq = ++searchSeq;
    searchLoading = true;
    searchError = "";
    try {
      const data = await youtubeSearch({ q, type: filter, structured: true }, { signal: ctrl.signal });
      if (seq !== searchSeq) return;
      searchData = data;
      saveRecent(q);
    } catch (err) {
      if (ctrl.signal.aborted || seq !== searchSeq) return;
      searchError = err?.message || "Не удалось выполнить поиск";
    } finally {
      if (seq === searchSeq) searchLoading = false;
    }
  }

  function onQueryInput() {
    clearTimeout(debounceTimer);
    clearTimeout(suggestTimer);
    popoverOpen = true;
    activeSuggestIdx = -1;
    const q = query.trim();
    if (!q) {
      suggestTexts = [];
      suggestEntities = [];
      clearSearch(true);
      return;
    }
    if (q.length < 2) {
      suggestTexts = [];
      suggestEntities = [];
      return;
    }
    suggestTimer = setTimeout(() => void fetchSuggestions(q), 160);
    debounceTimer = setTimeout(() => void runSearch(q, searchFilter), 420);
  }

  function onQueryKeydown(event) {
    if (event.key === "Escape") {
      if (popoverOpen) {
        event.stopPropagation();
        popoverOpen = false;
        activeSuggestIdx = -1;
      }
      return;
    }
    if (!showPopover || !dropdownTexts.length) return;
    if (event.key === "ArrowDown") {
      event.preventDefault();
      activeSuggestIdx = (activeSuggestIdx + 1) % dropdownTexts.length;
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      activeSuggestIdx = activeSuggestIdx <= 0 ? dropdownTexts.length - 1 : activeSuggestIdx - 1;
    } else if (event.key === "Enter" && activeSuggestIdx >= 0) {
      event.preventDefault();
      const picked = dropdownTexts[activeSuggestIdx];
      query = picked;
      void runSearch(picked, "all");
    }
  }

  function submit(event) {
    event.preventDefault();
    void runSearch(query, "all");
  }

  function clearSearch(keepFocus = false) {
    clearTimeout(debounceTimer);
    clearTimeout(suggestTimer);
    searchCtrl?.abort();
    suggestCtrl?.abort();
    query = "";
    lastQuery = "";
    searchData = null;
    searchError = "";
    searchLoading = false;
    suggestTexts = [];
    suggestEntities = [];
    activeSuggestIdx = -1;
    if (!keepFocus) popoverOpen = false;
  }

  function switchMainTab(id) {
    mainTab = id;
    navStack = [];
    if (id === "explore" && !exploreShelves.length) {
      void loadExplore(false);
    } else if (id === "home" && !homeShelves.length) {
      void loadHome(false);
    }
  }

  function popView() {
    viewSeq++;
    navStack = navStack.slice(0, -1);
    bioExpanded = false;
  }

  function updateTopView(patch) {
    if (!navStack.length) return;
    const next = navStack.slice();
    next[next.length - 1] = { ...next[next.length - 1], ...patch };
    navStack = next;
  }

  async function openArtist(id, fallbackName = "", event = null) {
    event?.stopPropagation();
    if (!id || !pluginReady) return;
    popoverOpen = false;
    bioExpanded = false;
    const seq = ++viewSeq;
    navStack = [...navStack, { type: "artist", id, name: fallbackName, loading: true, error: "", data: null }];
    try {
      const data = await youtubeArtist(id);
      if (seq !== viewSeq) return;
      updateTopView({ loading: false, data, name: data?.name || fallbackName });
    } catch (err) {
      if (seq !== viewSeq) return;
      updateTopView({ loading: false, error: err?.message || "Не удалось загрузить страницу исполнителя" });
    }
  }

  async function openCollection(col, event = null) {
    event?.stopPropagation();
    if (!col?.ID || !pluginReady) return;
    popoverOpen = false;
    const seq = ++viewSeq;
    navStack = [...navStack, { type: "collection", col, loading: true, error: "", tracks: [] }];
    try {
      const data = await youtubePlaylistItems(col.ID, false);
      if (seq !== viewSeq) return;
      updateTopView({ loading: false, tracks: Array.isArray(data?.tracks) ? data.tracks : [] });
    } catch (err) {
      if (seq !== viewSeq) return;
      updateTopView({ loading: false, error: err?.message || "Не удалось загрузить треклист" });
    }
  }

  async function openCategory(cat, event = null) {
    event?.stopPropagation();
    if (!cat?.Params || !pluginReady) return;
    popoverOpen = false;
    const seq = ++viewSeq;
    navStack = [...navStack, { type: "category", title: cat.Title, color: cat.Color || "", params: cat.Params, loading: true, error: "", shelves: [] }];
    try {
      const data = await youtubeExplore({ params: cat.Params });
      if (seq !== viewSeq) return;
      updateTopView({ loading: false, title: data?.title || cat.Title, shelves: Array.isArray(data?.shelves) ? data.shelves : [] });
    } catch (err) {
      if (seq !== viewSeq) return;
      updateTopView({ loading: false, error: err?.message || "Не удалось загрузить категорию" });
    }
  }

  async function openSimilar(seed, event = null) {
    event?.stopPropagation();
    if (!seed?.ID || !pluginReady) return;
    popoverOpen = false;
    const seq = ++viewSeq;
    navStack = [...navStack, { type: "similar", seed, loading: true, error: "", tracks: [] }];
    try {
      const data = await youtubeRelated(seed.ID, { refresh: true });
      if (seq !== viewSeq) return;
      updateTopView({ loading: false, tracks: Array.isArray(data?.tracks) ? data.tracks : [] });
    } catch (err) {
      if (seq !== viewSeq) return;
      updateTopView({ loading: false, error: err?.message || "Не удалось найти похожие треки" });
    }
  }

  function openVibeView() {
    popoverOpen = false;
    if (activeView?.type === "vibe") {
      popView();
      return;
    }
    navStack = [...navStack, { type: "vibe" }];
  }

  async function runVibe(raw = vibePrompt) {
    const clean = String(raw || "").trim();
    if (!pluginReady || clean.length < 2) return;
    vibePrompt = clean;
    vibeLastPrompt = clean;
    const seq = ++vibeSeq;
    vibeLoading = true;
    vibeError = "";
    try {
      const data = await youtubeVibe(clean);
      if (seq !== vibeSeq) return;
      vibeSource = data?.source || "";
      vibeTracks = Array.isArray(data?.tracks) ? data.tracks : [];
      if (!vibeTracks.length) vibeError = "Не удалось подобрать треки по этому описанию.";
    } catch (err) {
      if (seq !== vibeSeq) return;
      vibeError = err?.message || "Не удалось выполнить AI-подбор";
    } finally {
      if (seq === vibeSeq) vibeLoading = false;
    }
  }

  function handleEntityClick(item, event = null) {
    event?.stopPropagation();
    if (!item?.ID) return;
    if (item.Kind === "artist") {
      void openArtist(item.ID, item.Title);
    } else if (item.Kind === "album" || item.Kind === "playlist") {
      void openCollection(item);
    } else {
      popoverOpen = false;
      void playTrack(item);
    }
  }

  async function playTrack(item) {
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

  async function playAllTracks(list, shuffle = false) {
    const clean = (list || [])
      .filter((t) => t?.ID && t.Kind !== "artist" && t.Kind !== "album" && t.Kind !== "playlist")
      .slice(0, 40)
      .map((t) => ({ id: t.ID, title: t.Title || "", author: t.Author || "" }));
    if (!clean.length || busy) return;
    busy = true;
    try {
      await playMusicAction({ action: "tracks", tracks: clean, shuffle });
      toast(shuffle ? `Запущено вперемешку (${clean.length})` : `Запущена подборка (${clean.length})`);
    } finally {
      busy = false;
    }
  }

  async function playCollection(id, shuffle = false, event = null) {
    event?.stopPropagation();
    if (!id || busy) return;
    busy = true;
    try {
      await playMusicAction({ action: "playlist", id, shuffle });
    } finally {
      busy = false;
    }
  }

  async function startWave(mood = "") {
    if (!pluginReady || busy) return;
    busy = true;
    try {
      await playMusicAction({ action: "wave", mood });
    } finally {
      busy = false;
    }
  }

  function queueTrack(item, event) {
    event?.stopPropagation();
    if (!item?.ID) return;
    void playMusicAction({
      action: "queue",
      query: item.ID,
      title: item.Title || "",
      author: item.Author || "",
    });
    toast(`В очереди: ${item.Title || item.ID}`);
  }

  async function toggleLike(item, event) {
    event?.stopPropagation();
    if (!item?.ID) return;
    if (!youtubeSigned) {
      toast("Войдите в YouTube Music в разделе Подключения", true);
      return;
    }
    await setYoutubeLike(item.ID, !likedSet.has(item.ID), item);
  }

  function thumbOf(item) {
    return item?.Thumb || (item?.ID && item?.Kind !== "artist" && item?.Kind !== "album" && item?.Kind !== "playlist"
      ? `https://i.ytimg.com/vi/${item.ID}/mqdefault.jpg`
      : "");
  }

  function kindBadge(kind) {
    switch (kind) {
      case "artist": return "Исполнитель";
      case "album": return "Альбом";
      case "playlist": return "Плейлист";
      case "video": return "Видео";
      default: return "Трек";
    }
  }

  function shelfTargetFilter(title = "") {
    const low = title.toLowerCase();
    if (low.includes("исполнит") || low.includes("artist")) return "artists";
    if (low.includes("альбом") || low.includes("album")) return "albums";
    if (low.includes("плейлист") || low.includes("playlist")) return "playlists";
    if (low.includes("видео") || low.includes("клип") || low.includes("video")) return "videos";
    if (low.includes("трек") || low.includes("композ") || low.includes("песн") || low.includes("song")) return "songs";
    return "";
  }
</script>

{#snippet trackRow(track)}
  {@const isPlaying = playingId === track.ID}
  <div
    class={[styles.trackRow, { [styles.playing]: isPlaying }]}
    role="button"
    tabindex="0"
    onclick={() => handleEntityClick(track)}
    onkeydown={(e) => {
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        handleEntityClick(track);
      }
    }}
  >
    <div class={[styles.thumbWrap, { [styles.roundThumb]: track.Kind === "artist" }]}>
      {#if thumbOf(track)}
        <img class={styles.thumbImg} src={thumbOf(track)} alt="" loading="lazy" />
      {:else}
        <span class={styles.coverFallback}>{@html icon(track.Kind === "artist" ? "user" : "music")}</span>
      {/if}
      {#if track.Kind !== "artist"}
        <span class={styles.thumbOverlay} aria-hidden="true">
          {#if isPlaying}
            <span class={styles.eqBars}><i></i><i></i><i></i></span>
          {:else}
            {@html icon("play")}
          {/if}
        </span>
      {/if}
    </div>
    <div class={styles.trackInfo}>
      <span class={styles.trackTitle}>{track.Title}</span>
      <span class={styles.trackSub}>
        {#if track.ArtistID && track.Author}
          <button
            type="button"
            class={styles.artistLink}
            onclick={(e) => openArtist(track.ArtistID, track.Author, e)}
          >
            {track.Author}
          </button>
        {:else}
          {track.Author || track.Subtitle || kindBadge(track.Kind)}
        {/if}
        {#if track.Album}
          <span class={styles.metaSep}>·</span>
          <span>{track.Album}</span>
        {/if}
      </span>
    </div>
    {#if track.Duration}
      <span class={styles.durText}>{track.Duration}</span>
    {/if}
    {#if track.Kind !== "artist" && track.Kind !== "album" && track.Kind !== "playlist"}
      <div class={styles.rowBtns}>
        <button
          type="button"
          class={styles.iconBtn}
          title="Похожие треки"
          aria-label="Похожие треки"
          onclick={(e) => openSimilar(track, e)}
        >
          {@html icon("sparkles")}
        </button>
        <button
          type="button"
          class={[styles.iconBtn, { [styles.liked]: likedSet.has(track.ID) }]}
          title={likedSet.has(track.ID) ? "Убрать лайк" : "Нравится"}
          aria-label="Лайк"
          onclick={(e) => toggleLike(track, e)}
        >
          {@html icon("heart")}
        </button>
        <button
          type="button"
          class={styles.iconBtn}
          title="Добавить в очередь"
          aria-label="В очередь"
          onclick={(e) => queueTrack(track, e)}
        >
          {@html icon("plus")}
        </button>
      </div>
    {/if}
  </div>
{/snippet}

{#snippet cardItem(item)}
  {@const isArtist = item.Kind === "artist"}
  {@const isPlayableCol = item.Kind === "album" || item.Kind === "playlist"}
  <div
    class={[styles.coverCard, { [styles.artistCard]: isArtist }]}
    role="button"
    tabindex="0"
    onclick={() => handleEntityClick(item)}
    onkeydown={(e) => {
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        handleEntityClick(item);
      }
    }}
  >
    <div class={[styles.tileCover, { [styles.tileRound]: isArtist }]}>
      {#if thumbOf(item)}
        <img class={styles.tileImg} src={thumbOf(item)} alt="" loading="lazy" />
      {:else}
        <span class={styles.coverFallback}>{@html icon(isArtist ? "user" : "music")}</span>
      {/if}
      {#if !isArtist}
        <button
          type="button"
          class={styles.coverPlayBtn}
          title={`Слушать ${item.Title}`}
          aria-label={`Слушать ${item.Title}`}
          onclick={(e) => (isPlayableCol ? playCollection(item.ID, false, e) : (e.stopPropagation(), playTrack(item)))}
        >
          {@html icon("play")}
        </button>
      {/if}
    </div>
    <span class={styles.tileTitle}>{item.Title}</span>
    <span class={styles.tileSub}>
      {item.Subtitle || item.Author || kindBadge(item.Kind)}
    </span>
  </div>
{/snippet}

{#snippet renderShelf(shelf, showMoreBtn = false)}
  {#if shelf?.items?.length}
    <div class={styles.block}>
      <div class={styles.blockHead}>
        <div class={styles.headTitleWrap}>
          {#if shelf.subtitle}
            <span class={styles.blockEyebrow}>{shelf.subtitle}</span>
          {/if}
          {#if shelf.title}
            <h3 class={styles.blockTitle}>{shelf.title}</h3>
          {/if}
        </div>
        <div class={styles.headRight}>
          {#if shelf.kind === "tracks"}
            <button
              type="button"
              class={styles.miniAction}
              disabled={busy}
              onclick={() => playAllTracks(shelf.items, false)}
            >
              {@html icon("play")}
              <span>Слушать</span>
            </button>
            <button
              type="button"
              class={styles.miniIcon}
              disabled={busy}
              title="Вперемешку"
              aria-label="Вперемешку"
              onclick={() => playAllTracks(shelf.items, true)}
            >
              {@html icon("shuffle")}
            </button>
          {/if}
          {#if showMoreBtn && shelfTargetFilter(shelf.title)}
            <button
              type="button"
              class={styles.moreBtn}
              onclick={() => runSearch(lastQuery, shelfTargetFilter(shelf.title))}
            >
              Все
            </button>
          {/if}
        </div>
      </div>

      {#if shelf.kind === "categories"}
        <div class={styles.catGrid}>
          {#each shelf.items as cat, i (`cat:${cat.Params}:${i}`)}
            <button
              type="button"
              class={styles.catTile}
              style={cat.Color ? `--cat-color: ${cat.Color}` : ""}
              onclick={(e) => openCategory(cat, e)}
            >
              <span class={styles.catBar} aria-hidden="true"></span>
              <span class={styles.catLabel}>{cat.Title}</span>
            </button>
          {/each}
        </div>
      {:else if shelf.kind === "tracks"}
        <div class={styles.trackGrid}>
          {#each shelf.items as item, i (`tr:${item.ID}:${i}`)}
            {@render trackRow(item)}
          {/each}
        </div>
      {:else}
        <div class={styles.cardGrid}>
          {#each shelf.items as item, i (`cd:${item.ID}:${i}`)}
            {@render cardItem(item)}
          {/each}
        </div>
      {/if}
    </div>
  {/if}
{/snippet}

<section class={styles.showcase}>
  <!-- Unified Search Bar + AI button + Rich Autocomplete Popover -->
  <div class={styles.topBar}>
    <div class={styles.searchWrap} bind:this={searchWrapEl}>
      <form class={styles.searchForm} onsubmit={submit}>
        <label class={styles.searchShell}>
          <span class={styles.searchIcon}>{@html icon("search")}</span>
          <input
            type="text"
            bind:value={query}
            oninput={onQueryInput}
            onfocus={() => { popoverOpen = true; }}
            onkeydown={onQueryKeydown}
            placeholder="Поиск треков, исполнителей, альбомов..."
            aria-label="Поиск в YouTube Music"
            autocomplete="off"
          />
          {#if query || lastQuery}
            <button
              type="button"
              class={styles.clearBtn}
              onclick={() => clearSearch(false)}
              aria-label="Очистить поиск"
            >
              {@html icon("x")}
            </button>
          {/if}
          <button
            type="button"
            class={[styles.aiPill, { [styles.aiPillActive]: activeView?.type === "vibe" }]}
            title="AI-подбор по описанию вайба"
            aria-label="AI-подбор"
            onclick={openVibeView}
          >
            {@html icon("sparkles")}
            <span>AI</span>
          </button>
          <button
            type="submit"
            class={styles.inlineSubmit}
            disabled={!query.trim()}
            aria-label="Найти"
            title="Найти (Enter)"
          >
            {@html icon("right")}
          </button>
        </label>
      </form>

      {#if showPopover}
        <div class={styles.popover} role="listbox" aria-label="Подсказки поиска">
          {#if dropdownEntities.length}
            <div class={styles.popoverHead}><span>Быстрый переход</span></div>
            {#each dropdownEntities as ent, i (`ent:${ent.Kind}:${ent.ID}:${i}`)}
              <div
                class={styles.entityRow}
                role="option"
                aria-selected="false"
                tabindex="-1"
                onpointerdown={(e) => {
                  e.preventDefault();
                  handleEntityClick(ent);
                }}
              >
                <div class={[styles.entityThumb, { [styles.roundThumb]: ent.Kind === "artist" }]}>
                  {#if thumbOf(ent)}
                    <img class={styles.thumbImg} src={thumbOf(ent)} alt="" />
                  {:else}
                    <span class={styles.coverFallback}>{@html icon(ent.Kind === "artist" ? "user" : "music")}</span>
                  {/if}
                </div>
                <div class={styles.entityMeta}>
                  <span class={styles.entityTitle}>{ent.Title}</span>
                  <span class={styles.entitySub}>
                    {kindBadge(ent.Kind)}{ent.Author ? ` · ${ent.Author}` : ent.Plays ? ` · ${ent.Plays}` : ""}
                  </span>
                </div>
                <span class={styles.entityArrow}>{@html icon(ent.Kind === "song" || ent.Kind === "video" ? "play" : "right")}</span>
              </div>
            {/each}
          {/if}

          {#if dropdownTexts.length}
            <div class={[styles.popoverHead, dropdownEntities.length ? styles.popoverDivider : ""]}>
              <span>{query.trim().length >= 2 ? "Запросы" : "Недавние"}</span>
              {#if query.trim().length < 2 && recent.length}
                <button type="button" class={styles.popoverClear} onclick={clearRecent}>
                  Очистить
                </button>
              {/if}
            </div>
            {#each dropdownTexts as text, idx (`txt:${text}:${idx}`)}
              <div
                class={[styles.popoverItem, { [styles.popoverActive]: idx === activeSuggestIdx }]}
                role="option"
                aria-selected={idx === activeSuggestIdx}
                tabindex="-1"
                onpointerdown={(e) => {
                  e.preventDefault();
                  query = text;
                  void runSearch(text, "all");
                }}
              >
                <span class={styles.popoverIc}>
                  {@html icon(query.trim().length >= 2 ? "search" : "clock")}
                </span>
                <span class={styles.popoverText}>{text}</span>
                {#if query.trim().length < 2}
                  <button
                    type="button"
                    class={styles.popoverRemove}
                    aria-label={`Удалить ${text}`}
                    onpointerdown={(e) => {
                      e.preventDefault();
                      e.stopPropagation();
                      removeRecent(text, e);
                    }}
                  >
                    {@html icon("x")}
                  </button>
                {/if}
              </div>
            {/each}
          {:else if suggestLoading && !dropdownEntities.length}
            <div class={styles.popoverEmpty}>Ищу подсказки…</div>
          {/if}
        </div>
      {/if}
    </div>
  </div>

  {#if !pluginReady}
    <p class={styles.emptyState}>Плагин YouTube Music не активен на колонке.</p>
  {:else if activeView}
    <!-- Drill-down Navigation Stack -->
    <div class={styles.drilldown}>
      <button type="button" class={styles.backBtn} onclick={popView}>
        {@html icon("left")}
        <span>Назад</span>
      </button>

      {#if activeView.type === "artist"}
        {#if activeView.loading}
          <div class={styles.skeletonGrid}>
            {#each Array(6) as _, i (i)}<div class={styles.skeletonRow}></div>{/each}
          </div>
        {:else if activeView.error}
          <p class={styles.errState}>{activeView.error}</p>
        {:else if activeView.data}
          {@const artist = activeView.data}
          <div class={styles.artistHero}>
            <div class={styles.artistAvatar}>
              {#if artist.thumb}
                <img class={styles.tileImg} src={artist.thumb} alt={artist.name} />
              {:else}
                <span class={styles.coverFallback}>{@html icon("user")}</span>
              {/if}
            </div>
            <div class={styles.artistMeta}>
              <span class={styles.kindBadge}>Исполнитель</span>
              <h3 class={styles.artistName}>{artist.name}</h3>
              <p class={styles.artistStats}>
                {[artist.listeners, artist.subscribers ? `${artist.subscribers} подписчиков` : ""].filter(Boolean).join(" · ")}
              </p>
              <div class={styles.colActions}>
                {#if artist.top_songs_playlist_id || artist.play_playlist_id}
                  <button
                    type="button"
                    class={[styles.actionBtn, styles.actionPrimary]}
                    disabled={busy}
                    onclick={(e) => playCollection(artist.top_songs_playlist_id || artist.play_playlist_id, false, e)}
                  >
                    {@html icon("play")}
                    <span>Слушать</span>
                  </button>
                  <button
                    type="button"
                    class={styles.actionBtn}
                    disabled={busy}
                    onclick={(e) => playCollection(artist.radio_playlist_id || artist.top_songs_playlist_id || artist.play_playlist_id, true, e)}
                  >
                    {@html icon("radio")}
                    <span>Микс</span>
                  </button>
                {/if}
              </div>
              {#if artist.description}
                <button type="button" class={styles.bioToggle} onclick={() => { bioExpanded = !bioExpanded; }}>
                  <p class={[styles.artistBio, { [styles.bioOpen]: bioExpanded }]}>{artist.description}</p>
                </button>
              {/if}
            </div>
          </div>

          <div class={styles.sections}>
            {#each artist.shelves || [] as shelf, i (`as:${shelf.title}:${i}`)}
              {@render renderShelf(shelf)}
            {/each}
          </div>
        {/if}
      {:else if activeView.type === "collection"}
        {@const col = activeView.col}
        <div class={styles.colHeader}>
          <div class={styles.colCoverWrap}>
            {#if col.Thumb}
              <img class={styles.colCoverImg} src={col.Thumb} alt={col.Title} />
            {:else}
              <span class={styles.coverFallback}>{@html icon("music")}</span>
            {/if}
          </div>
          <div class={styles.colMeta}>
            <span class={styles.kindBadge}>{kindBadge(col.Kind)}</span>
            <h3 class={styles.colTitle}>{col.Title}</h3>
            <p class={styles.colSub}>
              {#if col.ArtistID && col.Author}
                <button type="button" class={styles.artistLink} onclick={(e) => openArtist(col.ArtistID, col.Author, e)}>
                  {col.Author}
                </button>
              {:else}
                {col.Subtitle || col.Author || kindBadge(col.Kind)}
              {/if}
              {activeView.tracks?.length ? ` · ${activeView.tracks.length} треков` : ""}
            </p>
            <div class={styles.colActions}>
              <button
                type="button"
                class={[styles.actionBtn, styles.actionPrimary]}
                disabled={busy || activeView.loading || !activeView.tracks?.length}
                onclick={(e) => playCollection(col.ID, false, e)}
              >
                {@html icon("play")}
                <span>Слушать всё</span>
              </button>
              <button
                type="button"
                class={styles.actionBtn}
                disabled={busy || activeView.loading || !activeView.tracks?.length}
                onclick={(e) => playCollection(col.ID, true, e)}
              >
                {@html icon("shuffle")}
                <span>Вперемешку</span>
              </button>
            </div>
          </div>
        </div>
        {#if activeView.loading}
          <div class={styles.skeletonGrid}>
            {#each Array(6) as _, i (i)}<div class={styles.skeletonRow}></div>{/each}
          </div>
        {:else if activeView.error}
          <p class={styles.errState}>{activeView.error}</p>
        {:else if !activeView.tracks?.length}
          <p class={styles.emptyState}>В этой подборке пока нет доступных треков.</p>
        {:else}
          <div class={styles.trackGrid}>
            {#each activeView.tracks as track, i (`ct:${track.ID}:${i}`)}
              {@render trackRow({ ...track, Kind: "song" })}
            {/each}
          </div>
        {/if}
      {:else if activeView.type === "category"}
        <div class={styles.catPageHead}>
          <span class={styles.catPageDot} style={activeView.color ? `background:${activeView.color}` : ""}></span>
          <h3 class={styles.colTitle}>{activeView.title}</h3>
        </div>
        {#if activeView.loading}
          <div class={styles.skeletonGrid}>
            {#each Array(6) as _, i (i)}<div class={styles.skeletonRow}></div>{/each}
          </div>
        {:else if activeView.error}
          <p class={styles.errState}>{activeView.error}</p>
        {:else}
          <div class={styles.sections}>
            {#each activeView.shelves || [] as shelf, i (`cats:${shelf.title}:${i}`)}
              {@render renderShelf(shelf)}
            {/each}
          </div>
        {/if}
      {:else if activeView.type === "similar"}
        {@const seed = activeView.seed}
        <div class={styles.colHeader}>
          <div class={styles.colCoverWrap}>
            <img class={styles.colCoverImg} src={thumbOf(seed)} alt={seed.Title} />
          </div>
          <div class={styles.colMeta}>
            <span class={styles.kindBadge}>Похожие треки</span>
            <h3 class={styles.colTitle}>{seed.Title}</h3>
            <p class={styles.colSub}>{seed.Author || "YouTube Music"}</p>
            <div class={styles.colActions}>
              <button
                type="button"
                class={[styles.actionBtn, styles.actionPrimary]}
                disabled={busy || !activeView.tracks?.length}
                onclick={() => playAllTracks(activeView.tracks, false)}
              >
                {@html icon("play")}
                <span>Слушать все</span>
              </button>
              <button
                type="button"
                class={styles.actionBtn}
                disabled={busy || !activeView.tracks?.length}
                onclick={() => playAllTracks(activeView.tracks, true)}
              >
                {@html icon("shuffle")}
                <span>Вперемешку</span>
              </button>
            </div>
          </div>
        </div>
        {#if activeView.loading}
          <div class={styles.skeletonGrid}>
            {#each Array(6) as _, i (i)}<div class={styles.skeletonRow}></div>{/each}
          </div>
        {:else if activeView.error}
          <p class={styles.errState}>{activeView.error}</p>
        {:else}
          <div class={styles.trackGrid}>
            {#each activeView.tracks || [] as track, i (`sim:${track.ID}:${i}`)}
              {@render trackRow({ ...track, Kind: "song" })}
            {/each}
          </div>
        {/if}
      {:else if activeView.type === "vibe"}
        <div class={styles.vibeBox}>
          <div class={styles.headTitleWrap}>
            <span class={styles.kindBadge}>AI-куратор</span>
            <h3 class={styles.colTitle}>Подбор по описанию вайба</h3>
          </div>
          <form class={styles.vibeForm} onsubmit={(e) => { e.preventDefault(); void runVibe(vibePrompt); }}>
            <input
              type="text"
              class={styles.vibeInput}
              bind:value={vibePrompt}
              placeholder="Например: мрачный синтвейв для ночной дороги..."
              aria-label="Описание вайба"
            />
            <button
              type="submit"
              class={[styles.actionBtn, styles.actionPrimary]}
              disabled={vibeLoading || vibePrompt.trim().length < 2}
            >
              {@html icon("sparkles")}
              <span>{vibeLoading ? "Подбираю…" : "Подобрать"}</span>
            </button>
          </form>
          <div class={styles.chipStrip}>
            {#each VIBE_PRESETS as preset}
              <button type="button" class={styles.chip} disabled={vibeLoading} onclick={() => runVibe(preset)}>
                {preset}
              </button>
            {/each}
          </div>
        </div>
        {#if vibeLoading}
          <p class={styles.emptyState}>Джарвис подбирает треки под «{vibeLastPrompt}»…</p>
          <div class={styles.skeletonGrid}>
            {#each Array(9) as _, i (i)}<div class={styles.skeletonRow}></div>{/each}
          </div>
        {:else if vibeError}
          <p class={styles.errState}>{vibeError}</p>
        {:else if vibeTracks.length}
          <div class={styles.block}>
            <div class={styles.blockHead}>
              <h3 class={styles.blockTitle}>{vibeSource === "ai" ? "AI-подборка" : "Подборка"}: «{vibeLastPrompt}»</h3>
              <div class={styles.headRight}>
                <button type="button" class={styles.miniAction} disabled={busy} onclick={() => playAllTracks(vibeTracks, false)}>
                  {@html icon("play")}
                  <span>Слушать</span>
                </button>
                <button type="button" class={styles.miniIcon} disabled={busy} aria-label="Вперемешку" onclick={() => playAllTracks(vibeTracks, true)}>
                  {@html icon("shuffle")}
                </button>
              </div>
            </div>
            <div class={styles.trackGrid}>
              {#each vibeTracks as track, i (`vb:${track.ID}:${i}`)}
                {@render trackRow({ ...track, Kind: "song" })}
              {/each}
            </div>
          </div>
        {/if}
      {/if}
    </div>
  {:else if qActive}
    <!-- Structured YTM Search Results -->
    <div class={styles.navBar}>
      <div class={styles.modeTabs} role="tablist" aria-label="Тип поиска">
        {#each SEARCH_TABS as tab}
          <button
            type="button"
            class={[styles.modeTab, { [styles.modeTabActive]: searchFilter === tab.id }]}
            role="tab"
            aria-selected={searchFilter === tab.id}
            onclick={() => runSearch(lastQuery, tab.id)}
          >
            {tab.label}
          </button>
        {/each}
      </div>
    </div>

    {#if searchError}
      <p class={styles.errState}>{searchError}</p>
    {:else if searchLoading && !searchData}
      <div class={styles.skeletonGrid}>
        {#each Array(9) as _, i (i)}<div class={styles.skeletonRow}></div>{/each}
      </div>
    {:else if !searchData?.items?.length && !searchData?.shelves?.length}
      <p class={styles.emptyState}>По запросу «{lastQuery}» ничего не найдено.</p>
    {:else}
      <div class={[styles.sections, { [styles.dimmed]: searchLoading }]}>
        {#if searchFilter === "all" && searchData?.top_result}
          {@const top = searchData.top_result}
          <div class={[styles.topSplit, { [styles.topSingle]: !top.sub_items?.length }]}>
            <div class={styles.block}>
              <div class={styles.blockHead}><h3 class={styles.blockTitle}>Топ-результат</h3></div>
              <div
                class={styles.spotlight}
                role="button"
                tabindex="0"
                onclick={() => handleEntityClick(top)}
                onkeydown={(e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    handleEntityClick(top);
                  }
                }}
              >
                <div class={[styles.spotlightCover, { [styles.tileRound]: top.Kind === "artist" }]}>
                  {#if thumbOf(top)}
                    <img class={styles.tileImg} src={thumbOf(top)} alt="" />
                  {:else}
                    <span class={styles.coverFallback}>{@html icon(top.Kind === "artist" ? "user" : "music")}</span>
                  {/if}
                </div>
                <div class={styles.spotlightBody}>
                  <span class={styles.kindBadge}>{kindBadge(top.Kind)}</span>
                  <h4 class={styles.spotlightTitle}>{top.Title}</h4>
                  <p class={styles.spotlightSub}>{top.Subtitle || top.Author || ""}</p>
                  <div class={styles.spotlightActions}>
                    <button
                      type="button"
                      class={[styles.actionBtn, styles.actionPrimary]}
                      onclick={(e) => {
                        e.stopPropagation();
                        if (top.Kind === "artist") void openArtist(top.ID, top.Title);
                        else if (top.Kind === "album" || top.Kind === "playlist") void playCollection(top.ID, false, e);
                        else void playTrack(top);
                      }}
                    >
                      {@html icon(top.Kind === "artist" ? "user" : "play")}
                      <span>{top.Kind === "artist" ? "Открыть" : "Слушать"}</span>
                    </button>
                    {#if top.Kind === "song" || top.Kind === "video"}
                      <button type="button" class={styles.actionBtn} onclick={(e) => openSimilar(top, e)}>
                        {@html icon("sparkles")}
                        <span>Похожие</span>
                      </button>
                    {/if}
                  </div>
                </div>
              </div>
            </div>

            {#if top.sub_items?.length}
              <div class={styles.block}>
                <div class={styles.blockHead}>
                  <h3 class={styles.blockTitle}>Популярное</h3>
                  <button type="button" class={styles.miniAction} disabled={busy} onclick={() => playAllTracks(top.sub_items, false)}>
                    {@html icon("play")}
                    <span>Слушать</span>
                  </button>
                </div>
                <div class={styles.trackList}>
                  {#each top.sub_items.slice(0, 4) as item, i (`sub:${item.ID}:${i}`)}
                    {@render trackRow(item)}
                  {/each}
                </div>
              </div>
            {/if}
          </div>
        {/if}

        {#each searchData?.shelves || [] as shelf, i (`ss:${shelf.title}:${i}`)}
          {@render renderShelf(shelf, searchFilter === "all")}
        {/each}
      </div>
    {/if}
  {:else}
    <!-- Authentic 2-tab YTM Navigation: Для вас | Навигатор -->
    <div class={styles.navBar}>
      <div class={styles.modeTabs} role="tablist" aria-label="Разделы YouTube Music">
        {#each MAIN_TABS as tab}
          <button
            type="button"
            class={[styles.modeTab, { [styles.modeTabActive]: mainTab === tab.id }]}
            role="tab"
            aria-selected={mainTab === tab.id}
            onclick={() => switchMainTab(tab.id)}
          >
            {tab.label}
          </button>
        {/each}
      </div>
      <div class={styles.navActions}>
        <button type="button" class={styles.waveLaunch} disabled={busy} onclick={() => startWave("")}>
          {@html icon("play")}
          <span>Волна</span>
        </button>
        <button
          type="button"
          class={styles.refreshBtn}
          title="Обновить"
          aria-label="Обновить"
          onclick={() => (mainTab === "home" ? loadHome(true) : loadExplore(true))}
        >
          {@html icon("refresh")}
        </button>
      </div>
    </div>

    {#if mainTab === "home"}
      {#if homeError && !homeShelves.length}
        <p class={styles.errState}>{homeError}</p>
      {:else if homeLoading && !homeShelves.length}
        <div class={styles.skeletonGrid}>
          {#each Array(9) as _, i (i)}<div class={styles.skeletonRow}></div>{/each}
        </div>
      {:else}
        <div class={[styles.sections, { [styles.dimmed]: homeLoading }]}>
          {#if currentTrack && currentSimilar.length}
            {@render renderShelf({ title: `Похоже на «${currentTrack.Title}»`, kind: "tracks", items: currentSimilar.slice(0, 9) })}
          {/if}
          {#each homeShelves as shelf, i (`hs:${shelf.title}:${i}`)}
            {@render renderShelf(shelf)}
          {/each}
          {#if homeCont}
            <div class={styles.loadMoreRow} bind:this={sentinelEl}>
              <button type="button" class={styles.actionBtn} disabled={homeMoreLoading} onclick={loadMoreHome}>
                {@html icon("plus")}
                <span>{homeMoreLoading ? "Загружаю полки…" : "Показать ещё"}</span>
              </button>
            </div>
          {/if}
        </div>
      {/if}
    {:else}
      {#if exploreError && !exploreShelves.length}
        <p class={styles.errState}>{exploreError}</p>
      {:else if exploreLoading && !exploreShelves.length}
        <div class={styles.skeletonGrid}>
          {#each Array(9) as _, i (i)}<div class={styles.skeletonRow}></div>{/each}
        </div>
      {:else}
        <div class={[styles.sections, { [styles.dimmed]: exploreLoading }]}>
          {#each exploreShelves.filter((s) => s.kind !== "categories") as shelf, i (`es:${shelf.title}:${i}`)}
            {@render renderShelf(shelf)}
          {/each}
          {#each categoryGroups as group, i (`cg:${group.title}:${i}`)}
            {@render renderShelf(group)}
          {/each}
        </div>
      {/if}
    {/if}
  {/if}
</section>
