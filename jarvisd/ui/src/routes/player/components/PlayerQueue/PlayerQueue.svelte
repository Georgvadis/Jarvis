<script>
  import { onMount } from "svelte";
  import { icon, toast } from "#helpers/core.js";
  import { speaker } from "#state/panelState.js";
  import { music, playMusicQuery, playOptimisticTrack, setYoutubeLike, subscribeLikes, subscribeMusic } from "#state/player.js";
  import styles from "./PlayerQueue.module.css";

  let state = $state.raw(null);
  let query = $state("");
  let histFilter = $state("");
  let showHistFilter = $state(false);
  let busy = $state(false);
  let likedSet = $state.raw(new Set());
  let disposed = false;
  let playing = $derived(!!(state?.playing || state?.paused));
  let yandex = $derived(state?.source === "yandex");
  let current = $derived(state?.track || {});
  let queued = $derived(state?.queue || 0);
  let next = $derived(yandex ? [] : state?.next || []);
  let allHistory = $derived((state?.history || []).filter((track) => !(playing && !yandex && track.ID === current.ID)).slice(0, 20));
  let history = $derived.by(() => {
    const q = histFilter.trim().toLowerCase();
    if (!q) return allHistory.slice(0, 12);
    return allHistory.filter((t) =>
      (t.Title || "").toLowerCase().includes(q) || (t.Author || "").toLowerCase().includes(q)
    ).slice(0, 12);
  });
  let youtubeSigned = $derived(Boolean($speaker?.youtube?.plugin && ($speaker?.youtube?.account?.signed_in || $speaker?.youtube?.set)));

  onMount(() => {
    const unsubscribe = subscribeMusic((snapshot) => state = snapshot);
    const unsubLikes = subscribeLikes((ids) => { likedSet = new Set(ids); });
    return () => {
      disposed = true;
      unsubscribe();
      unsubLikes();
    };
  });

  async function run(action) {
    if (busy) return;
    busy = true;
    try {
      await action();
    } finally {
      busy = false;
    }
  }

  function submit(event) {
    event.preventDefault();
    const text = query.trim();
    if (!text) return;
    const addToQueue = event.submitter?.value === "queue";
    void run(async () => {
      const ok = addToQueue ? await music({ action: "queue", query: text }) : await playMusicQuery(text);
      if (!ok || disposed) return;
      query = "";
      if (addToQueue) toast("Добавлено в очередь");
    });
  }

  function play(track, index) {
    if (!track.ID) return;
    void run(async () => {
      if (index != null) void music({ action: "unqueue", index });
      await playOptimisticTrack(track, { action: "id", query: track.ID, title: track.Title || "", author: track.Author || "" });
    });
  }

  function queueHistory(track) {
    if (!track?.ID) return;
    void run(async () => {
      const ok = await music({ action: "queue", query: track.ID, title: track.Title || "", author: track.Author || "" });
      if (ok && !disposed) toast("Добавлено в очередь");
    });
  }

  function remove(index) {
    void run(() => music({ action: "unqueue", index }));
  }

  function toggleLike(track, event) {
    if (!track?.ID || busy || !youtubeSigned) return;
    const liked = !likedSet.has(track.ID);
    void run(() => setYoutubeLike(track.ID, liked, track, event?.currentTarget));
  }

  function isYoutubeTrack(track) {
    return Boolean(track?.ID && !/^\d+$/.test(track.ID));
  }

  function thumbnail(track) {
    return track.ID && !/^\d+$/.test(track.ID) ? `https://i.ytimg.com/vi/${encodeURIComponent(track.ID)}/mqdefault.jpg` : "";
  }
</script>

{#snippet trackInfo(track, image, badge, isCurrent = false)}
  {#if image}
    <img class={styles.image} src={image} alt="" loading="lazy">
  {:else}
    <span class={styles.image}></span>
  {/if}
  <span class={styles.description}><b>{track.Title || "…"}</b><span>{track.Author || ""}</span></span>
  {#if isCurrent}
    <span class={["np-eq", styles.equalizer]} aria-hidden="true"><i></i><i></i><i></i></span>
  {:else if badge}
    <span class="badge">{badge}</span>
  {/if}
{/snippet}

{#snippet row(track, badge = "", index = null, allowQueue = false)}
  {@const liked = isYoutubeTrack(track) && likedSet.has(track.ID)}
  <li class={styles.row}>
    <button class={styles.track} type="button" aria-label={`Включить «${track.Title || "…"}»`}
      disabled={busy || !track.ID} onclick={() => play(track, index)}>
      {@render trackInfo(track, thumbnail(track), badge)}
    </button>
    {#if allowQueue && track.ID}
      <button class={["ib", styles.remove]} type="button" disabled={busy}
        aria-label={`Добавить в очередь «${track.Title || "…"}»`} data-tip="В очередь" onclick={() => queueHistory(track)}>
        {@html icon("plus")}
      </button>
    {/if}
    {#if youtubeSigned && isYoutubeTrack(track)}
      <button class={["ib", styles.remove, { [styles.keepVisible]: liked, liked }]} type="button" disabled={busy}
        aria-label={liked ? `Убрать лайк «${track.Title || "…"}»` : `Поставить лайк «${track.Title || "…"}»`}
        aria-pressed={liked}
        data-tip={liked ? "Убрать лайк" : "Поставить лайк"}
        onclick={(event) => toggleLike(track, event)}>
        {@html icon("heart")}
      </button>
    {/if}
    {#if index != null}
      <button class={["ib", styles.remove]} type="button" disabled={busy}
        aria-label={`Убрать из очереди «${track.Title || "…"}»`} data-tip="Убрать" onclick={() => remove(index)}>
        {@html icon("x")}
      </button>
    {/if}
  </li>
{/snippet}

<div class="mq-stage">
  <form class="mq-add-row" onsubmit={submit}>
    <label class="mq-field">
      {@html icon("search")}
      <input type="text" placeholder="Название или ссылка на YouTube" autocomplete="off"
        aria-label="Что включить" bind:value={query} readonly={busy}>
    </label>
    <button class="mq-icon-btn primary" type="submit" value="play" disabled={busy || !query.trim()}
      data-tip="Включить сейчас" aria-label="Включить сейчас">{@html icon("play", "solid")}</button>
    <button class="mq-icon-btn" type="submit" value="queue" disabled={busy || !query.trim()}
      data-tip="В очередь" aria-label="В очередь">{@html icon("plus")}</button>
  </form>

  <div class="mq-block" aria-label="Текущая очередь">
    {#if state}
      <div class="mq-status">
        <span>{yandex ? "Яндекс Музыка" : `${queued} в очереди${state.repeat ? " · повтор" : state.radio ? " · дальше похожее" : ""}`}</span>
      </div>
    {/if}
    {#if playing || next.length}
      <div class="tl-rail">
        {#if playing}
          {@const curImg = (yandex && state.cover) || thumbnail(current)}
          <div class="tl-node now" aria-current="true">
            <span class="tl-dot" aria-hidden="true"></span>
            <span class="tl-art">
              {#if curImg}<img src={curImg} alt="" loading="lazy">{:else}{@html icon("music")}{/if}
            </span>
            <span class="tl-meta">
              <b>{current.Title || "…"}</b>
              <span>{current.Author || ""}</span>
            </span>
            <span class="tl-badge now">Сейчас</span>
            {#if youtubeSigned && !yandex && isYoutubeTrack(current)}
              {@const curLiked = likedSet.has(current.ID)}
              <button class={["tl-act", { liked: curLiked }]} type="button"
                disabled={busy} aria-label={curLiked ? "Убрать лайк" : "Поставить лайк"} aria-pressed={curLiked}
                data-tip={curLiked ? "Убрать лайк" : "Поставить лайк"}
                onclick={(event) => toggleLike(current, event)}>
                {@html icon("heart")}
              </button>
            {/if}
          </div>
        {/if}
        {#each next as track, index (track.ID + ":" + index)}
          {@const img = thumbnail(track)}
          {@const liked = isYoutubeTrack(track) && likedSet.has(track.ID)}
          {@const badge = index === 0 ? "Далее" : index < queued ? `+${index + 1}` : state.radio ? "похожее" : "дальше"}
          <div class="tl-node" class:upnext={index === 0}>
            <span class="tl-dot" aria-hidden="true"></span>
            <button class="tl-hit" type="button" disabled={busy || !track.ID}
              aria-label={`Включить «${track.Title || "…"}»`}
              onclick={() => play(track, index < queued ? index : null)}>
              <span class="tl-art">
                {#if img}<img src={img} alt="" loading="lazy">{:else}{@html icon("music")}{/if}
              </span>
              <span class="tl-meta">
                <b>{track.Title || "…"}</b>
                <span>{track.Author || ""}</span>
              </span>
            </button>
            <span class="tl-badge">{badge}</span>
            {#if youtubeSigned && isYoutubeTrack(track)}
              <button class={["tl-act", { liked }]} type="button" disabled={busy}
                aria-label={liked ? `Убрать лайк «${track.Title || "…"}»` : `Поставить лайк «${track.Title || "…"}»`}
                aria-pressed={liked} onclick={(event) => toggleLike(track, event)}>
                {@html icon("heart")}
              </button>
            {/if}
            {#if index < queued}
              <button class="tl-act" type="button" disabled={busy}
                aria-label={`Убрать из очереди «${track.Title || "…"}»`} onclick={() => remove(index)}>
                {@html icon("x")}
              </button>
            {/if}
          </div>
        {/each}
      </div>
    {/if}
    {#if playing && yandex}
      <p class="mq-empty">Очередью Яндекс Музыки управляет Алиса.</p>
    {:else if !playing && !next.length}
      <p class="mq-empty">{state ? "Очередь пуста — добавьте трек выше" : "Загружаю очередь…"}</p>
    {/if}
  </div>

  <div class="mq-shelf-block" aria-label="Недавно играло">
    <div class="mq-shelf-head">
      <span class="mq-shelf-title">Недавно играло</span>
      {#if allHistory.length > 4}
        <button type="button" class="mq-mini-btn" class:on={showHistFilter || Boolean(histFilter)}
          aria-label="Фильтр по истории" onclick={() => { showHistFilter = !showHistFilter; }}>
          {@html icon(showHistFilter ? "x" : "search")}
        </button>
      {/if}
    </div>
    {#if showHistFilter || histFilter}
      <input class="dj-input mq-hist-in" type="search" maxlength="80" placeholder="Фильтр по истории…" aria-label="Фильтр по истории" bind:value={histFilter}>
    {/if}
    {#if history.length}
      <div class="tl-rail history">
        {#each history as track (track.ID)}
          {@const img = thumbnail(track)}
          {@const liked = isYoutubeTrack(track) && likedSet.has(track.ID)}
          <div class="tl-node">
            <span class="tl-dot" aria-hidden="true"></span>
            <button type="button" class="tl-hit" disabled={busy || !track.ID}
              aria-label={`Включить «${track.Title || "…"}»`} onclick={() => play(track, null)}>
              <span class="tl-art">
                {#if img}<img src={img} alt="" loading="lazy">{:else}{@html icon("music")}{/if}
              </span>
              <span class="tl-meta">
                <b>{track.Title || "…"}</b>
                <span>{track.Author || ""}</span>
              </span>
            </button>
            {#if track.ID}
              <button type="button" class="tl-act" disabled={busy}
                aria-label={`Добавить в очередь «${track.Title || "…"}»`} data-tip="В очередь"
                onclick={() => queueHistory(track)}>
                {@html icon("plus")}
              </button>
            {/if}
            {#if youtubeSigned && isYoutubeTrack(track)}
              <button type="button" class={["tl-act", { liked }]} disabled={busy}
                aria-label={liked ? `Убрать лайк «${track.Title || "…"}»` : `Поставить лайк «${track.Title || "…"}»`}
                aria-pressed={liked} onclick={(event) => toggleLike(track, event)}>
                {@html icon("heart")}
              </button>
            {/if}
          </div>
        {/each}
      </div>
    {:else if state}
      <p class="mq-empty">{histFilter.trim() ? "Совпадений нет" : "Здесь появятся недавние треки"}</p>
    {/if}
  </div>
</div>
