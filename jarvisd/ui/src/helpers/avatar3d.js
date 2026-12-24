const DB_NAME = "jarvis_avatar3d_v1";
const DB_VERSION = 1;
const STORE_NAME = "models";
const META_KEY = "jarvis_avatar3d_meta_v1";
const CHANGE_EVENT = "jarvis:avatar3d-change";

export const TEST_VRM_URL = "https://raw.githubusercontent.com/madjin/vrm-samples/master/vroid/stable/AvatarSample_A.vrm";
export const TEST_VRM_NAME = "AvatarSample_A.vrm";

const MAX_MODEL_BYTES = 60 * 1024 * 1024; // 60 MB safety cap

function readAllMeta() {
  try {
    const raw = localStorage.getItem(META_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw);
    return parsed && typeof parsed === "object" ? parsed : {};
  } catch {
    return {};
  }
}

function writeAllMeta(map) {
  try {
    localStorage.setItem(META_KEY, JSON.stringify(map));
  } catch {
    // localStorage quota or private mode
  }
}

function emitChange(profileId) {
  if (typeof window === "undefined") return;
  window.dispatchEvent(new CustomEvent(CHANGE_EVENT, { detail: { profileId } }));
}

export function onAvatar3DChange(handler) {
  if (typeof window === "undefined") return () => {};
  const listener = (event) => handler(event?.detail?.profileId || "");
  window.addEventListener(CHANGE_EVENT, listener);
  return () => window.removeEventListener(CHANGE_EVENT, listener);
}

export function getAvatar3DMeta(profileId) {
  if (!profileId || typeof localStorage === "undefined") return null;
  const map = readAllMeta();
  return map[profileId] || null;
}

export function resolveAvatar3DMeta(profile) {
  if (!profile?.id) return null;
  const local = getAvatar3DMeta(profile.id);
  const serverUrl = String(profile.avatar_3d_url || "").trim();
  if (serverUrl) {
    const fileName = serverUrl.split("?")[0].split("/").pop() || "avatar.vrm";
    return {
      enabled: true,
      format: detectFormat(fileName) || detectFormat(serverUrl) || "vrm",
      name: (local?.source === "url" && local?.url === serverUrl && local?.name) ? local.name : fileName,
      source: "url",
      url: serverUrl,
      frame: profile.avatar_3d_frame || local?.frame || "waist",
      toon: profile.avatar_3d_toon !== undefined ? Boolean(profile.avatar_3d_toon) : (local?.toon !== false),
      roam: profile.avatar_3d_roam !== undefined ? Boolean(profile.avatar_3d_roam) : (local?.roam !== false),
      updatedAt: local?.updatedAt || 1,
    };
  }
  if (local?.enabled && local.source === "file") {
    return {
      ...local,
      frame: profile.avatar_3d_frame || local.frame || "waist",
      toon: profile.avatar_3d_toon !== undefined ? Boolean(profile.avatar_3d_toon) : (local.toon !== false),
      roam: profile.avatar_3d_roam !== undefined ? Boolean(profile.avatar_3d_roam) : (local.roam !== false),
    };
  }
  return local;
}

function openDb() {
  return new Promise((resolve, reject) => {
    if (typeof indexedDB === "undefined") {
      reject(new Error("IndexedDB недоступен в этом браузере"));
      return;
    }
    const req = indexedDB.open(DB_NAME, DB_VERSION);
    req.onupgradeneeded = () => {
      const db = req.result;
      if (!db.objectStoreNames.contains(STORE_NAME)) {
        db.createObjectStore(STORE_NAME);
      }
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error || new Error("Не удалось открыть IndexedDB"));
  });
}

async function idbGet(key) {
  const db = await openDb();
  return new Promise((resolve, reject) => {
    const tx = db.transaction(STORE_NAME, "readonly");
    const req = tx.objectStore(STORE_NAME).get(key);
    req.onsuccess = () => resolve(req.result || null);
    req.onerror = () => reject(req.error);
    tx.oncomplete = () => db.close();
  });
}

async function idbSet(key, value) {
  const db = await openDb();
  return new Promise((resolve, reject) => {
    const tx = db.transaction(STORE_NAME, "readwrite");
    const req = tx.objectStore(STORE_NAME).put(value, key);
    req.onsuccess = () => resolve();
    req.onerror = () => reject(req.error);
    tx.oncomplete = () => db.close();
  });
}

async function idbDelete(key) {
  const db = await openDb();
  return new Promise((resolve, reject) => {
    const tx = db.transaction(STORE_NAME, "readwrite");
    const req = tx.objectStore(STORE_NAME).delete(key);
    req.onsuccess = () => resolve();
    req.onerror = () => reject(req.error);
    tx.oncomplete = () => db.close();
  });
}

function detectFormat(nameOrUrl = "") {
  const lower = String(nameOrUrl).split("?")[0].split("#")[0].toLowerCase();
  if (lower.endsWith(".vrm")) return "vrm";
  if (lower.endsWith(".glb")) return "glb";
  return "";
}

function assertValidGltfBuffer(buffer) {
  if (!(buffer instanceof ArrayBuffer) || buffer.byteLength < 12) {
    throw new Error("Файл слишком маленький или повреждён");
  }
  if (buffer.byteLength > MAX_MODEL_BYTES) {
    throw new Error("Файл модели превышает лимит 60 МБ");
  }
  // Binary glTF magic header: ASCII "glTF" (0x46546C67 little-endian)
  const magic = new DataView(buffer).getUint32(0, true);
  if (magic !== 0x46546c67) {
    throw new Error("Ожидался бинарный файл .vrm или .glb (glTF 2.0)");
  }
}

export async function loadAvatar3DBuffer(profileId, fallbackUrl = "") {
  if (!profileId) return null;
  const meta = getAvatar3DMeta(profileId);
  const targetUrl = String(fallbackUrl || meta?.url || "").trim();

  const cached = await idbGet(profileId);
  if (cached instanceof ArrayBuffer && cached.byteLength >= 12) {
    if (!targetUrl || meta?.url === targetUrl || meta?.source === "file") {
      return cached;
    }
  } else if (cached && cached.buffer instanceof ArrayBuffer && cached.buffer.byteLength >= 12) {
    if (!targetUrl || cached.url === targetUrl) {
      return cached.buffer;
    }
  }

  if (targetUrl) {
    const resp = await fetch(targetUrl);
    if (!resp.ok) throw new Error(`Не удалось загрузить модель (HTTP ${resp.status})`);
    const buffer = await resp.arrayBuffer();
    assertValidGltfBuffer(buffer);
    await idbSet(profileId, { buffer, url: targetUrl });
    return buffer;
  }
  return null;
}

export async function saveAvatar3DFile(profileId, file, opts = {}) {
  if (!profileId) throw new Error("Не указан профиль");
  if (!file) throw new Error("Файл не выбран");
  const format = detectFormat(file.name) || "glb";
  if (!detectFormat(file.name)) {
    throw new Error("Поддерживаются только файлы .vrm и .glb");
  }
  const buffer = await file.arrayBuffer();
  assertValidGltfBuffer(buffer);
  await idbSet(profileId, { buffer, url: "" });

  const map = readAllMeta();
  const prev = map[profileId] || {};
  const meta = {
    enabled: true,
    format,
    name: file.name,
    size: buffer.byteLength,
    source: "file",
    url: "",
    frame: opts.frame || prev.frame || "waist",
    toon: opts.toon !== undefined ? Boolean(opts.toon) : (prev.toon !== false),
    roam: opts.roam !== undefined ? Boolean(opts.roam) : (prev.roam !== false),
    updatedAt: Date.now(),
  };
  map[profileId] = meta;
  writeAllMeta(map);
  emitChange(profileId);
  return meta;
}

export async function saveAvatar3DUrl(profileId, rawUrl, opts = {}) {
  if (!profileId) throw new Error("Не указан профиль");
  const url = String(rawUrl || "").trim();
  if (!/^https?:\/\//i.test(url) && !url.startsWith("/")) {
    throw new Error("Введите корректную ссылку http:// или https://");
  }
  const resp = await fetch(url);
  if (!resp.ok) throw new Error(`Ошибка загрузки модели (HTTP ${resp.status})`);
  const buffer = await resp.arrayBuffer();
  assertValidGltfBuffer(buffer);
  await idbSet(profileId, { buffer, url });

  const fileName = opts.name || url.split("?")[0].split("/").pop() || "avatar.vrm";
  const format = detectFormat(fileName) || detectFormat(url) || "vrm";
  const map = readAllMeta();
  const prev = map[profileId] || {};
  const meta = {
    enabled: true,
    format,
    name: fileName,
    size: buffer.byteLength,
    source: "url",
    url,
    frame: opts.frame || prev.frame || "waist",
    toon: opts.toon !== undefined ? Boolean(opts.toon) : (prev.toon !== false),
    roam: opts.roam !== undefined ? Boolean(opts.roam) : (prev.roam !== false),
    updatedAt: Date.now(),
  };
  map[profileId] = meta;
  writeAllMeta(map);
  emitChange(profileId);
  return meta;
}

export function updateAvatar3DOptions(profileId, patch) {
  if (!profileId) return null;
  const map = readAllMeta();
  if (!map[profileId]) return null;
  map[profileId] = { ...map[profileId], ...patch, updatedAt: Date.now() };
  writeAllMeta(map);
  emitChange(profileId);
  return map[profileId];
}

export async function clearAvatar3D(profileId) {
  if (!profileId) return;
  try {
    await idbDelete(profileId);
  } catch {
    // ignore missing DB entry
  }
  const map = readAllMeta();
  delete map[profileId];
  writeAllMeta(map);
  emitChange(profileId);
}
