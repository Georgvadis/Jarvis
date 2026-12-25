//! Выразительная речь: парсинг тегов эмоций `[happy]` / `[whisper]`, сцен `[scene:tavern]`,
//! многоголосовых реплик `[Имя]: текст` и процедурный синтез коротких SFX `[sfx:chime]` (24 кГц PCM16).

use std::f32::consts::TAU;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Segment {
    Sfx(String),
    Scene(String),
    AvatarAction(String),
    LedColor(String),
    Speech {
        text: String,
        emotion: Option<String>,
        speaker: Option<String>,
    },
}

pub fn normalize_led_color(raw: &str) -> Option<String> {
    let low = raw.trim().to_lowercase();
    if low.len() == 7 && low.starts_with('#') && low[1..].chars().all(|c| c.is_ascii_hexdigit()) {
        return Some(low);
    }
    let hex = match low.as_str() {
        "red" | "красный" => "#ef4444",
        "blue" | "синий" => "#3b82f6",
        "cyan" | "голубой" => "#38bdf8",
        "green" | "зелёный" | "зеленый" => "#22c55e",
        "gold" | "amber" | "золотой" | "желтый" | "жёлтый" => "#f59e0b",
        "violet" | "purple" | "фиолетовый" => "#a855f7",
        "pink" | "розовый" => "#f472b6",
        "white" | "белый" => "#f8fafc",
        "orange" | "оранжевый" => "#f97316",
        _ => return None,
    };
    Some(hex.to_string())
}

pub fn sfx_stage_color(sfx_name: &str) -> Option<&'static str> {
    match sfx_name.trim().to_lowercase().as_str() {
        "thunder" | "гром" | "молния" => Some("#e0f2fe"),
        "magic" | "магия" | "искра" => Some("#a855f7"),
        "whoosh" | "взмах" | "рывок" => Some("#38bdf8"),
        "punch" | "удар" | "бам" => Some("#ef4444"),
        "fanfare" | "фанфары" | "победа" | "win" => Some("#f59e0b"),
        "coin" | "монета" => Some("#fbbf24"),
        "clap" | "аплодисменты" | "хлопок" => Some("#22c55e"),
        _ => None,
    }
}

pub fn scene_stage_color(scene_name: &str) -> &'static str {
    match scene_name.trim().to_lowercase().as_str() {
        "tavern" | "fireplace" | "таверна" | "камин" => "#f97316",
        "storm" | "rain" | "шторм" | "дождь" => "#38bdf8",
        "forest" | "лес" => "#22c55e",
        "ocean" | "океан" | "море" => "#06b6d4",
        _ => "#a855f7",
    }
}

pub fn normalize_emotion(raw: &str) -> Option<&'static str> {
    match raw.trim().to_lowercase().as_str() {
        "happy" | "joy" | "smile" | "laugh" | "радостно" | "радость" | "весело" | "улыбка" => Some("happy"),
        "sarcastic" | "ironic" | "playful" | "сарказм" | "ирония" => Some("sarcastic"),
        "whisper" | "whispers" | "sleepy" | "шёпот" | "шепот" | "тихо" => Some("whisper"),
        "excited" | "восторг" | "азарт" | "бодро" => Some("excited"),
        "surprised" | "wow" | "shocked" | "удивленно" | "удивлённо" | "удивление" => Some("surprised"),
        "sad" | "sigh" | "sorry" | "upset" | "грустно" | "грусть" | "печально" | "обиженно" => Some("sad"),
        "angry" | "serious" | "strict" | "frown" | "frowning" | "злость" | "сердито" | "строго" | "хмуро" | "нахмурившись" => Some("angry"),
        "calm" | "warm" | "soft" | "спокойно" => Some("calm"),
        "curious" | "question" | "thinking" | "любопытно" | "задумчиво" => Some("curious"),
        "wink" | "winking" | "подмигивание" | "подмигивая" => Some("wink"),
        _ => None,
    }
}

pub fn emotion_led_color(emotion: &str) -> Option<&'static str> {
    match emotion {
        "happy" => Some("#22c55e"),
        "excited" => Some("#f59e0b"),
        "surprised" => Some("#f472b6"),
        "sarcastic" | "wink" | "playful" => Some("#f59e0b"),
        "curious" => Some("#38bdf8"),
        "whisper" => Some("#6366f1"),
        "sad" => Some("#3b82f6"),
        "angry" => Some("#ef4444"),
        "calm" => Some("#14b8a6"),
        _ => None,
    }
}

pub fn emotion_speed_gain(emotion: &str) -> (f64, f32) {
    // Темп всегда 1.0: наивный OLA time-stretch даёт металлический «робовойс» на нейросетевых голосах.
    match emotion {
        "whisper" => (1.0, 0.45),
        "excited" => (1.0, 1.06),
        "surprised" => (1.0, 1.08),
        "happy" | "curious" | "wink" | "playful" => (1.0, 1.03),
        "sarcastic" => (1.0, 1.0),
        "sad" => (1.0, 0.88),
        "angry" => (1.0, 1.08),
        "calm" => (1.0, 0.92),
        _ => (1.0, 1.0),
    }
}

/// Детерминированный цвет LED-кольца для произвольного персонажа (RPG / Детектив / Книга).
pub fn speaker_style(name: &str) -> (f64, &'static str) {
    const COLORS: &[&str] = &["#f59e0b", "#38bdf8", "#ec4899", "#22c55e", "#a855f7", "#ef4444"];
    let hash = name.bytes().fold(5381u32, |h, b| h.wrapping_mul(33).wrapping_add(b as u32)) as usize;
    (1.0, COLORS[hash % COLORS.len()])
}

/// Проверяет, похож ли текст внутри `[...]` на галлюцинированный псевдо-вызов инструмента
/// (например, `[play_music: "волна энергия"]` или `[music_control: "next"]`), который не должен звучать вслух.
pub fn is_pseudo_tool_tag(inner: &str) -> bool {
    let low = inner.trim().to_lowercase();
    const TOOL_PREFIXES: &[&str] = &[
        "play_music",
        "play_yandex_music",
        "music_control",
        "avatar_action",
        "control_ambient",
        "manage_timer",
        "manage_alarm",
        "manage_list",
        "manage_focus",
        "set_speaker_volume",
        "control_speaker_settings",
        "get_weather",
        "morning_briefing",
        "run_scenario",
        "stop_all",
        "control_book",
        "control_mode_or_game",
        "manage_courses",
        "start_debate",
        "start_ai_dj",
        "send_telegram",
        "save_note",
        "search_notes",
        "web_search",
        "tool_call",
        "function_call",
    ];
    for prefix in TOOL_PREFIXES {
        if let Some(rest) = low.strip_prefix(prefix) {
            let trimmed = rest.trim_start();
            if rest.is_empty()
                || trimmed.starts_with(':')
                || trimmed.starts_with('(')
                || trimmed.starts_with('=')
                || trimmed.starts_with('"')
                || trimmed.starts_with('\'')
                || trimmed.starts_with('{')
            {
                return true;
            }
        }
    }
    false
}

/// Разобрать текст ответа на последовательность SFX, смены сцен и реплик с эмоциями/спикерами,
/// сохраняя переносимую эмоцию между потоковыми фрагментами одной реплики.
pub fn parse_segments_with_default(input: &str, initial_emotion: Option<&str>) -> (Vec<Segment>, Option<String>) {
    let mut out = Vec::new();
    let mut cur_emotion: Option<String> = initial_emotion.and_then(normalize_emotion).map(str::to_string);

    for raw_line in input.lines() {
        let mut line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let mut line_speaker: Option<String> = None;
        if let Some(after_open) = line.strip_prefix('[')
            && let Some(close_idx) = after_open.find("]:")
        {
            let tag = after_open[..close_idx].trim();
            if !tag.is_empty()
                && !tag.contains(':')
                && normalize_emotion(tag).is_none()
                && tag.chars().count() <= 40
            {
                line_speaker = Some(tag.to_string());
                line = after_open[close_idx + 2..].trim();
            }
        }

        let mut buf = String::new();
        let bytes = line.as_bytes();
        let mut i = 0;
        let flush_speech = |buf: &mut String, out: &mut Vec<Segment>, emo: &Option<String>, spk: &Option<String>| {
            let trimmed = buf.trim();
            if !trimmed.is_empty() {
                out.push(Segment::Speech {
                    text: trimmed.to_string(),
                    emotion: emo.clone(),
                    speaker: spk.clone(),
                });
            }
            buf.clear();
        };

        while i < bytes.len() {
            if bytes[i] == b'['
                && let Some(rel_end) = line[i + 1..].find(']')
                && rel_end <= 96
            {
                let inner = line[i + 1..i + 1 + rel_end].trim();
                let low = inner.to_lowercase();
                if let Some(sfx_name) = low.strip_prefix("sfx:").map(str::trim) {
                    flush_speech(&mut buf, &mut out, &cur_emotion, &line_speaker);
                    if !sfx_name.is_empty() {
                        out.push(Segment::Sfx(sfx_name.to_string()));
                    }
                    i += rel_end + 2;
                    continue;
                }
                if let Some(scene_name) = low.strip_prefix("scene:").or_else(|| low.strip_prefix("сцена:")).map(str::trim) {
                    flush_speech(&mut buf, &mut out, &cur_emotion, &line_speaker);
                    if !scene_name.is_empty() {
                        out.push(Segment::Scene(scene_name.to_string()));
                    }
                    i += rel_end + 2;
                    continue;
                }
                if let Some(led_raw) = low.strip_prefix("led:").map(str::trim) {
                    flush_speech(&mut buf, &mut out, &cur_emotion, &line_speaker);
                    if let Some(hex) = normalize_led_color(led_raw) {
                        out.push(Segment::LedColor(hex));
                    }
                    i += rel_end + 2;
                    continue;
                }
                if let Some(norm) = normalize_emotion(inner) {
                    flush_speech(&mut buf, &mut out, &cur_emotion, &line_speaker);
                    cur_emotion = Some(norm.to_string());
                    i += rel_end + 2;
                    continue;
                }
                if let Some(act) = crate::tools::normalize_avatar_action_tag(inner) {
                    flush_speech(&mut buf, &mut out, &cur_emotion, &line_speaker);
                    out.push(Segment::AvatarAction(act.to_string()));
                    i += rel_end + 2;
                    continue;
                }
                if is_pseudo_tool_tag(inner) {
                    flush_speech(&mut buf, &mut out, &cur_emotion, &line_speaker);
                    i += rel_end + 2;
                    continue;
                }
            }
            let ch = line[i..].chars().next().unwrap();
            buf.push(ch);
            i += ch.len_utf8();
        }
        flush_speech(&mut buf, &mut out, &cur_emotion, &line_speaker);
    }
    (out, cur_emotion)
}

/// Разобрать текст ответа на последовательность SFX, смены сцен и реплик с эмоциями/спикерами.
pub fn parse_segments(input: &str) -> Vec<Segment> {
    parse_segments_with_default(input, None).0
}

/// Убрать служебные теги `[happy]`, `[sfx:...]`, `[scene:...]` для чистого текста в чате и Telegram.
pub fn strip_tags(input: &str) -> String {
    let mut lines_out = Vec::new();
    for raw_line in input.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let mut clean = String::with_capacity(line.len());
        let mut prefix_speaker = String::new();
        let mut work = line;
        if let Some(after_open) = work.strip_prefix('[')
            && let Some(close_idx) = after_open.find("]:")
        {
            let tag = after_open[..close_idx].trim();
            if !tag.is_empty() && !tag.contains(':') && normalize_emotion(tag).is_none() {
                prefix_speaker = format!("{tag}: ");
                work = after_open[close_idx + 2..].trim();
            }
        }
        let bytes = work.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'['
                && let Some(rel_end) = work[i + 1..].find(']')
                && rel_end <= 96
            {
                let inner = work[i + 1..i + 1 + rel_end].trim();
                let low = inner.to_lowercase();
                if low.starts_with("sfx:")
                    || low.starts_with("scene:")
                    || low.starts_with("сцена:")
                    || low.starts_with("led:")
                    || normalize_emotion(inner).is_some()
                    || crate::tools::normalize_avatar_action_tag(inner).is_some()
                    || is_pseudo_tool_tag(inner)
                {
                    i += rel_end + 2;
                    continue;
                }
            }
            let ch = work[i..].chars().next().unwrap();
            clean.push(ch);
            i += ch.len_utf8();
        }
        let collapsed = clean.split_whitespace().collect::<Vec<_>>().join(" ");
        if !collapsed.is_empty() {
            lines_out.push(format!("{prefix_speaker}{collapsed}"));
        }
    }
    lines_out.join("\n")
}

/// Процедурный синтез звуковых эффектов (24 кГц PCM16).
pub fn generate_sfx(name: &str) -> Option<Vec<i16>> {
    let rate = 24000.0_f32;
    let norm = name.trim().to_lowercase();
    let key = match norm.as_str() {
        "chime" | "динь" | "колокольчик" => "chime",
        "bell" | "звон" | "рында" => "bell",
        "fanfare" | "фанфары" | "победа" | "win" => "fanfare",
        "buzz" | "ошибка" | "гудок" | "fail" => "buzz",
        "tick" | "тик" | "часы" => "tick",
        "thunder" | "гром" | "молния" => "thunder",
        "door" | "дверь" | "стук" => "door",
        "sigh" | "вздох" => "sigh",
        "clap" | "аплодисменты" | "хлопок" => "clap",
        "magic" | "магия" | "искра" => "magic",
        "coin" | "монета" => "coin",
        "alert" | "сигнал" => "alert",
        "think" | "думаю" => "think",
        "whoosh" | "взмах" | "рывок" => "whoosh",
        "punch" | "удар" | "бам" => "punch",
        _ => return None,
    };

    Some(match key {
        "whoosh" => {
            let n = (rate * 0.24) as usize;
            let mut seed = 0x1234_5678_u32;
            let mut lp = 0.0_f32;
            (0..n)
                .map(|i| {
                    let t = i as f32 / n as f32;
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    let noise = ((seed >> 16) as f32 / 32768.0) - 1.0;
                    let cutoff = 0.06 + (t * std::f32::consts::PI).sin() * 0.34;
                    lp += cutoff * (noise - lp);
                    let env = (t * std::f32::consts::PI).sin().powf(1.4);
                    (lp * env * 6800.0).clamp(-32767.0, 32767.0) as i16
                })
                .collect()
        }
        "punch" => {
            let n = (rate * 0.16) as usize;
            let mut seed = 0x9e37_79b9_u32;
            let mut phase = 0.0_f32;
            (0..n)
                .map(|i| {
                    let t = i as f32 / rate;
                    let freq = 42.0 + 78.0 * (-28.0 * t).exp();
                    phase += TAU * freq / rate;
                    let body = phase.sin() * (-18.0 * t).exp();
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    let noise = ((seed >> 16) as f32 / 32768.0) - 1.0;
                    let crack = noise * (-95.0 * t).exp() * 0.6;
                    ((body + crack) * 7600.0).clamp(-32767.0, 32767.0) as i16
                })
                .collect()
        }
        "chime" => tone_seq(rate, &[(523.25, 0.0, 0.14), (659.25, 0.06, 0.16), (783.99, 0.12, 0.20)], 3800.0),
        "coin" => tone_seq(rate, &[(987.77, 0.0, 0.07), (1318.51, 0.07, 0.18)], 3600.0),
        "alert" => tone_seq(rate, &[(784.0, 0.0, 0.09), (988.0, 0.11, 0.14)], 3400.0),
        "think" => tone_seq(rate, &[(392.0, 0.0, 0.09), (523.25, 0.08, 0.13)], 1400.0),
        "fanfare" => tone_seq(
            rate,
            &[(523.25, 0.0, 0.11), (659.25, 0.10, 0.11), (783.99, 0.20, 0.11), (1046.5, 0.30, 0.30)],
            4200.0,
        ),
        "bell" => {
            let n = (rate * 0.45) as usize;
            (0..n)
                .map(|i| {
                    let t = i as f32 / rate;
                    let env = (-6.5 * t).exp() * (t * 60.0).min(1.0);
                    let s = (TAU * 880.0 * t).sin() * 0.65 + (TAU * 1760.0 * t).sin() * 0.25 + (TAU * 2640.0 * t).sin() * 0.10;
                    (s * env * 4400.0).clamp(-32767.0, 32767.0) as i16
                })
                .collect()
        }
        "buzz" => {
            let n = (rate * 0.32) as usize;
            (0..n)
                .map(|i| {
                    let t = i as f32 / rate;
                    let env = (1.0 - t / 0.32).max(0.0) * (t * 45.0).min(1.0);
                    let s = ((TAU * 155.0 * t).sin() + 0.5 * (TAU * 232.0 * t).sin()).tanh();
                    (s * env * 3400.0) as i16
                })
                .collect()
        }
        "tick" => {
            let n = (rate * 0.05) as usize;
            (0..n)
                .map(|i| {
                    let t = i as f32 / rate;
                    let env = (-80.0 * t).exp();
                    ((TAU * 1450.0 * t).sin() * env * 4800.0) as i16
                })
                .collect()
        }
        "door" => {
            // Двойной глухой деревянный стук в дверь
            let n = (rate * 0.38) as usize;
            (0..n)
                .map(|i| {
                    let t = i as f32 / rate;
                    let pulse = |offset: f32| -> f32 {
                        let dt = t - offset;
                        if dt < 0.0 || dt > 0.12 {
                            0.0
                        } else {
                            (-28.0 * dt).exp() * ((TAU * 145.0 * dt).sin() * 0.7 + (TAU * 310.0 * dt).sin() * 0.3)
                        }
                    };
                    ((pulse(0.0) + pulse(0.17)) * 6800.0).clamp(-32767.0, 32767.0) as i16
                })
                .collect()
        }
        "thunder" => {
            let n = (rate * 0.75) as usize;
            let mut rng = 0x1234_5678_u32;
            let mut lp = 0.0_f32;
            (0..n)
                .map(|i| {
                    let t = i as f32 / rate;
                    rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
                    let white = ((rng >> 16) as i16 as f32) / 32768.0;
                    lp = lp * 0.96 + white * 0.04;
                    let rumble = (TAU * 52.0 * t).sin() * 0.35 + lp * 2.4;
                    let env = if t < 0.08 { t / 0.08 } else { (-(t - 0.08) * 2.8).exp() };
                    (rumble * env * 9000.0).clamp(-32767.0, 32767.0) as i16
                })
                .collect()
        }
        "sigh" => {
            let n = (rate * 0.42) as usize;
            let mut rng = 0x9E37_79B9_u32;
            let mut prev = 0.0_f32;
            (0..n)
                .map(|i| {
                    let t = i as f32 / rate;
                    let p = i as f32 / n as f32;
                    rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
                    let white = ((rng >> 16) as i16 as f32) / 32768.0;
                    let bp = (white - prev) * 0.25;
                    prev = prev * 0.88 + white * 0.12;
                    let tone = (TAU * (240.0 - 70.0 * p) * t).sin() * 0.22;
                    let env = (std::f32::consts::PI * p).sin().powf(1.2);
                    ((bp + tone) * env * 3600.0).clamp(-32767.0, 32767.0) as i16
                })
                .collect()
        }
        "clap" => {
            let n = (rate * 0.46) as usize;
            let mut rng = 0xCAFE_BABE_u32;
            (0..n)
                .map(|i| {
                    let t = i as f32 / rate;
                    rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
                    let white = ((rng >> 16) as i16 as f32) / 32768.0;
                    let hit = |off: f32| {
                        let dt = t - off;
                        if dt >= 0.0 && dt < 0.10 { (-36.0 * dt).exp() } else { 0.0 }
                    };
                    let env = hit(0.0) + hit(0.13) + hit(0.26);
                    (white * env * 4500.0).clamp(-32767.0, 32767.0) as i16
                })
                .collect()
        }
        "magic" => tone_seq(
            rate,
            &[(659.25, 0.0, 0.10), (783.99, 0.06, 0.10), (987.77, 0.12, 0.11), (1318.51, 0.18, 0.16), (1567.98, 0.24, 0.20)],
            3400.0,
        ),
        _ => return None,
    })
}

fn tone_seq(rate: f32, notes: &[(f32, f32, f32)], amp: f32) -> Vec<i16> {
    let total_s = notes.iter().map(|(_, start, dur)| start + dur).fold(0.0_f32, f32::max);
    let len = (rate * total_s) as usize;
    let mut out = vec![0.0_f32; len];
    for &(freq, start, dur) in notes {
        let s0 = (start * rate) as usize;
        let dn = (dur * rate) as usize;
        for j in 0..dn {
            let idx = s0 + j;
            if idx >= len {
                break;
            }
            let t = j as f32 / rate;
            let attack = (t * 65.0).min(1.0);
            let decay = (-5.5 * (t / dur)).exp();
            out[idx] += (TAU * freq * t).sin() * attack * decay * amp;
        }
    }
    out.into_iter().map(|v| v.clamp(-32767.0, 32767.0) as i16).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_emotions_sfx_scenes_and_speakers() {
        let raw = "[scene:tavern][sfx:door] [happy] Добро пожаловать!\n[Бармен]: [сарказм] Опять ты, странник? [sfx:sigh]";
        let segs = parse_segments(raw);
        assert!(matches!(segs[0], Segment::Scene(ref s) if s == "tavern"));
        assert!(matches!(segs[1], Segment::Sfx(ref s) if s == "door"));
        assert!(matches!(segs[2], Segment::Speech { ref text, emotion: Some(ref e), speaker: None } if text == "Добро пожаловать!" && e == "happy"));
        assert!(matches!(segs[3], Segment::Speech { ref text, emotion: Some(ref e), speaker: Some(ref sp) } if text == "Опять ты, странник?" && e == "sarcastic" && sp == "Бармен"));
        assert!(matches!(segs[4], Segment::Sfx(ref s) if s == "sigh"));

        let stripped = strip_tags(raw);
        assert_eq!(stripped, "Добро пожаловать!\nБармен: Опять ты, странник?");

        let extra = parse_segments("[curious] Правда? [wink] Договорились! [surprised] Ого!");
        assert!(matches!(extra[0], Segment::Speech { emotion: Some(ref e), .. } if e == "curious"));
        assert!(matches!(extra[1], Segment::Speech { emotion: Some(ref e), .. } if e == "wink"));
        assert!(matches!(extra[2], Segment::Speech { emotion: Some(ref e), .. } if e == "surprised"));
        assert_eq!(strip_tags("[curious] Правда? [wink] Договорились!"), "Правда? Договорились!");

        let (s1, emo1) = parse_segments_with_default("[angry] Вот так.", None);
        assert!(matches!(s1[0], Segment::Speech { emotion: Some(ref e), .. } if e == "angry"));
        assert_eq!(emo1.as_deref(), Some("angry"));
        let (s2, emo2) = parse_segments_with_default("Ну как теперь?", emo1.as_deref());
        assert!(matches!(s2[0], Segment::Speech { emotion: Some(ref e), .. } if e == "angry"));
        assert_eq!(emo2.as_deref(), Some("angry"));
        let (s3, emo3) = parse_segments_with_default("[happy] А вот улыбка!", emo2.as_deref());
        assert!(matches!(s3[0], Segment::Speech { emotion: Some(ref e), .. } if e == "happy"));
        assert_eq!(emo3.as_deref(), Some("happy"));
    }

    #[test]
    fn synthesizes_all_sfx_non_empty() {
        for name in ["chime", "bell", "fanfare", "buzz", "tick", "thunder", "door", "sigh", "clap", "magic", "coin", "alert", "think", "whoosh", "punch"] {
            let pcm = generate_sfx(name).unwrap_or_else(|| panic!("missing {name}"));
            assert!(pcm.len() >= 1000, "{name} too short");
            assert!(pcm.iter().any(|&v| v.abs() > 50), "{name} silent");
        }
        assert!(generate_sfx("nonexistent_sfx").is_none());
    }

    #[test]
    fn parses_director_avatar_and_led_tags_in_order() {
        let raw = "[led:#38bdf8][sfx:whoosh][avatar:fight] Смотри!";
        let segs = parse_segments(raw);
        assert!(matches!(segs[0], Segment::LedColor(ref c) if c == "#38bdf8"));
        assert!(matches!(segs[1], Segment::Sfx(ref s) if s == "whoosh"));
        assert!(matches!(segs[2], Segment::AvatarAction(ref a) if a == "fight"));
        assert!(matches!(segs[3], Segment::Speech { ref text, .. } if text == "Смотри!"));
        assert_eq!(strip_tags(raw), "Смотри!");
        assert_eq!(normalize_led_color("cyan").as_deref(), Some("#38bdf8"));
        assert_eq!(sfx_stage_color("thunder"), Some("#e0f2fe"));
    }

    #[test]
    fn strips_hallucinated_pseudo_tool_tags_without_touching_speech() {
        let raw = "Танцую! [play_music: \"волна энергия\"] — двигаемся дальше. [music_control: \"next\"] Погнали!";
        assert_eq!(strip_tags(raw), "Танцую! — двигаемся дальше. Погнали!");
        assert!(is_pseudo_tool_tag("play_music: \"волна энергия\""));
        assert!(is_pseudo_tool_tag("music_control: \"next\""));
        assert!(is_pseudo_tool_tag("avatar_action(\"dance\")"));
        assert!(!is_pseudo_tool_tag("happy"));
        assert!(!is_pseudo_tool_tag("привет друг"));
        let segs = parse_segments("Смотри [play_music: \"волна энергия\"] вот так.");
        let joined: String = segs
            .into_iter()
            .filter_map(|s| match s {
                Segment::Speech { text, .. } => Some(text),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(joined, "Смотри вот так.");
    }
}
