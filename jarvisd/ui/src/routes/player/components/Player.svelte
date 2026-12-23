<script>
  import { onMount } from "svelte";
  import { goto } from "$app/navigation";
  import { page } from "$app/state";
  import { icon } from "#helpers/core.js";
  import { activity, refreshActivity } from "#state/activity.js";
  import { musicData } from "#state/player.js";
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
  let tab = $state("");

  $effect(() => {
    const q = page.url.searchParams.get("tab");
    if (q && VALID_TABS.has(q)) tab = q;
    else if (!q) tab = "";
  });

  function switchTab(id) {
    const next = tab === id ? "" : id;
    tab = next;
    void goto(next ? `/player?tab=${next}` : "/player", { replaceState: true, keepFocus: true, noScroll: true });
  }

  function closeWing() {
    if (!tab) return;
    tab = "";
    void goto("/player", { replaceState: true, keepFocus: true, noScroll: true });
  }

  function onKeydown(event) {
    if (event.key === "Escape" && tab) {
      closeWing();
    }
  }

  let djLive = $derived(Boolean($activity.dj?.active));
  let ambLive = $derived(Boolean($activity.ambient?.active));
  let activeMeta = $derived(tab ? TAB_META[tab] : null);

  onMount(() => {
    void musicData();
    void refreshActivity();
  });
</script>

<svelte:window onkeydown={onKeydown} />

{#snippet satellites()}
  <button type="button" class="ov-sat-btn" class:on={tab === "search"} style="left:12.7%;top:34.6%" aria-label="Поиск" aria-pressed={tab === "search"} data-tip="Поиск" onclick={() => switchTab("search")}>
    {@html icon("search")}
  </button>
  <button type="button" class="ov-sat-btn" class:on={tab === "library"} style="left:28.2%;top:14.0%" aria-label="Медиатека" aria-pressed={tab === "library"} data-tip="Медиатека" onclick={() => switchTab("library")}>
    {@html icon("heart")}
  </button>
  <button type="button" class="ov-sat-btn" class:on={tab === "queue"} style="left:50.0%;top:6.4%" aria-label="Очередь" aria-pressed={tab === "queue"} data-tip="Очередь" onclick={() => switchTab("queue")}>
    {@html icon("list")}
  </button>
  <button type="button" class="ov-sat-btn" class:on={tab === "dj"} style="left:71.8%;top:14.0%" aria-label="AI-DJ" aria-pressed={tab === "dj"} data-tip="AI-DJ" onclick={() => switchTab("dj")}>
    {@html icon("disc")}
    {#if djLive}<span class="ov-dot" aria-hidden="true"></span>{/if}
  </button>
  <button type="button" class="ov-sat-btn" class:on={tab === "ambient"} style="left:87.3%;top:34.6%" aria-label="Камин и радио" aria-pressed={tab === "ambient"} data-tip="Камин и радио" onclick={() => switchTab("ambient")}>
    {@html icon("flame")}
    {#if ambLive}<span class="ov-dot" aria-hidden="true"></span>{/if}
  </button>
{/snippet}

<div class="ov-layout" class:open={Boolean(tab)}>
  <aside class="ov-turntable" aria-label="Сейчас играет">
    <NowPlaying {satellites} />
  </aside>

  <section class="ov-wing" class:open={Boolean(tab)} aria-hidden={!tab} aria-label={activeMeta?.label || "Раздел медиа"}>
    {#if activeMeta}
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
        {#if tab === "search"}
          <YouTubeSearch />
        {:else if tab === "library"}
          <YouTubeLibrary />
        {:else if tab === "queue"}
          <div class="media-queue-stack" id="player-queue">
            <PlayerQueue />
          </div>
        {:else if tab === "dj"}
          <StudioDj />
        {:else if tab === "ambient"}
          <HomeAmbient />
        {/if}
      </div>
    {/if}
  </section>
</div>
