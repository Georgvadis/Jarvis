<script>
  import { onMount } from "svelte";
  import { api, icon, toast } from "#helpers/core.js";
  import { activity, refreshActivity } from "#state/activity.js";
  import { speaker } from "#state/panelState.js";
  import {
    artOf,
    clockStr,
    mountPlayback,
    mountVolume,
    music,
    musicAct,
    musicLink,
    setArt,
    setYoutubeLike,
    subscribeLikes,
  } from "#state/player.js";

  let { satellites = null, onOpenTab = null } = $props();

  let state = $state.raw(null);
  let cover = $state();
  let bars = $state();
  let time = $state();
  let seek = $state();
  let volume = $state();
  let level = $state(null);
  let pending = $state(false);
  let likedSet = $state.raw(new Set());
  let popOpen = $state(false);
  let popWrap = $state();
  let artRgb = $state("");
  let scrubPct = $state(null);
  let ringSvgEl = $state();
  let scrubbing = false;

  function onWinClick(event) {
    if (popOpen && popWrap && !popWrap.contains(event.target)) {
      popOpen = false;
    }
  }

  function onWinKeydown(event) {
    if (event.key === "Escape" && popOpen) {
      popOpen = false;
      event.stopPropagation();
    }
  }

  let track = $derived(state?.track || {});
  let active = $derived(!!(state?.playing || state?.paused));
  let yandex = $derived(state?.source === "yandex");
  let source = $derived(yandex ? "Яндекс Музыка" : "YouTube");
  let playback = $derived(active ? (state.loading ? "loading" : state.paused ? "paused" : "playing") : state?.loading ? "loading" : "idle");
  let title = $derived(active ? track.Title || "…" : playback === "loading" ? "Ищу и включаю…" : "Ничего не играет");
  let artist = $derived(active ? track.Author || source : "Выберите трек или скажите «Джарвис, включи музыку»");
  let kicker = $derived(
    active
      ? source + (state.loading ? " · переключаю…" : state.paused ? " · пауза" : "")
      : playback === "loading" ? "YouTube · загрузка" : "Тишина"
  );
  let djActive = $derived(Boolean($activity.dj?.active));
  let image = $derived(active ? artOf(track, true, state) : "");
  let fallback = $derived(active ? artOf(track, false, state) : "");
  let link = $derived(active ? musicLink(state) : "");
  let duration = $derived(state?.dur ? clockStr(state.dur) : "");
  let progressPct = $derived(
    scrubPct !== null
      ? scrubPct
      : active && state?.dur > 0
        ? Math.max(0, Math.min(1, Number(state.pos || 0) / Number(state.dur)))
        : 0,
  );
  let ringOffset = $derived(804.25 * (1 - progressPct));

  function hashArtRgb(seed) {
    const palettes = ["217 155 112", "130 168 214", "174 146 218", "134 196 160", "218 142 138"];
    let h = 0;
    const s = String(seed || "");
    for (let i = 0; i < s.length; i++) h = (h * 31 + s.charCodeAt(i)) >>> 0;
    return palettes[h % palettes.length];
  }

  $effect(() => {
    const url = active ? image : "";
    if (!url) { artRgb = ""; return; }
    let cancelled = false;
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => {
      if (cancelled) return;
      try {
        const c = document.createElement("canvas");
        c.width = 16; c.height = 16;
        const ctx = c.getContext("2d");
        ctx.drawImage(img, 0, 0, 16, 16);
        const data = ctx.getImageData(0, 0, 16, 16).data;
        let r = 0, g = 0, b = 0, n = 0;
        for (let i = 0; i < data.length; i += 4) {
          const lum = 0.2126 * data[i] + 0.7152 * data[i + 1] + 0.0722 * data[i + 2];
          if (lum > 35 && lum < 235) { r += data[i]; g += data[i + 1]; b += data[i + 2]; n++; }
        }
        if (n > 0) {
          artRgb = `${Math.round(r / n)} ${Math.round(g / n)} ${Math.round(b / n)}`;
          return;
        }
      } catch { /* CORS blocked — fallback below */ }
      artRgb = hashArtRgb(title);
    };
    img.onerror = () => { if (!cancelled) artRgb = hashArtRgb(title); };
    img.src = url;
    return () => { cancelled = true; };
  });

  function ratioFromPointer(e) {
    if (!ringSvgEl) return 0;
    const rect = ringSvgEl.getBoundingClientRect();
    const dx = e.clientX - (rect.left + rect.width * 0.5);
    const dy = e.clientY - (rect.top + rect.height * 0.5);
    let ang = Math.atan2(dy, dx) + Math.PI * 0.5;
    if (ang < 0) ang += Math.PI * 2;
    return Math.max(0, Math.min(1, ang / (Math.PI * 2)));
  }

  function startRimScrub(e) {
    if (!active || !state?.dur) return;
    e.preventDefault();
    scrubbing = true;
    e.currentTarget.setPointerCapture?.(e.pointerId);
    scrubPct = ratioFromPointer(e);
  }

  function moveRimScrub(e) {
    if (!scrubbing) return;
    scrubPct = ratioFromPointer(e);
  }

  function endRimScrub(e) {
    if (!scrubbing) return;
    scrubbing = false;
    const ratio = ratioFromPointer(e);
    scrubPct = null;
    if (state?.dur > 0) {
      void music({ action: "seek", sec: Math.round(ratio * state.dur) });
    }
  }
  let youtubeSigned = $derived(
    Boolean($speaker?.youtube?.plugin && ($speaker?.youtube?.account?.signed_in || $speaker?.youtube?.set)),
  );
  let hasPc = $derived(Boolean($speaker?.settings?.pc_agent_url?.trim()));
  let musicSleepS = $derived(Number($activity.dj?.music_sleep_s || 0));
  let isLiked = $derived(
    Boolean(!yandex && active && track?.ID && (likedSet.has(track.ID) || state?.liked)),
  );

  onMount(() => {
    const releasePlayback = mountPlayback(seek, time, bars, (snapshot) => { state = snapshot; });
    const releaseVolume = mountVolume(volume, (value) => { level = value; });
    const releaseLikes = subscribeLikes((ids) => { likedSet = new Set(ids); });
    void refreshActivity();
    return () => {
      releasePlayback();
      releaseVolume();
      releaseLikes();
    };
  });

  $effect(() => {
    if (cover) setArt(cover, image, fallback);
  });

  async function control(event, action) {
    if (pending) return;
    pending = true;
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
      pending = false;
    }
  }

  async function toggleLike(event) {
    if (pending || !track?.ID || !youtubeSigned) return;
    pending = true;
    try {
      await setYoutubeLike(track.ID, !isLiked, track, event.currentTarget);
    } finally {
      pending = false;
    }
  }

  async function saveTrackToNotes() {
    if (pending || !active) return;
    pending = true;
    try {
      const lines = [`Трек: ${title}`, `Исполнитель: ${artist}`, `Источник: ${source}`];
      if (link) lines.push(`Ссылка: ${link}`);
      await api("POST", "/api/notes/save", {
        title: `${title} — ${artist}`,
        content: lines.join("\n"),
        tags: ["музыка"],
        folder: "Музыка",
      });
      toast("Трек сохранён в CyberNotes");
    } catch (e) {
      toast(e.message, true);
    } finally {
      pending = false;
    }
  }

  async function openTrackOnPc() {
    if (pending || !link) return;
    pending = true;
    try {
      await api("POST", "/api/pc/open-url", { url: link });
      toast("Трек открыт на ПК");
    } catch (e) {
      toast(e.message, true);
    } finally {
      pending = false;
    }
  }

  async function toggleSleep() {
    if (pending) return;
    pending = true;
    const nextMins = musicSleepS > 0 ? 0 : 30;
    try {
      await api("POST", "/api/music/sleep", { minutes: nextMins });
      await refreshActivity();
      toast(nextMins ? "Плавный сон музыки: 30 мин" : "Таймер сна отменён");
    } catch (e) {
      toast(e.message, true);
    } finally {
      pending = false;
    }
  }
</script>

<svelte:window onclick={onWinClick} onkeydown={onWinKeydown} />

<section class="ov-player" id="plh" data-state={playback} style={artRgb ? `--art-rgb: ${artRgb};` : ""} aria-labelledby="pl-title">
  <div class="ov-art-aura" class:active={active} aria-hidden="true"></div>
  <div class="ov-orbit-zone">
    <svg class="ov-orbit-arc" viewBox="0 0 440 312" aria-hidden="true">
      <path d="M 48 118 A 192 172 0 0 1 392 118" />
    </svg>

    <div class="ov-stage-ring">
      <svg class="ov-ring-svg" bind:this={ringSvgEl} viewBox="0 0 268 268" aria-hidden="true">
        <circle class="ov-ring-track" cx="134" cy="134" r="128" />
        <circle
          class="ov-ring-fill"
          cx="134"
          cy="134"
          r="128"
          stroke-dasharray="804.25"
          stroke-dashoffset={ringOffset}
          style:opacity={active ? 1 : 0}
        />
        {#if active && state?.dur > 0}
          <circle
            class="ov-rim-scrub"
            role="slider"
            tabindex="0"
            aria-label="Перемотка по ободу"
            aria-valuemin={0}
            aria-valuemax={Math.round(state.dur)}
            aria-valuenow={Math.round(progressPct * state.dur)}
            cx="134"
            cy="134"
            r="128"
            onpointerdown={startRimScrub}
            onpointermove={moveRimScrub}
            onpointerup={endRimScrub}
            onpointercancel={endRimScrub}
          />
        {/if}
      </svg>

      <button
        type="button"
        class="ov-vinyl-hit"
        id="pl-toggle"
        disabled={!active || pending}
        aria-label={playback === "playing" ? "Пауза" : "Продолжить"}
        onclick={(event) => control(event, "toggle")}
      >
        <div class="ov-vinyl" class:playing={playback === "playing"}>
          <div class="ov-gloss" aria-hidden="true"></div>
          <div class="ov-label">
            {@html icon("music")}
            <img bind:this={cover} alt="">
            <div class="ov-hole" aria-hidden="true"></div>
          </div>
        </div>
        {#if active}
          <span class="ov-vinyl-overlay" aria-hidden="true">
            <span class="ov-vinyl-overlay-badge">
              {@html icon(playback === "playing" ? "pause" : "play", "solid")}
            </span>
          </span>
        {/if}
      </button>
    </div>

    {@render satellites?.()}
  </div>

  <div class="ov-meta">
    <div class="ov-kicker">
      <span class="np-eq" bind:this={bars} aria-hidden="true"><i></i><i></i><i></i></span>
      <span>{kicker}</span>
    </div>
    <h2 class="ov-title" id="pl-title" {title}>{title}</h2>
    <div class="ov-artist" title={artist}>{artist}</div>
    {#if playback === "idle" && onOpenTab}
      <div class="ov-idle-actions" role="group" aria-label="Быстрый запуск">
        <button type="button" class="ov-idle-btn" onclick={() => onOpenTab("search")}>
          {@html icon("search")}<span>Поиск треков</span>
        </button>
        <button type="button" class="ov-idle-btn" onclick={() => onOpenTab("dj")}>
          {@html icon("disc")}<span>AI-DJ Волна</span>
        </button>
        <button type="button" class="ov-idle-btn" onclick={() => onOpenTab("ambient")}>
          {@html icon("flame")}<span>Камин и радио</span>
        </button>
      </div>
    {/if}
  </div>

  <div class="ov-seek-row" class:idle={!active} aria-hidden={!active}>
    <span class="roll" id="pl-cur" bind:this={time}></span>
    <div class="progress" bind:this={seek}></div>
    <span>{duration}</span>
  </div>

  <div class="ov-capsule">
    {#if active}
      <button class="ov-cap-btn" id="pl-prev" type="button" disabled={pending || (!yandex && (state?.history?.length || 0) < 2)}
        aria-label="Предыдущий" data-tip="Предыдущий" onclick={(event) => control(event, "prev")}>{@html icon("prev", "solid")}</button>
      <button class="ov-cap-btn" id="pl-next" type="button" disabled={pending || (!yandex && !djActive && !state?.next?.length)}
        aria-label="Следующий" data-tip="Следующий" onclick={(event) => control(event, "next")}>{@html icon("skip", "solid")}</button>
      <span class="ov-cap-sep" aria-hidden="true"></span>
    {/if}

    <div class="ov-vol" class:hidden={level === null} id="np-vol" title="Громкость колонки">
      {@html icon("speaker")}<div bind:this={volume}></div><b class="vol-big" id="vol-big" data-v={level ?? undefined}>{level ?? "–"}</b>
    </div>

    <div class="ov-pop-anchor" bind:this={popWrap}>
      <button
        type="button"
        class="ov-cap-btn"
        class:on={popOpen}
        aria-label="Ещё"
        aria-expanded={popOpen}
        aria-haspopup="menu"
        onclick={() => { popOpen = !popOpen; }}
      >
        <svg class="ic" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <circle cx="5" cy="12" r="1.8" />
          <circle cx="12" cy="12" r="1.8" />
          <circle cx="19" cy="12" r="1.8" />
        </svg>
      </button>

      <div class="ov-popover" class:open={popOpen} role="menu" aria-label="Дополнительные действия">
        {#if !yandex}
          <button class="ov-pop-item" class:on={!!state?.radio} id="pl-radio" type="button" role="menuitem" disabled={pending}
            onclick={(event) => { popOpen = false; void control(event, "radio"); }}>
            <span class="ov-pop-l">{@html icon("radio")}<span>Радио</span></span>
            <span class="ov-pop-state">{state?.radio ? "вкл" : ""}</span>
          </button>
          {#if active && track?.ID}
            <button class="ov-pop-item" class:on={isLiked} id="pl-like" type="button" role="menuitem"
              disabled={pending || !youtubeSigned}
              title={!youtubeSigned ? "Войдите в аккаунт YouTube в настройках" : undefined}
              onclick={(event) => { popOpen = false; void toggleLike(event); }}>
              <span class="ov-pop-l">{@html icon("heart")}<span>Лайк</span></span>
              <span class="ov-pop-state">{isLiked ? "в лайках" : ""}</span>
            </button>
          {/if}
          {#if active}
            <button class="ov-pop-item" class:on={!!state?.repeat} id="pl-repeat" type="button" role="menuitem" disabled={pending}
              onclick={(event) => { popOpen = false; void control(event, "repeat"); }}>
              <span class="ov-pop-l">{@html icon("repeat")}<span>Повтор трека</span></span>
              <span class="ov-pop-state">{state?.repeat ? "вкл" : ""}</span>
            </button>
          {/if}
        {/if}
        {#if active}
          <button class="ov-pop-item" class:on={musicSleepS > 0} type="button" role="menuitem" disabled={pending}
            onclick={() => { popOpen = false; void toggleSleep(); }}>
            <span class="ov-pop-l">{@html icon("moon")}<span>Сон музыки · 30м</span></span>
            <span class="ov-pop-state">{musicSleepS > 0 ? `${Math.ceil(musicSleepS / 60)}м` : ""}</span>
          </button>
          <button class="ov-pop-item" type="button" role="menuitem" disabled={pending}
            onclick={() => { popOpen = false; void saveTrackToNotes(); }}>
            <span class="ov-pop-l">{@html icon("note")}<span>В CyberNotes</span></span>
          </button>
        {/if}
        {#if link}
          <button class="ov-pop-item" type="button" role="menuitem" disabled={pending}
            onclick={(event) => { popOpen = false; void control(event, "copy"); }}>
            <span class="ov-pop-l">{@html icon("link")}<span>Скопировать ссылку</span></span>
          </button>
          {#if hasPc}
            <button class="ov-pop-item" type="button" role="menuitem" disabled={pending}
              onclick={() => { popOpen = false; void openTrackOnPc(); }}>
              <span class="ov-pop-l">{@html icon("monitor")}<span>Открыть на ПК</span></span>
            </button>
          {/if}
          <a class="ov-pop-item" href={link} target="_blank" rel="noopener" role="menuitem"
            onclick={() => { popOpen = false; }}>
            <span class="ov-pop-l">{@html icon("ext")}<span>Открыть в браузере</span></span>
          </a>
        {/if}
        {#if active}
          <button class="ov-pop-item" type="button" role="menuitem" disabled={pending}
            onclick={(event) => { popOpen = false; void control(event, "stop"); }}>
            <span class="ov-pop-l">{@html icon("stop", "solid")}<span>Выключить</span></span>
          </button>
        {/if}
      </div>
    </div>
  </div>
</section>
