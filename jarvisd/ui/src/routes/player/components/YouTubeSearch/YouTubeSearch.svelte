<script>
  import { onMount } from "svelte";
  import { icon, toast } from "#helpers/core.js";
  import { speaker } from "#state/panelState.js";
  import {
    playMusicAction,
    playOptimisticTrack,
    readCachedCatalog,
    setYoutubeLike,
    subscribeLikes,
    youtubeCatalog,
    youtubePlaylistItems,
    youtubeRelated,
    youtubeSearch,
    youtubeSuggest,
  } from "#state/player.js";
  import styles from "./YouTubeSearch.module.css";

  const RECENT_KEY = "yt_recent_searches_v1";

  const DISCOVERY_MODES = [
    { id: "overview", label: "Обзор" },
    { id: "moods", label: "Настроения" },
    { id: "genres", label: "Жанры" },
  ];

  const MOODS = [
    { id: "wave", label: "Моя волна", iconName: "radio" },
    { id: "energy", label: "Энергия", iconName: "bolt" },
    { id: "focus", label: "Концентрация", iconName: "sparkles" },
    { id: "chill", label: "Отдых", iconName: "waves" },
    { id: "drive", label: "В дороге", iconName: "music" },
    { id: "party", label: "Вечеринка", iconName: "play" },
    { id: "workout", label: "Тренировка", iconName: "activity" },
    { id: "romance", label: "Романтика", iconName: "heart" },
    { id: "sad", label: "Грустная", iconName: "droplets" },
    { id: "gaming", label: "Гейминг", iconName: "headset" },
    { id: "sleep", label: "Сон", iconName: "moon" },
  ];

  const GENRES = [
    { id: "charts", label: "Новинки и чарты", iconName: "activity" },
    { id: "rock", label: "Рок", iconName: "bolt" },
    { id: "electronic", label: "Электроника", iconName: "radio" },
    { id: "indie", label: "Инди", iconName: "sparkles" },
    { id: "hiphop", label: "Хип-хоп", iconName: "mic" },
    { id: "lofi", label: "Lo-Fi", iconName: "coffee" },
    { id: "jazz", label: "Джаз", iconName: "music" },
  ];

  const TABS = [
    { id: "all", label: "Всё" },
    { id: "songs", label: "Треки" },
    { id: "albums", label: "Альбомы" },
    { id: "playlists", label: "Плейлисты" },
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
    const next = [clean, ...recent.filter((x) => x.toLowerCase() !== clean.toLowerCase())].slice(0, 8);
    persistRecent(next);
  }

  function removeRecent(item, event) {
    event?.stopPropagation();
    persistRecent(recent.filter((x) => x !== item));
  }

  function clearRecent(event) {
    event?.stopPropagation();
    persistRecent([]);
  }

  let query = $state("");
  let lastQuery = $state("");
  let kind = $state("all");
  let mode = $state("overview");
  let mood = $state("wave");
  let genre = $state("charts");
  let showAllPicks = $state(false);
  let recent = $state.raw(readRecent());

  // Autocomplete popover state
  let inputEl = $state(null);
  let searchWrapEl = $state(null);
  let popoverOpen = $state(false);
  let suggestions = $state.raw([]);
  let suggestLoading = $state(false);
  let activeSuggestIdx = $state(-1);

  // Catalog state
  let catalog = $state.raw(readCachedCatalog("wave"));
  let catalogLoading = $state(false);
  let catalogError = $state("");

  // Current playing track related ("Похоже на ...")
  let currentSimilar = $state.raw([]);
  let currentSimilarLoading = $state(false);
  let currentSimilarSeedId = $state("");

  // Search results state
  let items = $state.raw([]);
  let loading = $state(false);
  let error = $state("");

  // Collection drill-down
  let selectedCol = $state.raw(null);
  let colTracks = $state.raw([]);
  let colLoading = $state(false);
  let colError = $state("");

  // Similar tracks drill-down
  let similarSeed = $state.raw(null);
  let similarTracks = $state.raw([]);
  let similarLoading = $state(false);
  let similarError = $state("");

  let busy = $state(false);
  let likedSet = $state.raw(new Set());
  let searchSeq = 0;
  let catalogSeq = 0;
  let colSeq = 0;
  let similarSeq = 0;
  let currentSimilarSeq = 0;
  let suggestSeq = 0;
  let searchCtrl = null;
  let suggestCtrl = null;
  let debounceTimer = null;
  let suggestTimer = null;
  let prewarmTimers = [];

  let pluginReady = $derived(Boolean($speaker?.youtube?.plugin));
  let youtubeSigned = $derived(
    Boolean($speaker?.youtube?.plugin && ($speaker?.youtube?.account?.signed_in || $speaker?.youtube?.set)),
  );
  let currentTrack = $derived($speaker?.music?.track?.ID ? $speaker.music.track : null);
  let playingId = $derived($speaker?.music?.track?.ID || "");

  let activeCatalogSlug = $derived(
    mode === "genres" ? genre : mode === "moods" ? mood : "wave",
  );
  let qActive = $derived(Boolean(lastQuery.trim()));
  let quickPicks = $derived(Array.isArray(catalog?.quick_picks) ? catalog.quick_picks : []);
  let collections = $derived(Array.isArray(catalog?.collections) ? catalog.collections : []);
  let visibleQuickPicks = $derived(showAllPicks ? quickPicks : quickPicks.slice(0, 6));

  let safeItems = $derived(Array.isArray(items) ? items : []);
  let resultTracks = $derived(safeItems.filter((it) => it && it.Kind !== "album" && it.Kind !== "playlist"));
  let resultCollections = $derived(safeItems.filter((it) => it && (it.Kind === "album" || it.Kind === "playlist")));
  let topResult = $derived(kind === "all" && safeItems.length ? safeItems[0] : null);
  let secondaryTracks = $derived(
    topResult && topResult.Kind !== "album" && topResult.Kind !== "playlist"
      ? resultTracks.slice(1)
      : resultTracks,
  );
  let secondaryCollections = $derived(
    topResult && (topResult.Kind === "album" || topResult.Kind === "playlist")
      ? resultCollections.slice(1)
      : resultCollections,
  );

  let dropdownItems = $derived(query.trim().length >= 2 ? suggestions : recent);
  let showPopover = $derived(
    popoverOpen && pluginReady && (dropdownItems.length > 0 || (query.trim().length >= 2 && suggestLoading)),
  );

  $effect(() => {
    const id = currentTrack?.ID || "";
    if (!pluginReady || !id) {
      currentSimilarSeedId = "";
      currentSimilar = [];
      return;
    }
    if (id !== currentSimilarSeedId) {
      void loadCurrentSimilar(id, false);
    }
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
      void loadCatalog("wave", false).then(() => {
        ["energy", "focus", "chill"].forEach((m, idx) => {
          const t = setTimeout(() => {
            if (!readCachedCatalog(m)) {
              void youtubeCatalog(m, false).catch(() => {});
            }
          }, 1200 + idx * 900);
          prewarmTimers.push(t);
        });
      });
    }

    return () => {
      document.removeEventListener("pointerdown", onDocClick);
      searchCtrl?.abort();
      suggestCtrl?.abort();
      clearTimeout(debounceTimer);
      clearTimeout(suggestTimer);
      prewarmTimers.forEach(clearTimeout);
      unsubLikes();
    };
  });

  async function loadCurrentSimilar(id, refresh = false) {
    if (!pluginReady || !id) return;
    currentSimilarSeedId = id;
    const seq = ++currentSimilarSeq;
    currentSimilarLoading = true;
    try {
      const data = await youtubeRelated(id, { refresh });
      if (seq !== currentSimilarSeq) return;
      currentSimilar = Array.isArray(data?.tracks) ? data.tracks : [];
    } catch {
      if (seq !== currentSimilarSeq) return;
      currentSimilar = [];
    } finally {
      if (seq === currentSimilarSeq) currentSimilarLoading = false;
    }
  }

  async function loadCatalog(targetSlug, refresh = false) {
    if (!pluginReady) return;
    showAllPicks = false;
    const cached = readCachedCatalog(targetSlug);
    if (cached && !refresh) {
      catalog = cached;
      catalogLoading = false;
      catalogError = "";
      const seq = ++catalogSeq;
      youtubeCatalog(targetSlug, false)
        .then((data) => {
          if (seq === catalogSeq && data) catalog = data;
        })
        .catch(() => {});
      return;
    }
    const seq = ++catalogSeq;
    catalogLoading = true;
    catalogError = "";
    try {
      const data = await youtubeCatalog(targetSlug, refresh);
      if (seq !== catalogSeq) return;
      catalog = data;
    } catch (failure) {
      if (seq !== catalogSeq) return;
      if (!catalog) {
        catalogError = failure?.message || "Не удалось загрузить каталог YouTube Music";
      }
    } finally {
      if (seq === catalogSeq) catalogLoading = false;
    }
  }

  async function fetchSuggestions(raw) {
    const q = String(raw || "").trim();
    if (!pluginReady || q.length < 2) {
      suggestions = [];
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
      suggestions = Array.isArray(data?.items) ? data.items : [];
      activeSuggestIdx = -1;
    } catch {
      if (ctrl.signal.aborted || seq !== suggestSeq) return;
      suggestions = [];
    } finally {
      if (seq === suggestSeq) suggestLoading = false;
    }
  }

  async function runSearch(raw = query) {
    const q = String(raw || "").trim();
    if (!q || !pluginReady) return;
    clearTimeout(debounceTimer);
    clearTimeout(suggestTimer);
    popoverOpen = false;
    activeSuggestIdx = -1;
    selectedCol = null;
    similarSeed = null;
    lastQuery = q;
    searchCtrl?.abort();
    const ctrl = new AbortController();
    searchCtrl = ctrl;
    const seq = ++searchSeq;
    loading = true;
    error = "";
    try {
      const data = await youtubeSearch({ q, type: kind }, { signal: ctrl.signal });
      if (seq !== searchSeq) return;
      items = Array.isArray(data?.items) ? data.items : [];
      saveRecent(q);
    } catch (failure) {
      if (ctrl.signal.aborted || seq !== searchSeq) return;
      error = failure?.message || "Не удалось выполнить поиск";
    } finally {
      if (seq === searchSeq) loading = false;
    }
  }

  function onQueryInput() {
    clearTimeout(debounceTimer);
    clearTimeout(suggestTimer);
    popoverOpen = true;
    activeSuggestIdx = -1;
    const q = query.trim();
    if (!q) {
      suggestions = [];
      clearSearch(true);
      return;
    }
    if (q.length < 2) {
      suggestions = [];
      return;
    }
    suggestTimer = setTimeout(() => {
      void fetchSuggestions(q);
    }, 160);
    debounceTimer = setTimeout(() => {
      void runSearch(q);
    }, 400);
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
    if (!showPopover || !dropdownItems.length) return;
    if (event.key === "ArrowDown") {
      event.preventDefault();
      activeSuggestIdx = (activeSuggestIdx + 1) % dropdownItems.length;
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      activeSuggestIdx = activeSuggestIdx <= 0 ? dropdownItems.length - 1 : activeSuggestIdx - 1;
    } else if (event.key === "Enter" && activeSuggestIdx >= 0) {
      event.preventDefault();
      const picked = dropdownItems[activeSuggestIdx];
      query = picked;
      void runSearch(picked);
    }
  }

  function submit(event) {
    event.preventDefault();
    void runSearch(query);
  }

  function pickSuggestion(text) {
    query = text;
    void runSearch(text);
  }

  function setTab(nextKind) {
    kind = nextKind;
    selectedCol = null;
    similarSeed = null;
    if (query.trim() || lastQuery) {
      void runSearch(query.trim() || lastQuery);
    }
  }

  function clearSearch(keepFocus = false) {
    clearTimeout(debounceTimer);
    clearTimeout(suggestTimer);
    searchCtrl?.abort();
    suggestCtrl?.abort();
    query = "";
    lastQuery = "";
    items = [];
    suggestions = [];
    error = "";
    loading = false;
    selectedCol = null;
    similarSeed = null;
    activeSuggestIdx = -1;
    if (!keepFocus) {
      popoverOpen = false;
    }
  }

  function switchMode(nextMode) {
    mode = nextMode;
    selectedCol = null;
    similarSeed = null;
    const slug = nextMode === "genres" ? genre : nextMode === "moods" ? mood : "wave";
    void loadCatalog(slug, false);
  }

  function selectMood(nextMood) {
    mood = nextMood;
    selectedCol = null;
    similarSeed = null;
    void loadCatalog(nextMood, false);
  }

  function selectGenre(nextGenre) {
    genre = nextGenre;
    selectedCol = null;
    similarSeed = null;
    void loadCatalog(nextGenre, false);
  }

  async function startMoodWave() {
    if (!pluginReady || busy) return;
    busy = true;
    const target = mode === "genres" ? genre : mode === "moods" ? mood : "wave";
    try {
      await playMusicAction({ action: "wave", mood: target === "wave" ? "" : target });
    } finally {
      busy = false;
    }
  }

  async function openCollection(col, event) {
    event?.stopPropagation();
    if (!col?.ID) return;
    similarSeed = null;
    selectedCol = col;
    colTracks = [];
    colError = "";
    colLoading = true;
    const seq = ++colSeq;
    try {
      const data = await youtubePlaylistItems(col.ID, false);
      if (seq !== colSeq) return;
      colTracks = Array.isArray(data?.tracks) ? data.tracks : [];
    } catch (failure) {
      if (seq !== colSeq) return;
      colError = failure?.message || "Не удалось загрузить треклист";
    } finally {
      if (seq === colSeq) colLoading = false;
    }
  }

  function closeCollection() {
    colSeq++;
    selectedCol = null;
    colTracks = [];
    colError = "";
    colLoading = false;
  }

  async function openSimilar(seed, event) {
    event?.stopPropagation();
    if (!seed?.ID) return;
    selectedCol = null;
    similarSeed = seed;
    similarTracks = [];
    similarError = "";
    similarLoading = true;
    const seq = ++similarSeq;
    try {
      const data = await youtubeRelated(seed.ID, { refresh: false });
      if (seq !== similarSeq) return;
      similarTracks = Array.isArray(data?.tracks) ? data.tracks : [];
    } catch (failure) {
      if (seq !== similarSeq) return;
      similarError = failure?.message || "Не удалось найти похожие треки";
    } finally {
      if (seq === similarSeq) similarLoading = false;
    }
  }

  function closeSimilar() {
    similarSeq++;
    similarSeed = null;
    similarTracks = [];
    similarError = "";
    similarLoading = false;
  }

  async function playCollection(col = selectedCol, shuffle = false, event = null) {
    event?.stopPropagation();
    if (!col?.ID || busy) return;
    busy = true;
    try {
      await playMusicAction({
        action: "playlist",
        id: col.ID,
        shuffle,
      });
    } finally {
      busy = false;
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
    const nextLiked = !likedSet.has(item.ID);
    await setYoutubeLike(item.ID, nextLiked, item);
  }

  function trackThumb(item) {
    return item?.Thumb || (item?.ID ? `https://i.ytimg.com/vi/${item.ID}/mqdefault.jpg` : "");
  }

  function colKindLabel(col) {
    return col?.Kind === "album" ? "Альбом" : "Плейлист";
  }

  function colSub(col) {
    if (col?.Count) return col.Count;
    if (col?.Author && col.Author !== col.Title) return col.Author;
    return colKindLabel(col);
  }

  function isCol(item) {
    return item?.Kind === "album" || item?.Kind === "playlist";
  }

  function activeSectionLabel() {
    if (mode === "genres") {
      return GENRES.find((g) => g.id === genre)?.label || "Жанр";
    }
    return MOODS.find((m) => m.id === mood)?.label || "Настроение";
  }
</script>

{#snippet trackRow(track, idx, prefix)}
  {@const isPlaying = playingId === track.ID}
  <div
    class={[styles.trackRow, { [styles.playing]: isPlaying }]}
    role="button"
    tabindex="0"
    onclick={() => playTrack(track)}
    onkeydown={(e) => {
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        void playTrack(track);
      }
    }}
  >
    <div class={styles.thumbWrap}>
      <img class={styles.thumbImg} src={trackThumb(track)} alt="" loading="lazy" />
      <span class={styles.thumbOverlay} aria-hidden="true">
        {#if isPlaying}
          <span class={styles.eqBars}><i></i><i></i><i></i></span>
        {:else}
          {@html icon("play")}
        {/if}
      </span>
    </div>
    <div class={styles.trackInfo}>
      <span class={styles.trackTitle}>{track.Title}</span>
      <span class={styles.trackAuthor}>{track.Author || "YouTube Music"}</span>
    </div>
    {#if track.Duration}
      <span class={styles.durText}>{track.Duration}</span>
    {/if}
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
  </div>
{/snippet}

{#snippet collectionGrid(list)}
  <div class={styles.cardGrid}>
    {#each list as col, i (`${col?.ID || "col"}:${i}`)}
      <div
        class={styles.coverCard}
        role="button"
        tabindex="0"
        onclick={() => openCollection(col)}
        onkeydown={(e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            void openCollection(col);
          }
        }}
      >
        <div class={styles.tileCover}>
          {#if col.Thumb}
            <img class={styles.tileImg} src={col.Thumb} alt="" loading="lazy" />
          {:else}
            <span class={styles.coverFallback}>{@html icon("music")}</span>
          {/if}
          <button
            type="button"
            class={styles.coverPlayBtn}
            title={`Слушать ${col.Title}`}
            aria-label={`Слушать ${col.Title}`}
            onclick={(e) => playCollection(col, false, e)}
          >
            {@html icon("play")}
          </button>
        </div>
        <span class={styles.tileTitle}>{col.Title}</span>
        <span class={styles.tileSub}>{colSub(col)}</span>
      </div>
    {/each}
  </div>
{/snippet}

<section class={styles.showcase}>
  <!-- Unified Search Shell + Autocomplete Popover -->
  <div class={styles.topBar}>
    <div class={styles.searchWrap} bind:this={searchWrapEl}>
      <form class={styles.searchForm} onsubmit={submit}>
        <label class={styles.searchShell}>
          <span class={styles.searchIcon}>{@html icon("search")}</span>
          <input
            bind:this={inputEl}
            type="text"
            bind:value={query}
            oninput={onQueryInput}
            onfocus={() => { popoverOpen = true; }}
            onkeydown={onQueryKeydown}
            placeholder="Трек, исполнитель, текст или настроение..."
            aria-label="Поиск в каталоге YouTube Music"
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
          <div class={styles.popoverHead}>
            <span>{query.trim().length >= 2 ? "Подсказки" : "Недавние запросы"}</span>
            {#if query.trim().length < 2 && recent.length}
              <button type="button" class={styles.popoverClear} onclick={clearRecent}>
                Очистить
              </button>
            {/if}
          </div>
          {#if query.trim().length >= 2 && suggestLoading && !suggestions.length}
            <div class={styles.popoverEmpty}>Ищу подсказки…</div>
          {:else}
            {#each dropdownItems as text, idx (`${text}:${idx}`)}
              <div
                class={[styles.popoverItem, { [styles.popoverActive]: idx === activeSuggestIdx }]}
                role="option"
                aria-selected={idx === activeSuggestIdx}
                tabindex="-1"
                onpointerdown={(e) => {
                  e.preventDefault();
                  pickSuggestion(text);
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
          {/if}
        </div>
      {/if}
    </div>
  </div>

  {#if !pluginReady}
    <p class={styles.emptyState}>Плагин YouTube Music не активен на колонке.</p>
  {:else if similarSeed}
    <!-- Similar Tracks Drill-down -->
    <div class={styles.drilldown}>
      <button type="button" class={styles.backBtn} onclick={closeSimilar}>
        {@html icon("left")}
        <span>Назад</span>
      </button>

      <div class={styles.colHeader}>
        <div class={styles.colCoverWrap}>
          <img class={styles.colCoverImg} src={trackThumb(similarSeed)} alt={similarSeed.Title} />
        </div>
        <div class={styles.colMeta}>
          <span class={styles.kindBadge}>Похожие треки</span>
          <h3 class={styles.colTitle}>{similarSeed.Title}</h3>
          <p class={styles.colSub}>
            {similarSeed.Author || "YouTube Music"}{similarTracks.length ? ` · ${similarTracks.length} треков` : ""}
          </p>
          <div class={styles.colActions}>
            <button
              type="button"
              class={[styles.actionBtn, styles.actionPrimary]}
              disabled={busy}
              onclick={() => playTrack(similarSeed)}
            >
              {@html icon("play")}
              <span>Слушать оригинал</span>
            </button>
            <button
              type="button"
              class={styles.actionBtn}
              disabled={similarLoading}
              onclick={() => openSimilar(similarSeed)}
            >
              {@html icon("refresh")}
              <span>Обновить</span>
            </button>
          </div>
        </div>
      </div>

      {#if similarLoading}
        <div class={styles.skeletonGrid}>
          {#each Array(6) as _, i (i)}
            <div class={styles.skeletonRow}></div>
          {/each}
        </div>
      {:else if similarError}
        <p class={styles.errState}>{similarError}</p>
      {:else if !similarTracks.length}
        <p class={styles.emptyState}>Не удалось подобрать похожие треки.</p>
      {:else}
        <div class={styles.trackGrid}>
          {#each similarTracks as track, i (`sim:${track?.ID || "t"}:${i}`)}
            {@render trackRow(track, i, "sim")}
          {/each}
        </div>
      {/if}
    </div>
  {:else if selectedCol}
    <!-- Album / Playlist Drill-down -->
    <div class={styles.drilldown}>
      <button type="button" class={styles.backBtn} onclick={closeCollection}>
        {@html icon("left")}
        <span>Назад к каталогу</span>
      </button>

      <div class={styles.colHeader}>
        <div class={styles.colCoverWrap}>
          {#if selectedCol.Thumb}
            <img class={styles.colCoverImg} src={selectedCol.Thumb} alt={selectedCol.Title} />
          {:else}
            <span class={styles.coverFallback}>{@html icon("music")}</span>
          {/if}
        </div>
        <div class={styles.colMeta}>
          <span class={styles.kindBadge}>{colKindLabel(selectedCol)}</span>
          <h3 class={styles.colTitle}>{selectedCol.Title}</h3>
          <p class={styles.colSub}>
            {colSub(selectedCol)}{colTracks.length ? ` · ${colTracks.length} треков` : ""}
          </p>
          <div class={styles.colActions}>
            <button
              type="button"
              class={[styles.actionBtn, styles.actionPrimary]}
              disabled={busy || colLoading || !colTracks.length}
              onclick={() => playCollection(selectedCol, false)}
            >
              {@html icon("play")}
              <span>Слушать всё</span>
            </button>
            <button
              type="button"
              class={styles.actionBtn}
              disabled={busy || colLoading || !colTracks.length}
              onclick={() => playCollection(selectedCol, true)}
            >
              {@html icon("shuffle")}
              <span>Вперемешку</span>
            </button>
          </div>
        </div>
      </div>

      {#if colLoading}
        <div class={styles.skeletonGrid}>
          {#each Array(6) as _, i (i)}
            <div class={styles.skeletonRow}></div>
          {/each}
        </div>
      {:else if colError}
        <p class={styles.errState}>{colError}</p>
      {:else if !colTracks.length}
        <p class={styles.emptyState}>В этой подборке пока нет доступных треков.</p>
      {:else}
        <div class={styles.trackGrid}>
          {#each colTracks as track, i (`col:${track?.ID || "t"}:${i}`)}
            {@render trackRow(track, i, "col")}
          {/each}
        </div>
      {/if}
    </div>
  {:else if qActive}
    <!-- Active Search Results -->
    <div class={styles.navBar}>
      <div class={styles.modeTabs} role="tablist" aria-label="Тип поиска">
        {#each TABS as tab}
          <button
            type="button"
            class={[styles.modeTab, { [styles.modeTabActive]: kind === tab.id }]}
            role="tab"
            aria-selected={kind === tab.id}
            onclick={() => setTab(tab.id)}
          >
            {tab.label}
          </button>
        {/each}
      </div>
      <span class={styles.blockCount}>
        {loading ? "Поиск…" : `${safeItems.length} шт.`}
      </span>
    </div>

    {#if error}
      <p class={styles.errState}>{error}</p>
    {:else if !loading && !safeItems.length}
      <p class={styles.emptyState}>По запросу «{lastQuery}» ничего не найдено.</p>
    {:else}
      <div class={[styles.sections, { [styles.dimmed]: loading }]}>
        {#if topResult}
          <div class={styles.topSplit}>
            <div class={styles.block}>
              <div class={styles.blockHead}>
                <h3 class={styles.blockTitle}>Лучший результат</h3>
              </div>
              <div
                class={styles.spotlight}
                role="button"
                tabindex="0"
                onclick={() => (isCol(topResult) ? openCollection(topResult) : playTrack(topResult))}
                onkeydown={(e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    void (isCol(topResult) ? openCollection(topResult) : playTrack(topResult));
                  }
                }}
              >
                <div class={styles.spotlightCover}>
                  <img class={styles.tileImg} src={trackThumb(topResult)} alt="" />
                </div>
                <div class={styles.spotlightBody}>
                  <span class={styles.kindBadge}>
                    {isCol(topResult) ? colKindLabel(topResult) : "Трек"}
                  </span>
                  <h4 class={styles.spotlightTitle}>{topResult.Title}</h4>
                  <p class={styles.spotlightSub}>
                    {isCol(topResult) ? colSub(topResult) : (topResult.Author || "YouTube Music")}
                  </p>
                  <div class={styles.spotlightActions}>
                    <button
                      type="button"
                      class={[styles.actionBtn, styles.actionPrimary]}
                      onclick={(e) => {
                        e.stopPropagation();
                        void (isCol(topResult) ? playCollection(topResult, false) : playTrack(topResult));
                      }}
                    >
                      {@html icon("play")}
                      <span>Слушать</span>
                    </button>
                    {#if !isCol(topResult)}
                      <button
                        type="button"
                        class={styles.actionBtn}
                        onclick={(e) => openSimilar(topResult, e)}
                      >
                        {@html icon("sparkles")}
                        <span>Похожие</span>
                      </button>
                      <button
                        type="button"
                        class={styles.iconBtn}
                        title="В очередь"
                        aria-label="В очередь"
                        onclick={(e) => queueTrack(topResult, e)}
                      >
                        {@html icon("plus")}
                      </button>
                    {/if}
                  </div>
                </div>
              </div>
            </div>

            {#if secondaryTracks.length}
              <div class={styles.block}>
                <div class={styles.blockHead}>
                  <h3 class={styles.blockTitle}>Треки</h3>
                  <span class={styles.blockCount}>{secondaryTracks.length}</span>
                </div>
                <div class={styles.trackList}>
                  {#each secondaryTracks.slice(0, 4) as track, i (`top:${track?.ID || "r"}:${i}`)}
                    {@render trackRow(track, i, "top")}
                  {/each}
                </div>
              </div>
            {/if}
          </div>

          {#if secondaryTracks.length > 4}
            <div class={[styles.block, styles.blockDivider]}>
              <div class={styles.blockHead}>
                <h3 class={styles.blockTitle}>Ещё треки</h3>
                <span class={styles.blockCount}>{secondaryTracks.length - 4}</span>
              </div>
              <div class={styles.trackGrid}>
                {#each secondaryTracks.slice(4) as track, i (`more:${track?.ID || "r"}:${i}`)}
                  {@render trackRow(track, i, "more")}
                {/each}
              </div>
            </div>
          {/if}
        {:else if resultTracks.length}
          <div class={styles.block}>
            <div class={styles.blockHead}>
              <h3 class={styles.blockTitle}>Найденные треки</h3>
              <span class={styles.blockCount}>{resultTracks.length}</span>
            </div>
            <div class={styles.trackGrid}>
              {#each resultTracks as track, i (`res:${track?.ID || "r"}:${i}`)}
                {@render trackRow(track, i, "res")}
              {/each}
            </div>
          </div>
        {:else if loading}
          <div class={styles.skeletonGrid}>
            {#each Array(6) as _, i (i)}
              <div class={styles.skeletonRow}></div>
            {/each}
          </div>
        {/if}

        {#if secondaryCollections.length}
          <div class={[styles.block, resultTracks.length ? styles.blockDivider : ""]}>
            <div class={styles.blockHead}>
              <h3 class={styles.blockTitle}>Альбомы и плейлисты</h3>
              <span class={styles.blockCount}>{secondaryCollections.length}</span>
            </div>
            {@render collectionGrid(secondaryCollections)}
          </div>
        {/if}
      </div>
    {/if}
  {:else}
    <!-- Idle Discovery Showcase -->
    <div class={styles.navBar}>
      <div class={styles.modeTabs} role="tablist" aria-label="Режим обзора">
        {#each DISCOVERY_MODES as dm}
          <button
            type="button"
            class={[styles.modeTab, { [styles.modeTabActive]: mode === dm.id }]}
            role="tab"
            aria-selected={mode === dm.id}
            onclick={() => switchMode(dm.id)}
          >
            {dm.label}
          </button>
        {/each}
      </div>
      <div class={styles.navActions}>
        <button
          type="button"
          class={styles.waveLaunch}
          disabled={busy}
          title="Запустить бесконечную волну"
          onclick={startMoodWave}
        >
          {@html icon("play")}
          <span>Волна</span>
        </button>
        <button
          type="button"
          class={styles.refreshBtn}
          title="Обновить каталог"
          aria-label="Обновить каталог"
          onclick={() => loadCatalog(activeCatalogSlug, true)}
        >
          {@html icon("refresh")}
        </button>
      </div>
    </div>

    {#if mode === "moods"}
      <div class={styles.chipStrip}>
        {#each MOODS as m}
          <button
            type="button"
            class={[styles.chip, { [styles.chipActive]: mood === m.id }]}
            onclick={() => selectMood(m.id)}
          >
            {@html icon(m.iconName)}
            <span>{m.label}</span>
          </button>
        {/each}
      </div>
    {:else if mode === "genres"}
      <div class={styles.chipStrip}>
        {#each GENRES as g}
          <button
            type="button"
            class={[styles.chip, { [styles.chipActive]: genre === g.id }]}
            onclick={() => selectGenre(g.id)}
          >
            {@html icon(g.iconName)}
            <span>{g.label}</span>
          </button>
        {/each}
      </div>
    {/if}

    {#if catalogError && !catalog}
      <p class={styles.errState}>{catalogError}</p>
    {:else}
      <div class={[styles.sections, { [styles.dimmed]: catalogLoading && Boolean(catalog) }]}>
        <!-- Current Track Similar Section (Overview only) -->
        {#if mode === "overview" && currentTrack && (currentSimilarLoading || currentSimilar.length)}
          <div class={styles.block}>
            <div class={styles.blockHead}>
              <h3 class={styles.blockTitle}>Похоже на «{currentTrack.Title}»</h3>
              <div class={styles.headRight}>
                <button
                  type="button"
                  class={styles.moreBtn}
                  onclick={() => openSimilar(currentTrack)}
                >
                  Все
                </button>
                <button
                  type="button"
                  class={styles.miniRefresh}
                  title="Обновить похожие"
                  aria-label="Обновить похожие"
                  onclick={() => loadCurrentSimilar(currentTrack.ID, true)}
                >
                  {@html icon("refresh")}
                </button>
              </div>
            </div>
            {#if currentSimilarLoading && !currentSimilar.length}
              <div class={styles.skeletonGrid}>
                {#each Array(6) as _, i (i)}
                  <div class={styles.skeletonRow}></div>
                {/each}
              </div>
            {:else}
              <div class={styles.trackGrid}>
                {#each currentSimilar.slice(0, 6) as track, i (`cs:${track?.ID || "t"}:${i}`)}
                  {@render trackRow(track, i, "cs")}
                {/each}
              </div>
            {/if}
          </div>
        {/if}

        <!-- Quick Picks / Tracks for Mood or Genre -->
        {#if catalogLoading && !catalog}
          <div class={styles.skeletonGrid}>
            {#each Array(6) as _, i (i)}
              <div class={styles.skeletonRow}></div>
            {/each}
          </div>
        {:else if visibleQuickPicks.length}
          <div class={[styles.block, mode === "overview" && currentTrack && currentSimilar.length ? styles.blockDivider : ""]}>
            <div class={styles.blockHead}>
              <h3 class={styles.blockTitle}>
                {mode === "overview" ? "Быстрый выбор" : `Треки: ${activeSectionLabel()}`}
              </h3>
              {#if quickPicks.length > 6}
                <button
                  type="button"
                  class={styles.moreBtn}
                  onclick={() => { showAllPicks = !showAllPicks; }}
                >
                  {showAllPicks ? "Свернуть" : `Все (${quickPicks.length})`}
                </button>
              {:else}
                <span class={styles.blockCount}>{visibleQuickPicks.length}</span>
              {/if}
            </div>
            <div class={styles.trackGrid}>
              {#each visibleQuickPicks as track, i (`qp:${track?.ID || "t"}:${i}`)}
                {@render trackRow(track, i, "qp")}
              {/each}
            </div>
          </div>
        {/if}

        <!-- Collections Multi-Column Grid -->
        {#if collections.length}
          <div class={[styles.block, visibleQuickPicks.length ? styles.blockDivider : ""]}>
            <div class={styles.blockHead}>
              <h3 class={styles.blockTitle}>
                {mode === "overview" ? "Подборки и альбомы" : `Плейлисты: ${activeSectionLabel()}`}
              </h3>
              <span class={styles.blockCount}>{collections.length}</span>
            </div>
            {@render collectionGrid(collections)}
          </div>
        {/if}

        {#if !catalogLoading && !visibleQuickPicks.length && !collections.length}
          <p class={styles.emptyState}>
            В этом разделе пока пусто. Попробуйте другое настроение или поиск.
          </p>
        {/if}
      </div>
    {/if}
  {/if}
</section>
