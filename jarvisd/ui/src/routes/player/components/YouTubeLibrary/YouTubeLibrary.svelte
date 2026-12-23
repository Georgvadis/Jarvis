<script>
  import { onMount } from "svelte";
  import { icon, toast } from "#helpers/core.js";
  import { speaker } from "#state/panelState.js";
  import {
    music,
    playMusicAction,
    playOptimisticTrack,
    readCachedLibrary,
    setYoutubeLike,
    subscribeLikes,
    syncLikedIds,
    youtubeLibrary,
    youtubePlaylistItems,
  } from "#state/player.js";
  import qStyles from "../PlayerQueue/PlayerQueue.module.css";
  import styles from "./YouTubeLibrary.module.css";

  let tab = $state("liked");
  let library = $state.raw(readCachedLibrary());
  let loading = $state(false);
  let loadError = $state("");
  let filterText = $state("");
  let showFilter = $state(false);
  let cfIdx = $state(0);
  let plIdx = $state(0);
  let plTrackIdx = $state(0);
  let lastWheelAt = 0;

  let selectedPlaylist = $state.raw(null);
  let playlistTracks = $state.raw([]);
  let playlistLoading = $state(false);
  let playlistError = $state("");
  let busy = $state(false);
  let likedSet = $state.raw(new Set());
  let lastSignedKey = "";
  let librarySeq = 0;
  let playlistSeq = 0;

  let youtube = $derived($speaker?.youtube);
  let signedIn = $derived(
    Boolean(youtube?.plugin && (youtube?.account?.signed_in || youtube?.set)),
  );
  let accountLabel = $derived(
    [
      youtube?.account?.name && youtube.account.name !== "Аккаунт Google" ? youtube.account.name : "",
      youtube?.account?.handle || youtube?.account?.email || "",
    ]
      .filter((v, i, arr) => v && arr.indexOf(v) === i)
      .join(" · "),
  );
  let signedKey = $derived(
    signedIn
      ? `${Boolean(youtube?.account?.signed_in)}:${Boolean(youtube?.set)}:${youtube?.account?.name || ""}:${youtube?.account?.handle || ""}:${youtube?.account?.email || ""}`
      : "",
  );
  let liked = $derived(library?.liked || []);
  let playlists = $derived(library?.playlists || []);
  let needle = $derived(filterText.trim().toLowerCase());
  let filteredLiked = $derived(
    liked
      .map((track, index) => ({ track, index }))
      .filter(({ track }) =>
        !needle
        || (track.Title || "").toLowerCase().includes(needle)
        || (track.Author || "").toLowerCase().includes(needle),
      ),
  );
  let filteredPlaylists = $derived(
    playlists.filter((pl) =>
      !needle || (pl.Title || "").toLowerCase().includes(needle),
    ),
  );
  let filteredPlaylistTracks = $derived(
    playlistTracks
      .map((track, index) => ({ track, index }))
      .filter(({ track }) =>
        !needle
        || (track.Title || "").toLowerCase().includes(needle)
        || (track.Author || "").toLowerCase().includes(needle),
      ),
  );

  onMount(() => {
    return subscribeLikes((ids, change) => {
      likedSet = new Set(ids);
      if (change?.id && library) {
        const currentLiked = library.liked || [];
        const rest = currentLiked.filter((item) => item.ID !== change.id);
        let nextLiked = rest;
        if (change.liked) {
          const entry = {
            ID: change.id,
            Title: change.track?.Title || change.id,
            Author: change.track?.Author || "",
          };
          nextLiked = [entry, ...rest];
        }
        library = { ...library, liked: nextLiked };
      }
    });
  });

  $effect(() => {
    const key = signedKey;
    if (!key) {
      lastSignedKey = "";
      library = null;
      loadError = "";
      selectedPlaylist = null;
      playlistTracks = [];
      playlistError = "";
      return;
    }
    if (key !== lastSignedKey) {
      lastSignedKey = key;
      void fetchLibrary(false);
    }
  });

  async function fetchLibrary(refresh = false) {
    if (!signedIn) return;
    const seq = ++librarySeq;
    loading = true;
    loadError = "";
    try {
      const data = await youtubeLibrary(refresh);
      if (seq !== librarySeq) return;
      library = data;
      loadError = data?.error || "";
      if (Array.isArray(data?.liked)) {
        syncLikedIds(data.liked.map((t) => t.ID));
      }
      if (refresh && selectedPlaylist) {
        void openPlaylist(selectedPlaylist, true);
      }
    } catch (error) {
      if (seq === librarySeq) {
        loadError = error?.message || "Не удалось загрузить медиатеку";
      }
    } finally {
      if (seq === librarySeq) loading = false;
    }
  }

  async function openPlaylist(pl, refresh = false) {
    if (!pl?.ID) return;
    const seq = ++playlistSeq;
    selectedPlaylist = pl;
    playlistTracks = [];
    playlistError = "";
    playlistLoading = true;
    try {
      const data = await youtubePlaylistItems(pl.ID, refresh);
      if (seq !== playlistSeq) return;
      playlistTracks = data?.tracks || [];
    } catch (error) {
      if (seq === playlistSeq) {
        playlistError = error?.message || "Не удалось загрузить плейлист";
      }
    } finally {
      if (seq === playlistSeq) playlistLoading = false;
    }
  }

  async function playAction(body, track = null) {
    if (busy) return;
    busy = true;
    try {
      if (track?.ID) {
        await playOptimisticTrack(track, body);
      } else {
        await playMusicAction(body);
      }
    } finally {
      busy = false;
    }
  }

  function queueTrack(track) {
    if (!track?.ID || busy) return;
    busy = true;
    void (async () => {
      try {
        const ok = await music({
          action: "queue",
          query: track.ID,
          title: track.Title || "",
          author: track.Author || "",
        });
        if (ok) toast("Добавлено в очередь");
      } finally {
        busy = false;
      }
    })();
  }

  function toggleLike(track, nextLiked, event) {
    if (!track?.ID || busy) return;
    busy = true;
    void (async () => {
      try {
        await setYoutubeLike(track.ID, nextLiked, track, event?.currentTarget);
      } finally {
        busy = false;
      }
    })();
  }

  function clampIdx(idx, len) {
    if (!len) return 0;
    return Math.max(0, Math.min(len - 1, idx));
  }

  let likedActive = $derived(clampIdx(cfIdx, filteredLiked.length));
  let plActive = $derived(clampIdx(plIdx, filteredPlaylists.length));
  let plTrackActive = $derived(clampIdx(plTrackIdx, filteredPlaylistTracks.length));

  function onWheelFlow(event, getIdx, setIdx, len) {
    if (len < 2) return;
    const now = Date.now();
    if (now - lastWheelAt < 120) return;
    const delta = Math.abs(event.deltaX) > Math.abs(event.deltaY) ? event.deltaX : event.deltaY;
    if (Math.abs(delta) < 12) return;
    event.preventDefault();
    lastWheelAt = now;
    const cur = getIdx();
    setIdx(delta > 0 ? Math.min(len - 1, cur + 1) : Math.max(0, cur - 1));
  }

  function coverStyle(d) {
    const abs = Math.abs(d);
    const tx = d * 108;
    const ry = d === 0 ? 0 : d < 0 ? 38 : -38;
    const sc = d === 0 ? 1.05 : abs === 1 ? 0.84 : 0.68;
    const op = d === 0 ? 1 : abs === 1 ? 0.84 : 0.44;
    return `transform:translateX(${tx}px) rotateY(${ry}deg) scale(${sc});z-index:${10 - abs};opacity:${op}`;
  }

  const preloadedUrls = new Set();

  function preloadAround(list, center, getUrl) {
    if (typeof Image === "undefined" || !list?.length) return;
    const from = Math.max(0, center - 4);
    const to = Math.min(list.length - 1, center + 4);
    for (let i = from; i <= to; i++) {
      const url = getUrl(list[i]);
      if (!url || preloadedUrls.has(url)) continue;
      preloadedUrls.add(url);
      const img = new Image();
      img.decoding = "async";
      img.src = url;
    }
  }

  $effect(() => {
    if (tab === "liked") {
      preloadAround(filteredLiked, likedActive, (e) => thumbnail(e.track));
    } else if (selectedPlaylist) {
      preloadAround(filteredPlaylistTracks, plTrackActive, (e) => thumbnail(e.track));
    } else {
      preloadAround(filteredPlaylists, plActive, (pl) => pl.Thumb || "");
    }
  });

  function thumbnail(track) {
    return track?.ID && !/^\d+$/.test(track.ID)
      ? `https://i.ytimg.com/vi/${encodeURIComponent(track.ID)}/mqdefault.jpg`
      : "";
  }
</script>

{#if signedIn}
  <div class="ml-stage" aria-label="Медиатека YouTube">
    <div class="ml-bar">
      <div class="dj-sleep-seg" role="tablist" aria-label="Разделы медиатеки">
        <button
          type="button"
          role="tab"
          class="dj-sbtn"
          class:on={tab === "liked"}
          aria-selected={tab === "liked"}
          onclick={() => { tab = "liked"; }}
        >
          Лайки{#if liked.length} <span class="ml-cnt">{liked.length}</span>{/if}
        </button>
        <button
          type="button"
          role="tab"
          class="dj-sbtn"
          class:on={tab === "playlists"}
          aria-selected={tab === "playlists"}
          onclick={() => { tab = "playlists"; }}
        >
          Плейлисты{#if playlists.length} <span class="ml-cnt">{playlists.length}</span>{/if}
        </button>
      </div>

      <div class="ml-bar-actions">
        {#if tab === "liked" && liked.length}
          <button
            class="mq-icon-btn primary"
            type="button"
            disabled={busy}
            data-tip="Слушать всё"
            aria-label="Слушать всё"
            onclick={() => playAction({ action: "liked" })}
          >{@html icon("play", "solid")}</button>
          <button
            class="mq-icon-btn"
            type="button"
            disabled={busy}
            data-tip="Вперемешку"
            aria-label="Вперемешку"
            onclick={() => playAction({ action: "liked", shuffle: true })}
          >{@html icon("shuffle")}</button>
        {/if}
        {#if liked.length || playlists.length || playlistTracks.length}
          <button
            class="mq-icon-btn"
            class:on={showFilter || Boolean(filterText)}
            type="button"
            data-tip="Фильтр"
            aria-label="Фильтр в медиатеке"
            onclick={() => { showFilter = !showFilter; }}
          >{@html icon(showFilter ? "x" : "search")}</button>
        {/if}
        <button
          class="mq-icon-btn"
          type="button"
          disabled={loading || playlistLoading}
          data-tip="Обновить"
          aria-label="Обновить медиатеку"
          onclick={() => fetchLibrary(true)}
        >{@html icon("refresh")}</button>
      </div>
    </div>

    {#if loadError}
      <p class={styles.errorNote}>{loadError}</p>
    {/if}

    {#if showFilter || filterText}
      <div class="ml-filter-row">
        <input
          type="search"
          class="dj-input"
          placeholder={tab === "liked" ? "Фильтр по лайкам…" : selectedPlaylist ? "Фильтр по трекам…" : "Фильтр по плейлистам…"}
          autocomplete="off"
          aria-label="Фильтр в медиатеке"
          bind:value={filterText}
        />
      </div>
    {/if}

    {#if tab === "liked"}
      {#if loading && !library}
        <p class="mq-empty">Загружаю лайки…</p>
      {:else if liked.length}
        {#if filteredLiked.length}
          {@const cur = filteredLiked[likedActive]}
          <div class="cf-stage" onwheel={(e) => onWheelFlow(e, () => likedActive, (v) => { cfIdx = v; }, filteredLiked.length)}>
            {#each filteredLiked as entry, i (entry.track.ID)}
              {@const d = i - likedActive}
              {#if Math.abs(d) <= 2}
                <button
                  type="button"
                  class="cf-item"
                  style={coverStyle(d)}
                  onclick={() => (d === 0 ? playAction({ action: "liked", index: entry.index }, entry.track) : (cfIdx = i))}
                  aria-label={entry.track.Title || entry.track.ID}
                >
                  <img src={thumbnail(entry.track)} alt="" decoding="async" />
                  <span class="cf-scrim" aria-hidden="true"></span>
                  <span class="cf-txt">
                    <b>{entry.track.Title || entry.track.ID}</b>
                    <small>{entry.track.Author || ""}</small>
                  </span>
                </button>
              {/if}
            {/each}
          </div>
          <div class="cf-meta">
            <div class="cf-title">{cur.track.Title || cur.track.ID}</div>
            <div class="cf-sub">{cur.track.Author || "YouTube"} · {likedActive + 1} / {filteredLiked.length}</div>
            <div class="cf-controls">
              <button type="button" class="mq-icon-btn" disabled={likedActive === 0} aria-label="Предыдущий" onclick={() => { cfIdx = Math.max(0, likedActive - 1); }}>{@html icon("left")}</button>
              <button type="button" class="dj-btn-go" disabled={busy} onclick={() => playAction({ action: "liked", index: cur.index }, cur.track)}>{@html icon("play", "solid")}<span>Играть</span></button>
              <button type="button" class="mq-icon-btn" disabled={busy} data-tip="В очередь" aria-label="В очередь" onclick={() => queueTrack(cur.track)}>{@html icon("plus")}</button>
              <button type="button" class="mq-icon-btn liked" disabled={busy} data-tip="Убрать лайк" aria-label="Убрать лайк" onclick={(e) => toggleLike(cur.track, false, e)}>{@html icon("heart")}</button>
              <button type="button" class="mq-icon-btn" disabled={likedActive >= filteredLiked.length - 1} aria-label="Следующий" onclick={() => { cfIdx = Math.min(filteredLiked.length - 1, likedActive + 1); }}>{@html icon("right")}</button>
            </div>
          </div>
        {:else}
          <p class="mq-empty">По фильтру «{filterText}» ничего не найдено</p>
        {/if}
      {:else}
        <p class="mq-empty">Понравившиеся треки пока не найдены</p>
      {/if}
    {:else if selectedPlaylist}
      <div class="ml-pl-head">
        <button
          class="mq-icon-btn"
          type="button"
          aria-label="Все плейлисты"
          data-tip="Все плейлисты"
          onclick={() => {
            selectedPlaylist = null;
            playlistTracks = [];
            playlistError = "";
            plTrackIdx = 0;
          }}
        >{@html icon("left")}</button>
        <span class="ml-pl-title" title={selectedPlaylist.Title}>{selectedPlaylist.Title}</span>
        <div class="ml-bar-actions">
          <button
            class="mq-icon-btn primary"
            type="button"
            disabled={busy}
            data-tip="Слушать всё"
            aria-label="Слушать всё"
            onclick={() => playAction({ action: "playlist", id: selectedPlaylist.ID })}
          >{@html icon("play", "solid")}</button>
          <button
            class="mq-icon-btn"
            type="button"
            disabled={busy}
            data-tip="Вперемешку"
            aria-label="Вперемешку"
            onclick={() => playAction({ action: "playlist", id: selectedPlaylist.ID, shuffle: true })}
          >{@html icon("shuffle")}</button>
        </div>
      </div>
      {#if playlistLoading}
        <p class="mq-empty">Загружаю треки плейлиста…</p>
      {:else if playlistError}
        <p class={styles.errorNote}>{playlistError}</p>
      {:else if filteredPlaylistTracks.length}
        {@const cur = filteredPlaylistTracks[plTrackActive]}
        {@const trackLiked = likedSet.has(cur.track.ID)}
        <div class="cf-stage" onwheel={(e) => onWheelFlow(e, () => plTrackActive, (v) => { plTrackIdx = v; }, filteredPlaylistTracks.length)}>
          {#each filteredPlaylistTracks as entry, i (entry.track.ID + ":" + entry.index)}
            {@const d = i - plTrackActive}
            {#if Math.abs(d) <= 2}
              <button
                type="button"
                class="cf-item"
                style={coverStyle(d)}
                onclick={() => (d === 0 ? playAction({ action: "playlist", id: selectedPlaylist.ID, index: entry.index }, entry.track) : (plTrackIdx = i))}
                aria-label={entry.track.Title || entry.track.ID}
              >
                <img src={thumbnail(entry.track)} alt="" decoding="async" />
                <span class="cf-scrim" aria-hidden="true"></span>
                <span class="cf-txt">
                  <b>{entry.track.Title || entry.track.ID}</b>
                  <small>{entry.track.Author || ""}</small>
                </span>
              </button>
            {/if}
          {/each}
        </div>
        <div class="cf-meta">
          <div class="cf-title">{cur.track.Title || cur.track.ID}</div>
          <div class="cf-sub">{cur.track.Author || "YouTube"} · {plTrackActive + 1} / {filteredPlaylistTracks.length}</div>
          <div class="cf-controls">
            <button type="button" class="mq-icon-btn" disabled={plTrackActive === 0} aria-label="Предыдущий" onclick={() => { plTrackIdx = Math.max(0, plTrackActive - 1); }}>{@html icon("left")}</button>
            <button type="button" class="dj-btn-go" disabled={busy} onclick={() => playAction({ action: "playlist", id: selectedPlaylist.ID, index: cur.index }, cur.track)}>{@html icon("play", "solid")}<span>Играть</span></button>
            <button type="button" class="mq-icon-btn" disabled={busy} data-tip="В очередь" aria-label="В очередь" onclick={() => queueTrack(cur.track)}>{@html icon("plus")}</button>
            <button type="button" class={["mq-icon-btn", { liked: trackLiked }]} disabled={busy} aria-label={trackLiked ? "Убрать лайк" : "Поставить лайк"} onclick={(e) => toggleLike(cur.track, !trackLiked, e)}>{@html icon("heart")}</button>
            <button type="button" class="mq-icon-btn" disabled={plTrackActive >= filteredPlaylistTracks.length - 1} aria-label="Следующий" onclick={() => { plTrackIdx = Math.min(filteredPlaylistTracks.length - 1, plTrackActive + 1); }}>{@html icon("right")}</button>
          </div>
        </div>
      {:else if playlistTracks.length}
        <p class="mq-empty">По фильтру «{filterText}» ничего не найдено</p>
      {:else}
        <p class="mq-empty">В этом плейлисте нет доступных видео</p>
      {/if}
    {:else if loading && !library}
      <p class="mq-empty">Загружаю плейлисты…</p>
    {:else if filteredPlaylists.length}
      {@const curPl = filteredPlaylists[plActive]}
      <div class="cf-stage" onwheel={(e) => onWheelFlow(e, () => plActive, (v) => { plIdx = v; }, filteredPlaylists.length)}>
        {#each filteredPlaylists as pl, i (pl.ID)}
          {@const d = i - plActive}
          {#if Math.abs(d) <= 2}
            <button
              type="button"
              class="cf-item"
              style={coverStyle(d)}
              onclick={() => (d === 0 ? openPlaylist(pl) : (plIdx = i))}
              aria-label={pl.Title}
            >
              {#if pl.Thumb}
                <img src={pl.Thumb} alt="" decoding="async" />
              {:else}
                <span class="cf-fallback">{@html icon("music")}</span>
              {/if}
              <span class="cf-scrim" aria-hidden="true"></span>
              <span class="cf-txt">
                <b>{pl.Title}</b>
                <small>{pl.Count || "Плейлист"}</small>
              </span>
            </button>
          {/if}
        {/each}
      </div>
      <div class="cf-meta">
        <div class="cf-title">{curPl.Title}</div>
        <div class="cf-sub">{curPl.Count || "Плейлист"} · {plActive + 1} / {filteredPlaylists.length}</div>
        <div class="cf-controls">
          <button type="button" class="mq-icon-btn" disabled={plActive === 0} aria-label="Предыдущий" onclick={() => { plIdx = Math.max(0, plActive - 1); }}>{@html icon("left")}</button>
          <button type="button" class="dj-btn-go" disabled={busy} onclick={() => playAction({ action: "playlist", id: curPl.ID })}>{@html icon("play", "solid")}<span>Играть</span></button>
          <button type="button" class="mq-icon-btn" onclick={() => openPlaylist(curPl)} data-tip="Открыть треки" aria-label="Открыть треки">{@html icon("list")}</button>
          <button type="button" class="mq-icon-btn" disabled={plActive >= filteredPlaylists.length - 1} aria-label="Следующий" onclick={() => { plIdx = Math.min(filteredPlaylists.length - 1, plActive + 1); }}>{@html icon("right")}</button>
        </div>
      </div>
    {:else if playlists.length}
      <p class="mq-empty">По фильтру «{filterText}» плейлисты не найдены</p>
    {:else}
      <p class="mq-empty">Сохранённых плейлистов пока нет</p>
    {/if}
  </div>
{:else}
  <section class="plg-empty">
    <p class="muted">Войдите в аккаунт YouTube, чтобы видеть лайки и плейлисты.</p>
    <a class="dj-btn-go" href="/connections/youtube">{@html icon("music")} <span>Войти в YouTube</span></a>
  </section>
{/if}
