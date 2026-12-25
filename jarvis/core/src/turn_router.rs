//! Shared pre-LLM turn routing, wake-prefix normalization, and prompt-hint builders
//! used by both voice (`classic_voice.rs`) and web chat (`text.rs`).

use crate::{avatar, fastcmd, led::Leds, rules, wake_profiles};

/// Consistent sleep timer duration (minutes) for bedtime stories across voice and web chat.
pub const BEDTIME_SLEEP_MIN: u64 = 15;

/// Strips the active wake word/phrase and assistant name prefix from raw user input.
pub fn normalize_user_command(raw: &str, phrase: &str, active_name: &str) -> String {
    let command = if phrase == wake_profiles::DEFAULT_PHRASE {
        raw.to_owned()
    } else {
        fastcmd::command_for_phrase(raw, phrase)
    };
    fastcmd::strip_active_wake_prefix(&command, phrase, active_name)
}

/// Immediately triggers matching 3D avatar gesture and mirrors its emotion on the speaker LEDs.
pub fn pretrigger_avatar_gesture(command: &str, leds: Option<&Leds>) -> Option<(&'static str, &'static str)> {
    let (act, emo) = avatar::detect_avatar_action_from_user(command)?;
    avatar::record_avatar_action(act, emo);
    if let Some(leds) = leds
        && let Some(fe) = avatar::face_emotion_for_avatar(act, emo)
    {
        leds.set_emotion(fe);
    }
    Some((act, emo))
}

/// Detects a request to finish an active tutor lesson.
/// Returns `Some(send_telegram)` when the user asks to end the lesson/course/tutor session.
pub fn tutor_exit_request(command: &str) -> Option<bool> {
    let low = command.trim().to_lowercase();
    let wants_off = low.contains("выключи")
        || low.contains("закончи")
        || low.contains("заверш")
        || low.contains("выйди")
        || low.contains("хватит")
        || low.contains("останови");
    let mentions_lesson = low.contains("урок")
        || low.contains("курс")
        || low.contains("блиц")
        || low.contains("обучен")
        || low.contains("репетитор")
        || low.contains("занят");
    if wants_off && mentions_lesson {
        Some(low.contains("телеграм") || low.contains("telegram"))
    } else {
        None
    }
}

/// Detects compound multi-intent user commands that should bypass single-intent
/// fast-paths and fall through to the LLM (e.g., "включи музыку и поставь таймер").
pub fn is_compound_command(command: &str) -> bool {
    let low = command.trim().to_lowercase().replace('ё', "е");
    if low.len() < 12 {
        return false;
    }
    const CONJUNCTIONS: &[&str] = &[" и ", " а потом ", " затем ", " после этого ", " и еще ", " и ещё ", " and ", " then "];
    const VERB_STEMS: &[&str] = &[
        "включ", "выключ", "постав", "завед", "добав", "созда", "удал", "отмен",
        "откро", "закро", "расскаж", "скаж", "напомн", "провер", "найд", "покаж",
        "переключ", "увелич", "уменьш", "останов", "сдела", "отправ", "запиш",
        "turn ", "set ", "play ", "stop ", "add ", "open ", "close ", "tell ", "remind ",
    ];
    for conj in CONJUNCTIONS {
        if let Some((left, right)) = low.split_once(conj) {
            let l_hit = VERB_STEMS.iter().any(|v| left.contains(v));
            let r_hit = VERB_STEMS.iter().any(|v| right.contains(v));
            if l_hit && r_hit {
                return true;
            }
        }
    }
    false
}

/// Builds the per-turn dynamic system prompt hints shared by voice and web chat.
pub fn build_turn_hints(
    is_bedtime: bool,
    is_whisper: bool,
    expressive_mode: bool,
    has_3d_avatar: bool,
    is_night: bool,
) -> String {
    let mut hint = if is_bedtime {
        "\n[Режим «История на ночь»: расскажи тёплую, уютную, атмосферную и законченную историю перед сном. Если хозяин просит большую или длинную сказку — не торопись, раскрой сюжет подробно и образно (15–25 плавных предложений), без Markdown и без вопросов в конце.]"
    } else if is_whisper {
        "\n[Хозяин говорит шёпотом — ответь максимально коротко, тихо и спокойно.]"
    } else if expressive_mode {
        if has_3d_avatar {
            "\n[Ставь уместные теги эмоций [happy], [wink], [sarcastic], [curious], [excited], [surprised], [sad], [angry], [whisper], [calm] в начале фраз, чтобы живая мимика и взгляд синхронно отыгрывали твоё настроение.]"
        } else {
            "\n[Ставь уместные теги эмоций [happy], [wink], [sarcastic], [curious], [excited], [surprised], [sad], [angry], [whisper], [calm] перед предложениями, а при показе эмоций ставь нужный тег перед каждой фразой.]"
        }
    } else {
        ""
    }
    .to_string();

    if has_3d_avatar {
        hint.push_str(rules::AVATAR_3D_RULES);
    }
    if is_night && !is_bedtime && !is_whisper {
        hint.push_str("\n[Сейчас глубокая ночь — отвечай спокойнее, мягче и короче, без лишней суеты.]");
    }
    hint
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_user_command_strips_active_prefix() {
        let cmd = normalize_user_command("Какаши, покажи как дерёшься", "Какаши", "Какаши");
        assert!(cmd.to_lowercase().contains("покажи"));
        assert!(!cmd.to_lowercase().starts_with("какаши"));
    }

    #[test]
    fn tutor_exit_request_detects_end_and_telegram_flag() {
        assert_eq!(tutor_exit_request("Закончи урок"), Some(false));
        assert_eq!(tutor_exit_request("Заверши занятие и скинь в телеграм"), Some(true));
        assert_eq!(tutor_exit_request("Продолжай урок"), None);
        assert_eq!(tutor_exit_request("Выключи музыку"), None);
    }

    #[test]
    fn build_turn_hints_respects_3d_avatar_night_and_bedtime() {
        let normal_3d = build_turn_hints(false, false, true, true, true);
        assert!(normal_3d.contains("avatar_action"));
        assert!(normal_3d.contains("глубокая ночь"));
        assert!(!normal_3d.contains("История на ночь"));

        let bedtime = build_turn_hints(true, false, true, false, true);
        assert!(bedtime.contains("История на ночь"));
        assert!(!bedtime.contains("глубокая ночь"));
        assert!(!bedtime.contains("avatar_action"));

        let whisper = build_turn_hints(false, true, true, false, true);
        assert!(whisper.contains("шёпотом"));
        assert!(!whisper.contains("глубокая ночь"));
    }

    #[test]
    fn is_compound_command_guards_multi_intent_without_false_positives() {
        assert!(is_compound_command("включи музыку и поставь таймер на 10 минут"));
        assert!(is_compound_command("выключи свет а потом расскажи сказку"));
        assert!(is_compound_command("добавь воду в покупки и скажи сколько времени"));
        assert!(is_compound_command("turn on the light and set a timer"));
        // Single-intent titles / phrases must NOT be misclassified as compound commands.
        assert!(!is_compound_command("включи Мастер и Маргарита"));
        assert!(!is_compound_command("поставь рок и джаз"));
        assert!(!is_compound_command("включи свет в спальне"));
        assert!(!is_compound_command("привет как дела"));
    }
}
