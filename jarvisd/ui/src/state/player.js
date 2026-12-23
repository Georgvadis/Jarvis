// Плеер: карточка на главной и отдельная страница.
import { Motion, act, api, copyText, jelly, toast } from "#helpers/core.js";
import { S } from "./panelState.js";

let M = null;
let mAt = 0;
const musicListeners = new Set();
let likedIds = new Set();
const likeListeners = new Set();
let musicReadPending = false;
let musicWrites = 0;
let musicRevision = 0;
let bufferingTimer = 0;
export const clockStr = (s) => { s = Math.max(0, Math.floor(s || 0)); return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`; };
const mPlaying = () => !!M?.playing && !M.paused;
const hash = (n) => { const s = Math.sin(n * 127.1) * 43758.5453; return s - Math.floor(s); };
const noise = (x) => { const i = Math.floor(x), f = x - i, u = f * f * (3 - 2 * f); return hash(i) * (1 - u) + hash(i + 1) * u; };

function notifyLikes(change = null) {
  for (const listener of likeListeners) listener(likedIds, change);
}

export function subscribeLikes(listener) {
  listener(likedIds, null);
  likeListeners.add(listener);
  return () => likeListeners.delete(listener);
}

export function isTrackLiked(id) {
  return Boolean(id && likedIds.has(id));
}

export function syncLikedIds(ids) {
  if (!Array.isArray(ids)) return;
  const next = new Set(ids.filter(Boolean));
  let changed = next.size !== likedIds.size;
  if (!changed) {
    for (const id of next) {
      if (!likedIds.has(id)) { changed = true; break; }
    }
  }
  if (!changed) return;
  likedIds = next;
  notifyLikes(null);
}

function renderMusic() {
  for (const listener of musicListeners) listener(M);
}

function acceptMusic(state) {
  M = state;
  mAt = Date.now();
  clearTimeout(bufferingTimer);
  bufferingTimer = 0;
  if (state?.playing && state?.loading && musicListeners.size > 0 && !document.hidden) {
    bufferingTimer = setTimeout(() => { bufferingTimer = 0; void musicData(); }, 400);
  }
  if (Array.isArray(state?.liked_ids)) {
    const next = new Set(state.liked_ids.filter(Boolean));
    if (state?.track?.ID && typeof state.liked === "boolean") {
      if (state.liked) next.add(state.track.ID);
      else next.delete(state.track.ID);
    }
    likedIds = next;
    notifyLikes(null);
  } else if (state?.track?.ID && typeof state.liked === "boolean") {
    const has = likedIds.has(state.track.ID);
    if (has !== state.liked) {
      if (state.liked) likedIds.add(state.track.ID);
      else likedIds.delete(state.track.ID);
      notifyLikes(null);
    }
  }
  renderMusic();
}

export function subscribeMusic(listener) {
  listener(M);
  musicListeners.add(listener);
  return () => {
    musicListeners.delete(listener);
    if (musicListeners.size === 0) {
      clearTimeout(bufferingTimer);
      bufferingTimer = 0;
    }
  };
}

export async function musicData() {
  if (musicReadPending || musicWrites) return;
  musicReadPending = true;
  const revision = musicRevision;
  try {
    const state = await api("GET", "/api/music");
    if (revision === musicRevision) acceptMusic(state);
  } catch {
    // Следующий опрос повторит запрос.
  } finally {
    musicReadPending = false;
  }
}

// обложка: YouTube — крупная (если есть), иначе средняя; Яндекс Музыка — как пришла
export function setArt(img, art, fallback) {
  if (img.dataset.src === art) return;
  img.dataset.src = art; img.classList.remove("ok");
  if (!art) { img.removeAttribute("src"); return; }
  const canFallback = () => fallback && fallback !== art && img.getAttribute("src") === art;
  img.onload = () => {
    if (img.naturalWidth <= 120 && canFallback()) { img.src = fallback; return; }
    img.classList.add("ok");
  };
  img.onerror = () => { if (canFallback()) img.src = fallback; };
  img.src = art;
}

// управление музыкой — общее для главной и страницы «Плеер»
export function musicAct(a, b, { disableControl = true } = {}) {
  if (!M) return;
  if (b) { b.classList.remove("k-prev", "k-next", "k-pop"); void b.offsetWidth; b.classList.add(a === "prev" ? "k-prev" : a === "next" ? "k-next" : "k-pop"); }
  const control = disableControl ? b : undefined;
  if (a === "copy") {
    const link = musicLink();
    if (link) return copyText(link).then(() => toast("Ссылка скопирована"), () => toast("Не получилось скопировать", true));
    return;
  }
  if (a === "radio") {
    return music({ action: "radio", on: !M.radio }, control)
      .then((ok) => ok && toast(M.radio ? "Радио: после очереди — похожее" : "Радио выключено: после очереди тишина"));
  }
  if (a === "repeat") {
    return music({ action: "repeat", on: !M.repeat }, control)
      .then((ok) => ok && toast(M.repeat ? "Повтор трека включён" : "Повтор выключен"));
  }
  if (a === "prev" && M.source !== "yandex") {
    const previous = M.history?.[1];
    if (previous) {
      return optimisticMusic({
        ...M,
        track: previous,
        pos: 0,
        playing: true,
        paused: false,
        loading: true,
      }, {
        action: "id",
        query: previous.ID,
        title: previous.Title || "",
        author: previous.Author || "",
      }, control, true);
    }
    return;
  }
  if (a === "toggle") {
    const wantResume = !!M.paused;
    return optimisticMusic({
      ...M,
      playing: true,
      paused: !wantResume,
    }, { action: wantResume ? "resume" : "pause" }, control);
  }
  if (a === "stop") {
    return optimisticMusic({
      ...M,
      playing: false,
      paused: false,
      loading: false,
    }, { action: "stop" }, control);
  }
  if (a === "next") {
    const upcoming = M.source !== "yandex" ? M.next?.[0] : null;
    return optimisticMusic({
      ...M,
      track: upcoming || M.track,
      next: upcoming ? M.next.slice(1) : M.next,
      pos: 0,
      playing: true,
      paused: false,
      loading: true,
    }, { action: "next" }, control, true);
  }
  if (a === "prev") {
    return optimisticMusic({
      ...M,
      pos: 0,
      loading: true,
    }, { action: "prev" }, control, true);
  }
  return music({ action: a }, control);
}

export async function playOptimisticTrack(track, body) {
  if (!track?.ID) return false;
  return optimisticMusic({
    ...(M || {}),
    source: "youtube",
    track: { ID: track.ID, Title: track.Title || "…", Author: track.Author || "" },
    pos: 0,
    dur: 0,
    playing: true,
    paused: false,
    loading: true,
  }, body, undefined, true);
}

async function optimisticMusic(optimistic, body, btn, followUp = false) {
  const before = M;
  M = optimistic;
  mAt = Date.now();
  renderMusic();
  const ok = await music(body, btn);
  if (!ok && M === optimistic) {
    M = before;
    renderMusic();
  } else if (ok && followUp) {
    clearTimeout(bufferingTimer);
    bufferingTimer = setTimeout(() => { bufferingTimer = 0; void musicData(); }, 550);
  }
  return ok;
}

// перекатывающиеся цифры: сменившаяся уезжает вверх, новая въезжает снизу (назад — наоборот)
function rollTo(el, text, dir) {
  if (el.dataset.v === text) return;
  const old = el.dataset.v || "";
  el.dataset.v = text;
  if (Motion.reduce || old.length !== text.length) { el.innerHTML = [...text].map((ch) => `<span class="rd"><span>${ch}</span></span>`).join(""); return; }
  [...text].forEach((ch, i) => {
    const slot = el.children[i];
    if (!slot || old[i] === ch) return;
    slot.innerHTML = `<span class="out ${dir > 0 ? "up" : "down"}">${old[i]}</span><span class="in ${dir > 0 ? "up" : "down"}">${ch}</span>`;
  });
}

export function mountPlayback(seekEl, timeEl, eqEl, onMusic) {
  let seekHeld = null;
  let lastSec = -1;
  let lastActive = false;
  let elapsed = 0;
  const bars = eqEl.querySelectorAll("i");
  const anim = {
    frame(dt) { elapsed += dt; },
    render() {
      const playing = mPlaying();
      const t = Motion.reduce ? 0.37 : elapsed;
      const env = playing ? 1 : 0;
      bars.forEach((bar, i) => {
        const lvl = 0.18 + 0.82 * (0.6 * noise(t * 4.3 + i * 17.3) + 0.4 * noise(t * 9.1 + i * 31.7 + 100)) * env;
        bar.style.transform = `scaleY(${lvl.toFixed(3)})`;
      });
      const position = seekHeld ?? (playing && !M.loading
        ? Math.min(M.dur || Infinity, M.pos + (Date.now() - mAt) / 1000)
        : M?.pos ?? 0);
      if (M?.dur && !seek.dragging) {
        seek.range(0, M.dur);
        seek.set(position);
      }
      const sec = Math.floor(position);
      const active = !!(M?.playing || M?.paused);
      if (sec !== lastSec || active !== lastActive) {
        rollTo(timeEl, active ? clockStr(position) : "", sec >= lastSec ? 1 : -1);
        lastSec = sec;
        lastActive = active;
      }
    },
    done() { return !mPlaying(); },
  };

  const seek = jelly(seekEl, { label: "Перемотка", min: 0, max: Math.max(1, M?.dur || 1), value: 0, format: clockStr, keyStep: 5,
    disabled: () => !M?.dur,
    onInput(v) {
      seekHeld = v;
      Motion.add(anim);
    },
    onChange(v) {
      seekHeld = null;
      if (!M?.dur) return;
      M.pos = v;
      mAt = Date.now();
      Motion.add(anim);
      void music({ action: "seek", sec: Math.round(v) });
    },
  });
  const unsubscribe = subscribeMusic((state) => {
    onMusic(state);
    Motion.add(anim);
  });
  return () => {
    unsubscribe();
    Motion.remove(anim);
    seek.destroy();
  };
}

// Громкость общая для обеих страниц. Частые нажатия объединяются в один запрос.
const volumeListeners = new Set();
let pendingVolume = null;
let volumeTimer = 0;

function volumeLevel() {
  const level = pendingVolume?.level ?? S.speaker.volume;
  return typeof level === "number" && level >= 0 ? level : null;
}

export function mountVolume(element, onLevel) {
  let previewing = false;
  const slider = jelly(element, { label: "Громкость колонки", min: 0, max: 100, step: 1, keyStep: 5, format: (v) => `${v}%`, value: volumeLevel() ?? 40,
    onInput(level) {
      previewing = true;
      onLevel(level);
    },
    onChange(level) {
      previewing = false;
      setVolume(level);
    },
  });
  function update(level) {
    if (previewing || slider.dragging) return;
    onLevel(level);
    if (level !== null) slider.set(level, true);
  }
  update(volumeLevel());
  volumeListeners.add(update);
  return () => {
    volumeListeners.delete(update);
    slider.destroy();
  };
}

export function subscribeVolume(listener) {
  listener(volumeLevel());
  volumeListeners.add(listener);
  return () => volumeListeners.delete(listener);
}

export function refreshVolume() {
  const level = volumeLevel();
  for (const listener of volumeListeners) listener(level);
}

export function setVolume(level) {
  const request = { level };
  pendingVolume = request;
  refreshVolume();
  clearTimeout(volumeTimer);
  volumeTimer = setTimeout(async () => {
    try {
      const result = await api("POST", "/api/speaker/volume", request);
      if (pendingVolume === request) S.speaker.volume = result.volume;
    } catch (error) {
      toast(error.message, true);
    } finally {
      if (pendingVolume === request) {
        pendingVolume = null;
        refreshVolume();
      }
    }
  }, 120);
}

export async function music(body, btn) {
  const revision = ++musicRevision;
  musicWrites++;
  try {
    let state;
    await act(btn, async () => { state = await api("POST", "/api/music", body); });
    if (!state) return false;
    if (revision === musicRevision) acceptMusic(state);
    return true;
  } finally {
    musicWrites--;
  }
}

export async function playMusicAction(body) {
  const before = M;
  const loading = { ...before, loading: true };
  M = loading;
  renderMusic();
  const ok = await music(body);
  if (!ok && M === loading) {
    M = before || { loading: false };
    renderMusic();
  }
  return ok;
}

export async function playMusicQuery(query) {
  return playMusicAction({ action: "play", query });
}

const LIB_CACHE_KEY = "yt_lib_cache_v2";
const OLD_LIB_CACHE_KEY = "yt_lib_cache_v1";
let libInFlight = null;

export function readCachedLibrary() {
  if (typeof localStorage === "undefined") return null;
  try {
    localStorage.removeItem(OLD_LIB_CACHE_KEY);
    const raw = localStorage.getItem(LIB_CACHE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw);
    return parsed && (Array.isArray(parsed.liked) || Array.isArray(parsed.playlists)) ? parsed : null;
  } catch {
    return null;
  }
}

export function youtubeLibrary(refresh = false) {
  if (!refresh && libInFlight) return libInFlight;
  const req = api("GET", refresh ? "/api/youtube/library?refresh=1" : "/api/youtube/library")
    .then((data) => {
      if (data && (Array.isArray(data.liked) || Array.isArray(data.playlists))) {
        try {
          localStorage.setItem(LIB_CACHE_KEY, JSON.stringify({
            liked: data.liked || [],
            playlists: data.playlists || [],
          }));
        } catch {}
      }
      return data;
    })
    .finally(() => {
      if (libInFlight === req) libInFlight = null;
    });
  if (!refresh) libInFlight = req;
  return req;
}

export function youtubePlaylistItems(id, refresh = false) {
  return api("GET", `/api/youtube/playlist/${encodeURIComponent(id)}${refresh ? "?refresh=1" : ""}`);
}

const CATALOG_CACHE_PREFIX = "yt_catalog_cache_v3:";
const catalogInFlight = new Map();
const relatedCache = new Map();
const relatedInFlight = new Map();

export function readCachedCatalog(mood = "wave") {
  if (typeof localStorage === "undefined") return null;
  try {
    const raw = localStorage.getItem(CATALOG_CACHE_PREFIX + mood);
    if (!raw) return null;
    const parsed = JSON.parse(raw);
    return parsed && (Array.isArray(parsed.quick_picks) || Array.isArray(parsed.collections)) ? parsed : null;
  } catch {
    return null;
  }
}

export function youtubeCatalog(mood = "wave", refresh = false) {
  const key = String(mood || "wave").trim().toLowerCase() || "wave";
  if (!refresh && catalogInFlight.has(key)) return catalogInFlight.get(key);
  const url = `/api/youtube/catalog?mood=${encodeURIComponent(key)}${refresh ? "&refresh=1" : ""}`;
  const req = api("GET", url)
    .then((data) => {
      if (data && (Array.isArray(data.quick_picks) || Array.isArray(data.collections))) {
        try {
          localStorage.setItem(CATALOG_CACHE_PREFIX + key, JSON.stringify({
            mood: data.mood || key,
            quick_picks: data.quick_picks || [],
            collections: data.collections || [],
          }));
        } catch {}
      }
      return data;
    })
    .finally(() => {
      if (catalogInFlight.get(key) === req) catalogInFlight.delete(key);
    });
  if (!refresh) catalogInFlight.set(key, req);
  return req;
}

export function youtubeSuggest(q, { signal } = {}) {
  const clean = String(q || "").trim();
  if (clean.length < 2) return Promise.resolve({ items: [] });
  return api("GET", `/api/youtube/suggest?q=${encodeURIComponent(clean)}`, undefined, { signal });
}

export function youtubeRelated(id, { signal, refresh = false } = {}) {
  const key = String(id || "").trim();
  if (!key) return Promise.resolve({ id: "", tracks: [] });
  if (!refresh && relatedCache.has(key)) {
    return Promise.resolve(relatedCache.get(key));
  }
  if (!refresh && relatedInFlight.has(key)) return relatedInFlight.get(key);
  const req = api("GET", `/api/youtube/related?id=${encodeURIComponent(key)}`, undefined, { signal })
    .then((data) => {
      if (data && Array.isArray(data.tracks)) {
        if (relatedCache.size >= 20) {
          const oldest = relatedCache.keys().next().value;
          relatedCache.delete(oldest);
        }
        relatedCache.set(key, data);
      }
      return data;
    })
    .finally(() => {
      if (relatedInFlight.get(key) === req) relatedInFlight.delete(key);
    });
  if (!refresh) relatedInFlight.set(key, req);
  return req;
}

export function youtubeMix({
  genre = "",
  mood = "",
  novelty = "mix",
  fromLikes = false,
  exclude = [],
} = {}, { signal } = {}) {
  const params = new URLSearchParams();
  if (genre && genre !== "any") params.set("genre", genre);
  if (mood && mood !== "any") params.set("mood", mood);
  if (novelty) params.set("novelty", novelty);
  if (fromLikes) params.set("from_likes", "1");
  if (Array.isArray(exclude) && exclude.length) {
    params.set("exclude", exclude.slice(0, 100).join(","));
  }
  return api("GET", `/api/youtube/mix?${params.toString()}`, undefined, { signal });
}

export function youtubeVibe(prompt, { signal } = {}) {
  return api("POST", "/api/youtube/vibe", { prompt: String(prompt || "").trim() }, { signal });
}

const YTM_HOME_KEY = "ytm_home_v1";
const YTM_EXPLORE_KEY = "ytm_explore_v1";
const artistCache = new Map();

export function readCachedHome() {
  if (typeof localStorage === "undefined") return null;
  try {
    const p = JSON.parse(localStorage.getItem(YTM_HOME_KEY) || "null");
    return p && Array.isArray(p.shelves) ? p : null;
  } catch {
    return null;
  }
}

export function youtubeHome({ continuation = "", refresh = false } = {}) {
  const params = new URLSearchParams();
  if (continuation) params.set("continuation", continuation);
  if (refresh) params.set("refresh", "1");
  const qs = params.toString();
  return api("GET", `/api/youtube/home${qs ? `?${qs}` : ""}`).then((data) => {
    if (!continuation && data && Array.isArray(data.shelves) && data.shelves.length) {
      try {
        localStorage.setItem(YTM_HOME_KEY, JSON.stringify(data));
      } catch {}
    }
    return data;
  });
}

export function readCachedExplore() {
  if (typeof localStorage === "undefined") return null;
  try {
    const p = JSON.parse(localStorage.getItem(YTM_EXPLORE_KEY) || "null");
    return p && Array.isArray(p.shelves) ? p : null;
  } catch {
    return null;
  }
}

export function youtubeExplore({ params = "", refresh = false } = {}) {
  const sp = new URLSearchParams();
  if (params) sp.set("params", params);
  if (refresh) sp.set("refresh", "1");
  const qs = sp.toString();
  return api("GET", `/api/youtube/explore${qs ? `?${qs}` : ""}`).then((data) => {
    if (!params && data && Array.isArray(data.shelves) && data.shelves.length) {
      try {
        localStorage.setItem(YTM_EXPLORE_KEY, JSON.stringify(data));
      } catch {}
    }
    return data;
  });
}

export function youtubeArtist(id, { signal } = {}) {
  const key = String(id || "").trim();
  if (!key) return Promise.reject(new Error("Пустой ID исполнителя"));
  if (artistCache.has(key)) return Promise.resolve(artistCache.get(key));
  return api("GET", `/api/youtube/artist/${encodeURIComponent(key)}`, undefined, { signal }).then((data) => {
    if (data && data.id) {
      if (artistCache.size >= 24) {
        const oldest = artistCache.keys().next().value;
        artistCache.delete(oldest);
      }
      artistCache.set(key, data);
    }
    return data;
  });
}

export function youtubeSearch({
  q,
  type = "all",
  params: customParams = "",
  structured = true,
  sort = "relevance",
  date = "",
  duration = "",
  live = false,
} = {}, { signal } = {}) {
  const params = new URLSearchParams();
  params.set("q", String(q || "").trim());
  if (type) params.set("type", type);
  if (customParams) params.set("params", customParams);
  if (structured) params.set("structured", "1");
  if (sort) params.set("sort", sort);
  if (date) params.set("date", date);
  if (duration && type !== "playlist") params.set("duration", duration);
  if (live && type !== "playlist") params.set("live", "1");
  return api("GET", `/api/youtube/search?${params.toString()}`, undefined, { signal });
}

export async function setYoutubeLike(id, liked, track = null, btn = null) {
  let result = null;
  await act(btn, async () => {
    const res = await api("POST", "/api/youtube/like", {
      id: id || "",
      liked: typeof liked === "boolean" ? liked : undefined,
      title: track?.Title || "",
      author: track?.Author || "",
    });
    const targetId = res?.id || id;
    const nextLiked = typeof res?.liked === "boolean" ? res.liked : Boolean(liked);
    if (targetId) {
      if (nextLiked) likedIds.add(targetId);
      else likedIds.delete(targetId);
    }
    if (res?.music) acceptMusic(res.music);
    notifyLikes({ id: targetId, liked: nextLiked, track: res?.track || track });
    toast(nextLiked ? "Лайк поставлен" : "Лайк убран");
    result = res;
  });
  return result;
}

export function artOf(track, big, state = M) {
  if (!track?.ID) return "";
  if (state?.source === "yandex") return state.cover || "";
  return `https://i.ytimg.com/vi/${encodeURIComponent(track.ID)}/${big ? "maxresdefault" : "mqdefault"}.jpg`;
}

export function musicLink(state = M) {
  return state?.track?.ID ? state.link || `https://youtu.be/${encodeURIComponent(state.track.ID)}` : "";
}
