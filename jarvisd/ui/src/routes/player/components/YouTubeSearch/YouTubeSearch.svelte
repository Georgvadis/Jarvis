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
    youtubeSearch,
  } from "#state/player.js";
  import styles from "./YouTubeSearch.module.css";

  const RECENT_KEY = "yt_recent_searches_v1";

  const MOODS = [
    { id: "wave", label: "Моя волна", iconName: "radio" },
    { id: "energy", label: "Энергия", iconName: "bolt" },
    { id: "focus", label: "Концентрация", iconName: "sparkles" },
    { id: "chill", label: "Отдых", iconName: "waves" },
    { id: "drive", label: "В дороге", iconName: "music" },
    { id: "party", label: "Вечеринка", iconName: "play" },
    { id: "sleep", label: "Сон", iconName: "moon" },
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
      return Array.isArray(arr) ? arr.filter((s) => typeof s === "string" && s.trim()).slice(0, 5) : [];
    } catch {
      return [];
    }
  }

  function saveRecent(q) {
    if (typeof localStorage === "undefined") return;
    const clean = String(q || "").trim();
    if (!clean) return;
    const next = [clean, ...recent.filter((x) => x.toLowerCase() !== clean.toLowerCase())].slice(0, 5);
    recent = next;
    try {
      localStorage.setItem(RECENT_KEY, JSON.stringify(next));
    } catch {}
  }

  let query = $state("");
  let lastQuery = $state("");
  let kind = $state("all");
  let mood = $state("wave");
  let showAllPicks = $state(false);
  let recent = $state.raw(readRecent());

  let catalog = $state.raw(readCachedCatalog("wave"));
  let catalogLoading = $state(false);
  let catalogError = $state("");

  let items = $state.raw([]);
  let loading = $state(false);
  let error = $state("");

  let selectedCol = $state.raw(null);
  let colTracks = $state.raw([]);
  let colLoading = $state(false);
  let colError = $state("");

  let busy = $state(false);
  let likedSet = $state.raw(new Set());
  let searchSeq = 0;
  let catalogSeq = 0;
  let colSeq = 0;
  let searchCtrl = null;
  let debounceTimer = null;
  let prewarmTimers = [];

  let pluginReady = $derived(Boolean($speaker?.youtube?.plugin));
  let youtubeSigned = $derived(
    Boolean($speaker?.youtube?.plugin && ($speaker?.youtube?.account?.signed_in || $speaker?.youtube?.set)),
  );

  let qActive = $derived(Boolean(lastQuery.trim()));
  let quickPicks = $derived(Array.isArray(catalog?.quick_picks) ? catalog.quick_picks : []);
  let collections = $derived(Array.isArray(catalog?.collections) ? catalog.collections : []);

  let showIdlePicks = $derived(kind === "all" || kind === "songs");
  let showIdleCols = $derived(kind === "all" || kind === "albums" || kind === "playlists");
  let visibleQuickPicks = $derived(
    kind === "songs" || showAllPicks ? quickPicks : quickPicks.slice(0, 6),
  );
  let visibleCollections = $derived(
    collections.filter((col) => {
      if (!col) return false;
      if (kind === "albums") return col.Kind === "album";
      if (kind === "playlists") return col.Kind !== "album";
      return true;
    }),
  );

  let safeItems = $derived(Array.isArray(items) ? items : []);
  let resultTracks = $derived(safeItems.filter((it) => it && it.Kind !== "album" && it.Kind !== "playlist"));
  let resultCollections = $derived(safeItems.filter((it) => it && (it.Kind === "album" || it.Kind === "playlist")));

  onMount(() => {
    const unsubLikes = subscribeLikes((ids) => {
      likedSet = new Set(ids);
    });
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
      searchCtrl?.abort();
      clearTimeout(debounceTimer);
      prewarmTimers.forEach(clearTimeout);
      unsubLikes();
    };
  });

  async function loadCatalog(targetMood = mood, refresh = false) {
    if (!pluginReady) return;
    mood = targetMood;
    showAllPicks = false;
    const cached = readCachedCatalog(targetMood);
    if (cached && !refresh) {
      catalog = cached;
      catalogLoading = false;
      catalogError = "";
      // Background refresh silently without flicker
      const seq = ++catalogSeq;
      youtubeCatalog(targetMood, false)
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
      const data = await youtubeCatalog(targetMood, refresh);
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

  async function runSearch(raw = query) {
    const q = String(raw || "").trim();
    if (!q || !pluginReady) return;
    clearTimeout(debounceTimer);
    selectedCol = null;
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
    const q = query.trim();
    if (!q) {
      clearSearch();
      return;
    }
    if (q.length < 2) return;
    debounceTimer = setTimeout(() => {
      void runSearch(q);
    }, 350);
  }

  function submit(event) {
    event.preventDefault();
    void runSearch(query);
  }

  function useRecent(q) {
    query = q;
    void runSearch(q);
  }

  function setTab(nextKind) {
    kind = nextKind;
    selectedCol = null;
    if (query.trim() || lastQuery) {
      void runSearch(query.trim() || lastQuery);
    }
  }

  function clearSearch() {
    clearTimeout(debounceTimer);
    searchCtrl?.abort();
    query = "";
    lastQuery = "";
    items = [];
    error = "";
    loading = false;
    selectedCol = null;
  }

  function selectMood(nextMood) {
    selectedCol = null;
    void loadCatalog(nextMood, false);
  }

  async function startMoodWave() {
    if (!pluginReady || busy) return;
    busy = true;
    try {
      await playMusicAction({ action: "wave", mood: mood === "wave" ? "" : mood });
    } finally {
      busy = false;
    }
  }

  async function openCollection(col) {
    if (!col?.ID) return;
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

  async function playCollection(shuffle = false) {
    if (!selectedCol?.ID || busy) return;
    busy = true;
    try {
      await playMusicAction({
        action: "playlist",
        id: selectedCol.ID,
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
</script>

<section class={styles.showcase}>
  <!-- Top Search + Submit + Segmented Music Filter -->
  <div class={styles.topBar}>
    <form class={styles.searchForm} onsubmit={submit}>
      <label class={styles.searchShell}>
        <span class={styles.searchIcon}>{@html icon("search")}</span>
        <input
          type="text"
          bind:value={query}
          oninput={onQueryInput}
          placeholder="Трек, исполнитель, альбом или плейлист..."
          aria-label="Поиск в каталоге YouTube Music"
        />
        {#if query || lastQuery}
          <button
            type="button"
            class={styles.clearBtn}
            onclick={clearSearch}
            aria-label="Очистить поиск"
          >
            {@html icon("x")}
          </button>
        {/if}
      </label>
      <button type="submit" class={styles.searchSubmit} disabled={!query.trim()}>
        Найти
      </button>
    </form>

    <div class={styles.segTrack} role="tablist" aria-label="Тип поиска">
      {#each TABS as tab}
        <button
          type="button"
          class={[styles.segBtn, { [styles.active]: kind === tab.id }]}
          onclick={() => setTab(tab.id)}
        >
          {tab.label}
        </button>
      {/each}
    </div>
  </div>

  {#if !pluginReady}
    <p class={styles.emptyState}>Плагин YouTube Music не активен на колонке.</p>
  {:else if selectedCol}
    <!-- Album / Playlist Drill-down View -->
    <div class={styles.drilldown}>
      <button type="button" class={styles.backBtn} onclick={closeCollection}>
        {@html icon("chevronLeft")}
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
              onclick={() => playCollection(false)}
            >
              {@html icon("play")}
              <span>Слушать всё</span>
            </button>
            <button
              type="button"
              class={styles.actionBtn}
              disabled={busy || colLoading || !colTracks.length}
              onclick={() => playCollection(true)}
            >
              {@html icon("shuffle")}
              <span>Вперемешку</span>
            </button>
          </div>
        </div>
      </div>

      {#if colLoading}
        <p class={styles.emptyState}>Загружаю треклист…</p>
      {:else if colError}
        <p class={styles.errState}>{colError}</p>
      {:else if !colTracks.length}
        <p class={styles.emptyState}>В этой подборке пока нет доступных треков.</p>
      {:else}
        <div class={styles.trackList}>
          {#each colTracks as track, i (`${track?.ID || "t"}:${i}`)}
            <div
              class={[styles.trackRow, { [styles.playing]: $speaker?.music?.track?.ID === track.ID }]}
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
              </div>
              <div class={styles.trackInfo}>
                <span class={styles.trackTitle}>{track.Title}</span>
                <span class={styles.trackAuthor}>{track.Author || "YouTube Music"}</span>
              </div>
              <div class={styles.rowBtns}>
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
          {/each}
        </div>
      {/if}
    </div>
  {:else if qActive}
    <!-- Search Results View -->
    {#if error}
      <p class={styles.errState}>{error}</p>
    {:else if !loading && !items.length}
      <p class={styles.emptyState}>По запросу «{lastQuery}» ничего не найдено.</p>
    {:else}
      <div class={[styles.sections, { [styles.dimmed]: loading }]}>
        {#if resultTracks.length}
          <div class={styles.block}>
            <div class={styles.blockHead}>
              <h3 class={styles.blockTitle}>Найденные треки</h3>
              <span class={styles.blockCount}>{loading ? "Поиск…" : resultTracks.length}</span>
            </div>
            <div class={styles.trackGrid}>
              {#each resultTracks as track, i (`${track?.ID || "r"}:${i}`)}
                <div
                  class={[styles.trackRow, { [styles.playing]: $speaker?.music?.track?.ID === track.ID }]}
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
                      class={[styles.iconBtn, { [styles.liked]: likedSet.has(track.ID) }]}
                      aria-label="Лайк"
                      onclick={(e) => toggleLike(track, e)}
                    >
                      {@html icon("heart")}
                    </button>
                    <button
                      type="button"
                      class={styles.iconBtn}
                      aria-label="В очередь"
                      onclick={(e) => queueTrack(track, e)}
                    >
                      {@html icon("plus")}
                    </button>
                  </div>
                </div>
              {/each}
            </div>
          </div>
        {:else if loading}
          <p class={styles.emptyState}>Ищу в YouTube Music…</p>
        {/if}

        {#if resultCollections.length}
          <div class={[styles.block, resultTracks.length ? styles.blockDivider : ""]}>
            <div class={styles.blockHead}>
              <h3 class={styles.blockTitle}>Альбомы и плейлисты</h3>
              <span class={styles.blockCount}>{resultCollections.length}</span>
            </div>
            <div class={styles.shelfScroll}>
              {#each resultCollections as col, i (`${col?.ID || "rc"}:${i}`)}
                <button type="button" class={styles.coverTile} onclick={() => openCollection(col)}>
                  <div class={styles.tileCover}>
                    {#if col.Thumb}
                      <img class={styles.tileImg} src={col.Thumb} alt="" loading="lazy" />
                    {:else}
                      <span class={styles.coverFallback}>{@html icon("music")}</span>
                    {/if}
                  </div>
                  <span class={styles.tileTitle}>{col.Title}</span>
                  <span class={styles.tileSub}>{colSub(col)}</span>
                </button>
              {/each}
            </div>
          </div>
        {/if}
      </div>
    {/if}
  {:else}
    <!-- Idle Showcase: Mood Strip + Recent Searches + Quick Picks + Collections Shelf -->
    <div class={styles.moodStrip}>
      {#each MOODS as m}
        <button
          type="button"
          class={[styles.moodChip, { [styles.moodActive]: mood === m.id }]}
          onclick={() => selectMood(m.id)}
        >
          {@html icon(m.iconName)}
          <span>{m.label}</span>
        </button>
      {/each}
      <button
        type="button"
        class={styles.waveLaunch}
        disabled={busy}
        title="Запустить волну выбранного настроения"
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
        onclick={() => loadCatalog(mood, true)}
      >
        {@html icon("refresh")}
      </button>
    </div>

    {#if recent.length}
      <div class={styles.recentRow}>
        <span class={styles.recentLabel}>Недавние:</span>
        {#each recent as r}
          <button type="button" class={styles.recentChip} onclick={() => useRecent(r)}>
            {r}
          </button>
        {/each}
      </div>
    {/if}

    {#if catalogError && !catalog}
      <p class={styles.errState}>{catalogError}</p>
    {:else if !catalog && catalogLoading}
      <p class={styles.emptyState}>Загружаю витрину YouTube Music…</p>
    {:else}
      <div class={[styles.sections, { [styles.dimmed]: catalogLoading }]}>
        {#if showIdlePicks && visibleQuickPicks.length}
          <div class={styles.block}>
            <div class={styles.blockHead}>
              <h3 class={styles.blockTitle}>Быстрый выбор</h3>
              {#if kind === "all" && quickPicks.length > 6}
                <button
                  type="button"
                  class={styles.moreBtn}
                  onclick={() => { showAllPicks = !showAllPicks; }}
                >
                  {showAllPicks ? "Свернуть" : `Показать все (${quickPicks.length})`}
                </button>
              {:else}
                <span class={styles.blockCount}>{visibleQuickPicks.length}</span>
              {/if}
            </div>
            <div class={styles.trackGrid}>
              {#each visibleQuickPicks as track, i (`${track?.ID || "qp"}:${i}`)}
                <div
                  class={[styles.trackRow, { [styles.playing]: $speaker?.music?.track?.ID === track.ID }]}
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
                  </div>
                  <div class={styles.trackInfo}>
                    <span class={styles.trackTitle}>{track.Title}</span>
                    <span class={styles.trackAuthor}>{track.Author || "YouTube Music"}</span>
                  </div>
                  <div class={styles.rowBtns}>
                    <button
                      type="button"
                      class={[styles.iconBtn, { [styles.liked]: likedSet.has(track.ID) }]}
                      aria-label="Лайк"
                      onclick={(e) => toggleLike(track, e)}
                    >
                      {@html icon("heart")}
                    </button>
                    <button
                      type="button"
                      class={styles.iconBtn}
                      aria-label="В очередь"
                      onclick={(e) => queueTrack(track, e)}
                    >
                      {@html icon("plus")}
                    </button>
                  </div>
                </div>
              {/each}
            </div>
          </div>
        {/if}

        {#if showIdleCols && visibleCollections.length}
          <div class={[styles.block, showIdlePicks && visibleQuickPicks.length ? styles.blockDivider : ""]}>
            <div class={styles.blockHead}>
              <h3 class={styles.blockTitle}>
                {kind === "albums" ? "Альбомы" : kind === "playlists" ? "Плейлисты" : "Подборки и альбомы"}
              </h3>
              <span class={styles.blockHint}>Нажмите, чтобы открыть треклист</span>
            </div>
            <div class={styles.shelfScroll}>
              {#each visibleCollections as col, i (`${col?.ID || "c"}:${i}`)}
                <button type="button" class={styles.coverTile} onclick={() => openCollection(col)}>
                  <div class={styles.tileCover}>
                    {#if col.Thumb}
                      <img class={styles.tileImg} src={col.Thumb} alt="" loading="lazy" />
                    {:else}
                      <span class={styles.coverFallback}>{@html icon("music")}</span>
                    {/if}
                  </div>
                  <span class={styles.tileTitle}>{col.Title}</span>
                  <span class={styles.tileSub}>{colSub(col)}</span>
                </button>
              {/each}
            </div>
          </div>
        {/if}

        {#if (!showIdlePicks || !visibleQuickPicks.length) && (!showIdleCols || !visibleCollections.length)}
          <p class={styles.emptyState}>
            {kind === "albums"
              ? "Альбомов в этой подборке нет — воспользуйтесь поиском выше."
              : "В этом разделе пока пусто. Попробуйте другое настроение или поиск."}
          </p>
        {/if}
      </div>
    {/if}
  {/if}
</section>
