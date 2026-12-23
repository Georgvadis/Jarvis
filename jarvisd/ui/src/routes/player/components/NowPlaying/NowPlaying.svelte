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
    musicAct,
    musicLink,
    setArt,
    setYoutubeLike,
    subscribeLikes,
  } from "#state/player.js";

  let state = $state.raw(null);
  let cover = $state();
  let bars = $state();
  let time = $state();
  let seek = $state();
  let volume = $state();
  let level = $state(null);
  let pending = $state(false);
  let likedSet = $state.raw(new Set());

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
    active && state?.dur > 0
      ? Math.max(0, Math.min(1, Number(state.pos || 0) / Number(state.dur)))
      : 0,
  );
  let ringOffset = $derived(804.25 * (1 - progressPct));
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

<section class="ov-player" id="plh" data-state={playback} aria-labelledby="pl-title">
  <div class="ov-stage-ring">
    <svg class="ov-ring-svg" viewBox="0 0 268 268" aria-hidden="true">
      <circle class="ov-ring-track" cx="134" cy="134" r="128" />
      <circle
        class="ov-ring-fill"
        cx="134"
        cy="134"
        r="128"
        stroke-dasharray="804.25"
        stroke-dashoffset={ringOffset}
      />
    </svg>

    <div class="ov-vinyl" class:playing={playback === "playing"}>
      <div class="ov-gloss" aria-hidden="true"></div>
      <div class="ov-label">
        {@html icon("music")}
        <img bind:this={cover} alt="">
        <div class="ov-hole" aria-hidden="true"></div>
      </div>
    </div>
  </div>

  <div class="ov-meta">
    <div class="ov-kicker">
      <span class="np-eq" bind:this={bars} aria-hidden="true"><i></i><i></i><i></i></span>
      <span>{kicker}</span>
    </div>
    <h2 class="ov-title" id="pl-title" {title}>{title}</h2>
    <div class="ov-artist" title={artist}>{artist}</div>
    {#if active}
      <div class="ov-chips">
        <span class="chip">{yandex ? "через Алису" : "через Джарвиса"}</span>
        {#if state.album}<span class="chip">Альбом «{state.album}»</span>{/if}
        {#if !yandex && state.wave}<span class="chip">{state.wave}</span>{/if}
        {#if !yandex && state.radio}<span class="chip">радио</span>{/if}
        {#if !yandex && state.repeat}<span class="chip">повтор</span>{/if}
      </div>
    {/if}
  </div>

  <div class="ov-seek-row" aria-hidden={!active}>
    <span class="roll" id="pl-cur" bind:this={time}></span>
    <div class="progress" bind:this={seek}></div>
    <span>{duration}</span>
  </div>

  <div class="ov-transport">
    <button class="cbtn" type="button" disabled={!active || pending} data-tip="Выключить" aria-label="Выключить"
      onclick={(event) => control(event, "stop")}>{@html icon("stop", "solid")}</button>
    <button class="cbtn" id="pl-prev" type="button" disabled={!active || pending || (!yandex && (state?.history?.length || 0) < 2)}
      aria-label="Предыдущий" onclick={(event) => control(event, "prev")}>{@html icon("prev", "solid")}</button>
    <button class="cbtn big" id="pl-toggle" type="button" disabled={!active || pending}
      aria-label={playback === "playing" ? "Пауза" : "Продолжить"}
      onclick={(event) => control(event, "toggle")}>{@html icon(playback === "playing" ? "pause" : "play", "solid")}</button>
    <button class="cbtn" id="pl-next" type="button" disabled={!active || pending || (!yandex && !djActive && !state?.next?.length)}
      aria-label="Следующий" onclick={(event) => control(event, "next")}>{@html icon("skip", "solid")}</button>
    <button class="cbtn" class:on={!yandex && !!state?.repeat} id="pl-repeat" type="button"
      disabled={!active || pending || yandex}
      data-tip={yandex ? "Повтор доступен для YouTube" : state?.repeat ? "Повтор включён: этот трек по кругу" : "Повторять этот трек"}
      aria-label="Повтор" aria-pressed={!yandex && !!state?.repeat}
      onclick={(event) => control(event, "repeat")}>{@html icon("repeat")}</button>
  </div>

  <div class="ov-util">
    <div class="ov-util-btns">
      {#if !yandex}
        <button class="cbtn" class:on={!!state?.radio} id="pl-radio" type="button" disabled={pending}
          data-tip="Радио: когда очередь кончится, играть похожее" aria-label="Радио" aria-pressed={!!state?.radio}
          onclick={(event) => control(event, "radio")}>{@html icon("radio")}</button>
        {#if active && track?.ID}
          <button class="cbtn" class:liked={isLiked} id="pl-like" type="button"
            disabled={pending || !youtubeSigned}
            data-tip={!youtubeSigned ? "Войдите в аккаунт YouTube в настройках" : isLiked ? "Убрать лайк" : "Поставить лайк"}
            aria-label={isLiked ? "Убрать лайк" : "Поставить лайк"} aria-pressed={isLiked}
            onclick={toggleLike}>{@html icon("heart")}</button>
        {/if}
      {/if}
      {#if active}
        <button class="cbtn" class:on={musicSleepS > 0} type="button" disabled={pending}
          data-tip={musicSleepS > 0 ? `Сон музыки: ${Math.ceil(musicSleepS / 60)}м (выкл)` : "Таймер сна с затуханием (30м)"}
          aria-label="Таймер сна музыки" aria-pressed={musicSleepS > 0}
          onclick={toggleSleep}>{@html icon("moon")}</button>
        <button class="cbtn" type="button" disabled={pending} data-tip="Сохранить трек в CyberNotes" aria-label="Сохранить трек в CyberNotes"
          onclick={saveTrackToNotes}>{@html icon("note")}</button>
      {/if}
      {#if link}
        <button class="cbtn" type="button" disabled={pending} data-tip="Скопировать ссылку" aria-label="Скопировать ссылку"
          onclick={(event) => control(event, "copy")}>{@html icon("link")}</button>
        {#if hasPc}
          <button class="cbtn" type="button" disabled={pending} data-tip="Открыть трек на ПК" aria-label="Открыть трек на ПК"
            onclick={openTrackOnPc}>{@html icon("monitor")}</button>
        {/if}
        <a class="cbtn" href={link} target="_blank" rel="noopener" aria-label="Открыть в браузере"
          data-tip={yandex ? "Открыть в Яндекс Музыке" : "Открыть на YouTube"}>{@html icon("ext")}</a>
      {/if}
    </div>
    <div class="ov-vol" class:hidden={level === null} id="np-vol" title="Громкость колонки">
      {@html icon("speaker")}<div bind:this={volume}></div><b class="vol-big" id="vol-big" data-v={level ?? undefined}>{level ?? "–"}</b>
    </div>
  </div>
</section>
