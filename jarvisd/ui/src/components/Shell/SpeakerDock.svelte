<script>
  import { onMount } from "svelte";
  import { api, icon, toast } from "#helpers/core.js";
  import { activity, refreshActivity, runActivityNext, stopActivityItem } from "#state/activity.js";
  import { artOf, musicAct, musicData, mountVolume, setArt, setVolume, subscribeMusic } from "#state/player.js";

  let { orb, liveItems = [], autoHide = false, activeProfileName = "Jarvis" } = $props();

  let state = $state.raw(null);
  let cover = $state();
  let volEl = $state();
  let volume = $state(null);
  let lastNonZero = 35;
  let pending = $state("");
  let talkBusy = $state(false);
  let hovered = $state(false);
  let focused = $state(false);
  let leaveTimer = null;

  function onDockEnter() {
    if (leaveTimer) { clearTimeout(leaveTimer); leaveTimer = null; }
    hovered = true;
  }

  function onDockLeave() {
    if (leaveTimer) clearTimeout(leaveTimer);
    leaveTimer = setTimeout(() => { hovered = false; leaveTimer = null; }, 220);
  }

  let track = $derived(state?.track || {});
  let active = $derived(!!(state?.playing || state?.paused));
  let yandex = $derived(state?.source === "yandex");
  let source = $derived(yandex ? "Яндекс Музыка" : "YouTube");
  let playing = $derived(Boolean(state?.playing && !state?.paused));
  let image = $derived(active ? artOf(track, false, state) : "");
  let isTalking = $derived(orb.state === "listening" || orb.state === "thinking" || orb.state === "speaking");
  let djActive = $derived(Boolean($activity.dj?.active));
  let topActivity = $derived(!active && liveItems.length ? liveItems[0] : null);
  let progressPct = $derived(active && state?.dur > 0 ? Math.min(100, Math.max(0, ((state.pos || 0) / state.dur) * 100)) : 0);
  let revealed = $derived(!autoHide || active || Boolean(topActivity) || isTalking || hovered || focused);

  onMount(() => {
    const offMusic = subscribeMusic((snap) => { state = snap; });
    const offVol = volEl
      ? mountVolume(volEl, (lvl) => {
          volume = lvl;
          if (lvl > 0) lastNonZero = lvl;
        })
      : () => {};
    void musicData();
    return () => {
      offMusic();
      offVol();
      if (leaveTimer) clearTimeout(leaveTimer);
    };
  });

  $effect(() => {
    if (cover) setArt(cover, image, image);
  });

  async function control(event, action) {
    if (pending) return;
    pending = action;
    try {
      if (action === "next" && djActive && !yandex && !state?.next?.length) {
        if (state) state = { ...state, loading: true, pos: 0 };
        await api("POST", "/api/dj/next", {});
        void refreshActivity();
      } else {
        await musicAct(action, event.currentTarget, { disableControl: false });
      }
    } catch (error) {
      toast(error.message, true);
    } finally {
      pending = "";
    }
  }

  function toggleMute() {
    if (volume === null) return;
    setVolume(volume === 0 ? lastNonZero : 0);
  }

  async function toggleTalk() {
    if (talkBusy) return;
    talkBusy = true;
    const talkingNow = isTalking;
    try {
      await api("POST", talkingNow ? "/api/stop" : "/api/talk");
      if (!talkingNow) toast("Слушаю…");
    } catch (error) {
      toast(error.message, true);
    } finally {
      talkBusy = false;
    }
  }
</script>

<div
  class="dock-wrap"
  class:autohide={autoHide}
  class:revealed={revealed}
  role="region"
  aria-label="Нижняя панель колонки"
  onpointerenter={onDockEnter}
  onpointerleave={onDockLeave}
  onfocusin={() => { focused = true; }}
  onfocusout={(e) => { if (!e.currentTarget.contains(e.relatedTarget)) focused = false; }}
>
{#if autoHide}
  <button
    type="button"
    class="dock-peek-handle dock-mini-pill glass-island"
    class:live={isTalking || playing}
    aria-label="Раскрыть панель колонки"
    onclick={() => { hovered = true; }}
  >
    <span class="dock-mini-dot" class:live={isTalking || playing} aria-hidden="true"></span>
    <span class="dock-mini-name">{playing && track.Title ? track.Title : topActivity ? topActivity.title : activeProfileName}</span>
    <span class="dock-mini-wave" class:active={isTalking || playing} aria-hidden="true"><i></i><i></i><i></i></span>
    {#if volume !== null}
      <span class="dock-mini-vol tabular-nums">{volume}%</span>
    {/if}
  </button>
{/if}
<footer class="dock glass-island" class:talking={isTalking} aria-label="Панель колонки">
  {#if active && progressPct > 0}
    <div class="dock-progress" aria-hidden="true">
      <span style:width={`${progressPct.toFixed(2)}%`}></span>
    </div>
  {/if}
  {#if active}
    <a class="dock-track" href="/player">
      <div class="dock-art">
        {@html icon("music")}
        <img bind:this={cover} alt="" />
      </div>
      <div class="dock-info">
        <b title={track.Title || "…"}>{track.Title || "…"}</b>
        <small>
          {#if state?.loading}
            Переключаю…
          {:else}
            {track.Author ? `${track.Author} · ${source}` : source}{state?.paused ? " · пауза" : ""}
          {/if}
        </small>
      </div>
    </a>

    <div class="dock-ctl">
      <button type="button" class="ib" aria-label="Предыдущий"
        disabled={pending === "prev" || (!yandex && (state?.history?.length || 0) < 2)}
        onclick={(e) => control(e, "prev")}>
        {@html icon("prev", "solid")}
      </button>
      <button type="button" class="dock-play" aria-label={playing ? "Пауза" : "Продолжить"}
        disabled={pending === "toggle"}
        onclick={(e) => control(e, "toggle")}>
        {@html icon(playing ? "pause" : "play", "solid")}
      </button>
      <button type="button" class="ib" aria-label="Следующий"
        disabled={pending === "next" || (!yandex && !djActive && !state?.next?.length)}
        onclick={(e) => control(e, "next")}>
        {@html icon("skip", "solid")}
      </button>
    </div>
  {:else if topActivity}
    <a class="dock-track" href={topActivity.href}>
      <div class="dock-art">
        {@html icon(topActivity.id === "ambient" ? "flame" : "layers")}
      </div>
      <div class="dock-info">
        <b>{topActivity.title}</b>
        {#if topActivity.subtitle}<small>{topActivity.subtitle}</small>{/if}
      </div>
    </a>

    <div class="dock-ctl">
      {#if topActivity.canNext}
        <button type="button" class="ib" aria-label={topActivity.nextLabel || "Далее"}
          onclick={() => void runActivityNext(topActivity)}>
          {@html icon("skip")}
        </button>
      {/if}
      <button type="button" class="ib danger" aria-label="Остановить"
        onclick={() => void stopActivityItem(topActivity)}>
        {@html icon("stop", "solid")}
      </button>
    </div>
  {:else}
    <a class="dock-track" href="/">
      <div class="dock-art">
        {@html icon(isTalking ? "mic" : "sparkles")}
      </div>
      <div class="dock-info">
        <b>{isTalking ? activeProfileName : `${activeProfileName} · Готов`}</b>
        <small>{orb.text || "Нажмите «Слушать» или позовите по имени"}</small>
      </div>
    </a>
  {/if}

  <div class="dock-vol" aria-label="Громкость колонки">
    <button type="button" class="ib" disabled={volume === null} aria-label={volume === 0 ? "Включить звук" : "Выключить звук"} onclick={toggleMute}>
      {@html icon(volume === 0 ? "mute" : "voice")}
    </button>
    <div class="dock-slider" bind:this={volEl}></div>
    <span class="dock-vol-num">{volume !== null ? `${volume}%` : "–"}</span>
  </div>

  {#if autoHide}
    <button
      type="button"
      class="ib dock-prompt-btn"
      title="Написать (/)"
      aria-label="Написать ассистенту"
      onclick={() => { window.dispatchEvent(new CustomEvent("jarvis:open-prompt")); }}
    >
      {@html icon("send")}
    </button>
  {/if}

  <button type="button" class="dock-talk" class:live={isTalking} disabled={talkBusy} onclick={toggleTalk}>
    {@html icon(isTalking ? "stop" : "mic", isTalking ? "solid" : "")}
    <span>{isTalking ? "Стоп" : "Слушать"}</span>
  </button>
</footer>
</div>
