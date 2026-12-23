<script>
  import { onMount } from "svelte";
  import { icon, toast } from "#helpers/core.js";
  import { speaker } from "#state/panelState.js";
  import {
    music,
    playMusicAction,
    setYoutubeLike,
    subscribeLikes,
    syncLikedIds,
    youtubeLibrary,
    youtubePlaylistItems,
  } from "#state/player.js";
  import qStyles from "../PlayerQueue/PlayerQueue.module.css";
  import styles from "./YouTubeLibrary.module.css";

  let tab = $state("liked");
  let library = $state.raw(null);
  let loading = $state(false);
  let loadError = $state("");
  let filterText = $state("");
  let showFilter = $state(false);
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

  async function playAction(body) {
    if (busy) return;
    busy = true;
    try {
      await playMusicAction(body);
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
          <ul class={[qStyles.list, styles.scrollList]}>
            {#each filteredLiked as { track, index } (track.ID)}
              <li class={qStyles.row}>
                <button
                  class={qStyles.track}
                  type="button"
                  aria-label={`Включить «${track.Title || "…"}»`}
                  disabled={busy || !track.ID}
                  onclick={() => playAction({ action: "liked", index })}
                >
                  <img class={qStyles.image} src={thumbnail(track)} alt="" loading="lazy" />
                  <span class={qStyles.description}>
                    <b>{track.Title || track.ID}</b>
                    <span>{track.Author || ""}</span>
                  </span>
                </button>
                <button
                  class={["ib", qStyles.remove, qStyles.keepVisible, "liked"]}
                  type="button"
                  disabled={busy || !track.ID}
                  aria-pressed="true"
                  aria-label={`Убрать лайк «${track.Title || "…"}»`}
                  data-tip="Убрать лайк"
                  onclick={(event) => toggleLike(track, false, event)}
                >
                  {@html icon("heart")}
                </button>
                <button
                  class={["ib", qStyles.remove]}
                  type="button"
                  disabled={busy || !track.ID}
                  aria-label={`Добавить в очередь «${track.Title || "…"}»`}
                  data-tip="В очередь"
                  onclick={() => queueTrack(track)}
                >
                  {@html icon("plus")}
                </button>
              </li>
            {/each}
          </ul>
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
        <ul class={[qStyles.list, styles.scrollList]}>
          {#each filteredPlaylistTracks as { track, index } (track.ID + ":" + index)}
            {@const trackLiked = likedSet.has(track.ID)}
            <li class={qStyles.row}>
              <button
                class={qStyles.track}
                type="button"
                aria-label={`Включить «${track.Title || "…"}»`}
                disabled={busy || !track.ID}
                onclick={() => playAction({ action: "playlist", id: selectedPlaylist.ID, index })}
              >
                <img class={qStyles.image} src={thumbnail(track)} alt="" loading="lazy" />
                <span class={qStyles.description}>
                  <b>{track.Title || track.ID}</b>
                  <span>{track.Author || ""}</span>
                </span>
              </button>
              <button
                class={["ib", qStyles.remove, { [qStyles.keepVisible]: trackLiked, liked: trackLiked }]}
                type="button"
                disabled={busy || !track.ID}
                aria-pressed={trackLiked}
                aria-label={trackLiked ? `Убрать лайк «${track.Title || "…"}»` : `Поставить лайк «${track.Title || "…"}»`}
                data-tip={trackLiked ? "Убрать лайк" : "Поставить лайк"}
                onclick={(event) => toggleLike(track, !trackLiked, event)}
              >
                {@html icon("heart")}
              </button>
              <button
                class={["ib", qStyles.remove]}
                type="button"
                disabled={busy || !track.ID}
                aria-label={`Добавить в очередь «${track.Title || "…"}»`}
                data-tip="В очередь"
                onclick={() => queueTrack(track)}
              >
                {@html icon("plus")}
              </button>
            </li>
          {/each}
        </ul>
      {:else if playlistTracks.length}
        <p class="mq-empty">По фильтру «{filterText}» ничего не найдено</p>
      {:else}
        <p class="mq-empty">В этом плейлисте нет доступных видео</p>
      {/if}
    {:else if loading && !library}
      <p class="mq-empty">Загружаю плейлисты…</p>
    {:else if filteredPlaylists.length}
      <div class="ml-pl-grid">
        {#each filteredPlaylists as pl (pl.ID)}
          <div class="ml-pl-card">
            <button
              class="ml-pl-hit"
              type="button"
              aria-label={`Открыть плейлист «${pl.Title}»`}
              onclick={() => openPlaylist(pl)}
            >
              <span class="ml-pl-art">
                {#if pl.Thumb}
                  <img src={pl.Thumb} alt="" loading="lazy" />
                {:else}
                  {@html icon("music")}
                {/if}
              </span>
              <span class="ml-pl-name">{pl.Title}</span>
              <span class="ml-pl-count">{pl.Count || "Плейлист"}</span>
            </button>
            <button
              class="ml-pl-play"
              type="button"
              disabled={busy}
              aria-label={`Включить плейлист «${pl.Title}»`}
              data-tip="Включить"
              onclick={() => playAction({ action: "playlist", id: pl.ID })}
            >{@html icon("play", "solid")}</button>
          </div>
        {/each}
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
