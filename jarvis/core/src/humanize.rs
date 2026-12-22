//! Живые реплики для быстрых команд: ротация формулировок, характер профиля, ночной тон, короткие «филлеры».

use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersonaStyle {
    Feminine,
    Playful,
    Default,
}

static NEXT_IDX: AtomicUsize = AtomicUsize::new(0);

fn pick(items: &[&'static str]) -> &'static str {
    let i = NEXT_IDX.fetch_add(1, Ordering::Relaxed);
    items[i % items.len()]
}

pub fn detect_persona(profile_name: &str, instructions: &str) -> PersonaStyle {
    let hay = format!("{profile_name} {instructions}").to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| hay.contains(w));
    if has(&["рюк", "ryuk", "сарка", "иронич", "шутлив", "дерзк"]) {
        PersonaStyle::Playful
    } else if has(&[
        "аянами", "ayanami", "рей", "rei", "она ", "девушк", "женск", "помощниц", "подруг", "мила", "тёплая", "теплая",
    ]) {
        PersonaStyle::Feminine
    } else {
        PersonaStyle::Default
    }
}

/// Ночь: 23:00–06:59.
pub fn is_night_hour(hour: i8) -> bool {
    !(7..23).contains(&hour)
}

pub fn yandex_music_reply(clean_query: &str, profile_name: &str, instructions: &str, is_night: bool) -> String {
    let q = crate::tools::clean_yandex_music_query(clean_query);
    let persona = detect_persona(profile_name, instructions);
    if q.is_empty()
        || matches!(
            q.as_str(),
            "музыку" | "музыка" | "какую нибудь музыку" | "какую-нибудь музыку"
        )
    {
        let t = if is_night {
            pick(&["Тихо включаю Яндекс Музыку.", "Ставлю Яндекс Музыку, отдыхай."])
        } else if persona == PersonaStyle::Playful {
            pick(&["Окей, запускаю Яндекс Музыку.", "Погнали, включаю Яндекс Музыку."])
        } else {
            pick(&["Включаю Яндекс Музыку.", "Ставлю Яндекс Музыку.", "Уже включаю Яндекс Музыку."])
        };
        return t.to_string();
    }
    let t = if is_night {
        pick(&["Тихо включаю: {q}.", "Ставлю {q}, приятного отдыха."])
    } else if persona == PersonaStyle::Playful {
        pick(&["Погнали — ставлю {q}.", "Лови: {q}.", "Уже кручу в Яндекс Музыке: {q}."])
    } else {
        pick(&["Включаю в Яндекс Музыке: {q}.", "Ставлю: {q}.", "Уже включаю: {q}.", "Запускаю в Яндекс Музыке: {q}."])
    };
    t.replace("{q}", &q)
}

fn extract_title(raw: &str) -> Option<String> {
    for p in [
        "В YouTube Music не нашлось, поэтому включил в Яндекс Музыке:",
        "Включил понравившиеся с YouTube:",
        "Включил плейлист с YouTube:",
        "Включил в Яндекс Музыке:",
        "Включил в YouTube Music:",
        "Включил с YouTube:",
    ] {
        if let Some(rest) = raw.strip_prefix(p) {
            let t = rest.trim().trim_end_matches('.').trim();
            return (!t.is_empty()).then(|| t.to_string());
        }
    }
    let rest = raw.strip_prefix("Включил «")?;
    let t = rest.split_once('»').map(|(t, _)| t).unwrap_or(rest).trim();
    (!t.is_empty()).then(|| t.to_string())
}

pub fn music_start_reply(raw: &str, profile_name: &str, instructions: &str, is_night: bool) -> String {
    if raw.starts_with("Не получилось:") || raw.starts_with("Ошибка") || raw.contains('?') {
        return raw.to_string();
    }
    let Some(title) = extract_title(raw) else {
        return raw.to_string();
    };
    let persona = detect_persona(profile_name, instructions);
    let t = if is_night {
        pick(&["Тихо включаю {title}.", "Ставлю {title}."])
    } else if persona == PersonaStyle::Playful {
        pick(&["Погнали — {title}.", "Лови {title}.", "Врубаю {title}."])
    } else {
        pick(&["Включаю {title}.", "Ставлю {title}.", "Уже запускаю {title}.", "Готово, играет {title}."])
    };
    t.replace("{title}", &title)
}

pub fn sleep_timer_reply(dur: &str, profile_name: &str, instructions: &str) -> String {
    let t = match detect_persona(profile_name, instructions) {
        PersonaStyle::Feminine => pick(&[
            "Хорошо, через {dur} тихо всё выключу.",
            "Поставила таймер сна на {dur} — потом всё тихо отключу.",
            "Договорились, через {dur} всё выключу без звука.",
        ]),
        PersonaStyle::Playful => pick(&[
            "Окей, через {dur} тихо всё вырублю.",
            "Договорились — через {dur} полная тишина.",
            "Таймер сна на {dur} есть, выключу без шума.",
        ]),
        PersonaStyle::Default => pick(&[
            "Хорошо, через {dur} тихо всё выключу.",
            "Поставил таймер сна на {dur} — отключу всё без сигнала.",
            "Договорились, через {dur} всё тихо выключу.",
        ]),
    };
    t.replace("{dur}", dur)
}

pub fn needs_wait_filler(command: &str) -> bool {
    let low = command.to_lowercase();
    [
        "экран", "посмотри", "глянь", "поищи", "найди", "погугли", "новости", "курс", "погод",
        "брифинг", "сводк", "подкаст", "дебат", "включи", "поставь",
    ]
    .iter()
    .any(|w| low.contains(w))
}

pub fn wait_filler(command: &str, profile_name: &str, instructions: &str, is_night: bool) -> &'static str {
    let low = command.to_lowercase();
    if is_night {
        return pick(&["Секунду…", "Сейчас…", "Минутку…"]);
    }
    if ["экран", "посмотри", "глянь"].iter().any(|w| low.contains(w)) {
        return pick(&["Секунду, гляну.", "Сейчас посмотрю."]);
    }
    if detect_persona(profile_name, instructions) == PersonaStyle::Playful {
        return pick(&["Щас гляну.", "Секунду…", "Дай секунду.", "Сейчас проверю."]);
    }
    pick(&["Секунду…", "Сейчас гляну.", "Минутку…", "Сейчас проверю."])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persona_detection() {
        assert_eq!(detect_persona("Аянами", ""), PersonaStyle::Feminine);
        assert_eq!(detect_persona("Рюк", ""), PersonaStyle::Playful);
        assert_eq!(detect_persona("Джарвис", ""), PersonaStyle::Default);
    }

    #[test]
    fn rotation_varies() {
        let a = sleep_timer_reply("час", "Джарвис", "");
        let b = sleep_timer_reply("час", "Джарвис", "");
        assert_ne!(a, b);
    }

    #[test]
    fn music_reply_rules() {
        assert_eq!(music_start_reply("Не получилось: нет сети", "Джарвис", "", false), "Не получилось: нет сети");
        assert_eq!(music_start_reply("Включить?", "Джарвис", "", false), "Включить?");
        let r = music_start_reply("Включил в YouTube Music: M83 — Midnight City.", "Джарвис", "", false);
        assert!(r.contains("M83 — Midnight City"), "{r}");
        assert!(!r.contains("Включил в"), "{r}");
    }

    #[test]
    fn fillers_short() {
        for night in [false, true] {
            for cmd in ["что на экране", "узнай погоду"] {
                for name in ["Рюк", "Джарвис"] {
                    let f = wait_filler(cmd, name, "", night);
                    assert!(!f.is_empty() && f.chars().count() <= 35);
                }
            }
        }
    }

    #[test]
    fn needs_wait_filler_only_for_slow_tools() {
        assert!(needs_wait_filler("что на экране"));
        assert!(needs_wait_filler("поищи новости про космос"));
        assert!(needs_wait_filler("какая погода завтра"));
        assert!(!needs_wait_filler("привет"));
        assert!(!needs_wait_filler("как дела"));
        assert!(!needs_wait_filler("расскажи историю"));
        assert!(!needs_wait_filler("что посмотреть вечером"));
    }

    #[test]
    fn night_hours() {
        assert!(is_night_hour(23) && is_night_hour(3) && !is_night_hour(7) && !is_night_hour(22));
    }
}
