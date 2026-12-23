// Человекочитаемые короткие алиасы для провайдеров, движков и моделей ИИ.
// Сырые ID всегда остаются в title-подсказках и API-запросах.

const PROVIDER_ALIASES = {
  "": "Авто",
  "local-rvc-voice": "Локальный",
  "fish-audio-tts": "Fish Audio",
  elevenlabs: "ElevenLabs",
  openai: "OpenAI",
  chatgpt: "ChatGPT",
  gemini: "Gemini",
  grok: "Grok",
  ollama: "Локальный ИИ",
};

const ENGINE_ALIASES = {
  classic: "Пайплайн",
  eleven_realtime: "ElevenLabs",
  chatgpt: "ChatGPT",
  openai: "GPT-Live",
  gemini: "Gemini Live",
  grok: "Grok Voice",
};

const MODEL_ALIASES = {
  // STT
  "gigaam-v3": "GigaAM v3",
  "parakeet-v3": "Parakeet v3",
  whisper: "Whisper Turbo",
  scribe_v2: "Scribe v2",
  scribe_v3_live: "Scribe v3 Live",
  scribe_v2_realtime: "Scribe v2 RT",
  "gpt-4o-mini-transcribe": "4o Mini",
  "gpt-4o-transcribe": "4o",
  "whisper-1": "Whisper v1",
  // TTS
  eleven_flash_v2_5: "Flash 2.5",
  eleven_multilingual_v2: "Multi v2",
  eleven_v4_turbo: "v4 Turbo",
  eleven_v4: "v4",
  eleven_v3_conversational: "v3 Dialog",
  eleven_v3: "v3",
  "gpt-4o-mini-tts": "4o Mini TTS",
  "tts-1": "TTS-1",
  "tts-1-hd": "TTS-1 HD",
  // Realtime
  eleven_realtime_v1_mini: "Realtime Mini",
  eleven_realtime_v1_max: "Realtime Max",
};

export function shortProvider(id, label = "") {
  const key = String(id ?? "").trim();
  if (key in PROVIDER_ALIASES) return PROVIDER_ALIASES[key];
  const raw = String(label || key).replace(/\s*\(отключён\)\s*/i, "");
  return raw.split(" (")[0].trim() || "Авто";
}

export function shortEngine(id, name = "") {
  const key = String(id ?? "").trim();
  if (key in ENGINE_ALIASES) return ENGINE_ALIASES[key];
  return String(name || key).split(" — ")[0].split(" (")[0].trim();
}

export function aliasModel(id, label = "") {
  const key = String(id ?? "").trim();
  if (!key) return "По умолчанию";
  if (key in MODEL_ALIASES) return MODEL_ALIASES[key];

  // Если у метки есть описание через « — », отрезаем хвост
  const baseLabel = String(label || "").split(" — ")[0].trim();
  if (baseLabel && baseLabel !== key && baseLabel.length <= 26 && !baseLabel.includes("/")) {
    return baseLabel;
  }

  // Нормализация LLM ID: убираем префиксы провайдера и суффикс :latest
  let s = key
    .replace(/^(models|deepseek|google|openai|anthropic|x-ai|meta-llama|qwen|mistralai)\//i, "")
    .replace(/:latest$/i, "");

  // Красивые правила для популярных семейств
  if (/^gemma(\d+)-(\d+b)/i.test(s)) {
    return s.replace(/^gemma(\d+)-(\d+b).*$/i, (_, v, sz) => `Gemma ${v} · ${sz.toUpperCase()}`);
  }
  if (/^qwen(\d+)-(\d+b)/i.test(s)) {
    return s.replace(/^qwen(\d+)-(\d+b).*$/i, (_, v, sz) => `Qwen ${v} · ${sz.toUpperCase()}`);
  }
  if (/^gpt-([0-9.]+)(-mini|-nano|-turbo|-pro)?/i.test(s)) {
    return s.replace(/^gpt-([0-9.]+)(-mini|-nano|-turbo|-pro)?.*$/i, (_, v, t) =>
      `GPT-${v}${t ? " " + t[1].toUpperCase() + t.slice(2).toLowerCase() : ""}`
    );
  }
  if (/^gemini-([0-9.]+)-([a-z]+)/i.test(s)) {
    return s.replace(/^gemini-([0-9.]+)-([a-z]+).*$/i, (_, v, t) =>
      `Gemini ${v} ${t[0].toUpperCase()}${t.slice(1).toLowerCase()}`
    );
  }
  if (/^grok-([0-9.]+)/i.test(s)) {
    return s.replace(/^grok-([0-9.]+).*$/i, (_, v) => `Grok ${v}`);
  }

  // Общий компактный формат
  return s.length > 24 ? s.slice(0, 23).trimEnd() + "…" : s;
}
