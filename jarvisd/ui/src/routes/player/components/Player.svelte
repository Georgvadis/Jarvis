<script>
  import { onMount } from "svelte";
  import { page } from "$app/state";
  import { icon } from "#helpers/core.js";
  import { activity, refreshActivity } from "#state/activity.js";
  import { speaker } from "#state/panelState.js";
  import { musicData, youtubeLibrary } from "#state/player.js";
  import HomeAmbient from "../../components/HomeAmbient/HomeAmbient.svelte";
  import StudioDj from "../../studio/components/StudioDj.svelte";
  import PlayerQueue from "./PlayerQueue/PlayerQueue.svelte";
  import NowPlaying from "./NowPlaying/NowPlaying.svelte";
  import YouTubeSearch from "./YouTubeSearch/YouTubeSearch.svelte";
  import YouTubeLibrary from "./YouTubeLibrary/YouTubeLibrary.svelte";

  const VALID_TABS = new Set(["search", "library", "queue", "dj", "ambient"]);
  const TAB_META = {
    search: { label: "Поиск", ic: "search" },
    library: { label: "Медиатека", ic: "heart" },
    queue: { label: "Очередь", ic: "list" },
    dj: { label: "AI-DJ", ic: "disc" },
    ambient: { label: "Камин и радио", ic: "flame" },
  };
  const initialQ = page.url.searchParams.get("tab");
  const initialTab = initialQ && VALID_TABS.has(initialQ) ? initialQ : "";
  let tab = $state(initialTab);
  let lastTab = $state(initialTab || "queue");
  let visited = $state({
    search: initialTab === "search",
    library: initialTab === "library",
    queue: initialTab === "queue",
    dj: initialTab === "dj",
    ambient: initialTab === "ambient",
  });

  function syncUrl(next) {
    if (typeof window !== "undefined") {
      window.history.replaceState(window.history.state, "", next ? `/player?tab=${next}` : "/player");
    }
  }

  function switchTab(id) {
    const next = tab === id ? "" : id;
    if (next) {
      lastTab = next;
      visited[next] = true;
    }
    tab = next;
    syncUrl(next);
  }

  function closeWing() {
    if (!tab) return;
    tab = "";
    syncUrl("");
  }

  function onKeydown(event) {
    if (event.key === "Escape" && tab) {
      closeWing();
    }
  }

  let djLive = $derived(Boolean($activity.dj?.active));
  let ambLive = $derived(Boolean($activity.ambient?.active));
  let activeMeta = $derived(TAB_META[tab || lastTab]);

  onMount(() => {
    void musicData();
    void refreshActivity();
    if ($speaker?.youtube?.plugin && ($speaker?.youtube?.account?.signed_in || $speaker?.youtube?.set)) {
      void youtubeLibrary(false);
    }
  });
</script>

<svelte:window onkeydown={onKeydown} />

{#snippet satellites()}
  <button type="button" class="ov-sat-btn" class:on={tab === "search"} style="left:9%;top:35%" aria-label="Поиск" aria-pressed={tab === "search"} data-tip="Поиск" onclick={() => switchTab("search")}>
    {@html icon("search")}<span class="ov-sat-lbl">Поиск</span>
  </button>
  <button type="button" class="ov-sat-btn" class:on={tab === "library"} style="left:22%;top:12%" aria-label="Медиатека" aria-pressed={tab === "library"} data-tip="Медиатека" onclick={() => switchTab("library")}>
    {@html icon("heart")}<span class="ov-sat-lbl">Медиатека</span>
  </button>
  <button type="button" class="ov-sat-btn tip-bottom" class:on={tab === "queue"} style="left:50%;top:3%" aria-label="Очередь" aria-pressed={tab === "queue"} data-tip="Очередь" onclick={() => switchTab("queue")}>
    {@html icon("list")}<span class="ov-sat-lbl">Очередь</span>
  </button>
  <button type="button" class="ov-sat-btn" class:on={tab === "dj"} style="left:78%;top:12%" aria-label="AI-DJ" aria-pressed={tab === "dj"} data-tip="AI-DJ" onclick={() => switchTab("dj")}>
    {@html icon("disc")}<span class="ov-sat-lbl">AI-DJ</span>
    {#if djLive}<span class="ov-dot" aria-hidden="true"></span>{/if}
  </button>
  <button type="button" class="ov-sat-btn" class:on={tab === "ambient"} style="left:91%;top:35%" aria-label="Камин и радио" aria-pressed={tab === "ambient"} data-tip="Камин и радио" onclick={() => switchTab("ambient")}>
    {@html icon("flame")}<span class="ov-sat-lbl">Уют</span>
    {#if ambLive}<span class="ov-dot" aria-hidden="true"></span>{/if}
  </button>
{/snippet}

<div class="ov-layout" class:open={Boolean(tab)} class:wide={tab === "search" || tab === "library"}>
  <aside class="ov-turntable" aria-label="Сейчас играет">
    <NowPlaying {satellites} onOpenTab={switchTab} />
  </aside>

  <section class="ov-wing" class:open={Boolean(tab)} aria-hidden={!tab} aria-label={activeMeta?.label || "Раздел медиа"}>
    <header class="ov-wing-head">
      <div class="ov-wing-title">
        <span class="ov-wing-ic">{@html icon(activeMeta.ic)}</span>
        <h2>{activeMeta.label}</h2>
      </div>
      <button type="button" class="ov-wing-close" aria-label="Закрыть панель" data-tip="Закрыть (Esc)" onclick={closeWing}>
        {@html icon("x")}
      </button>
    </header>
    <div class="ov-wing-body thin-scroll">
      {#if visited.search}
        <div class="ov-pane" hidden={tab !== "search"}>
          <YouTubeSearch />
        </div>
      {/if}
      {#if visited.library}
        <div class="ov-pane" hidden={tab !== "library"}>
          <YouTubeLibrary />
        </div>
      {/if}
      {#if visited.queue}
        <div class="ov-pane" hidden={tab !== "queue"}>
          <div class="media-queue-stack" id="player-queue">
            <PlayerQueue />
          </div>
        </div>
      {/if}
      {#if visited.dj}
        <div class="ov-pane" hidden={tab !== "dj"}>
          <StudioDj />
        </div>
      {/if}
      {#if visited.ambient}
        <div class="ov-pane" hidden={tab !== "ambient"}>
          <HomeAmbient embedded={true} />
        </div>
      {/if}
    </div>
  </section>
</div>
