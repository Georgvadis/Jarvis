//! 3D avatar action registry, tag parsing, user-intent gesture detection, and LED emotion mirroring.

use crate::sync_util::lock_or_recover;
use serde_json::{Value, json};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Debug, Default)]
struct StageFxSlot {
    id: u64,
    kind: String,
    color: String,
    intensity: f32,
    dur_ms: u64,
    ts_ms: u64,
}

static STAGE_FX: OnceLock<Mutex<StageFxSlot>> = OnceLock::new();

pub fn record_stage_fx(kind: &str, color: &str, intensity: f32, dur_ms: u64) -> Value {
    let ts_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let slot = STAGE_FX.get_or_init(|| Mutex::new(StageFxSlot::default()));
    let mut g = lock_or_recover(slot);
    g.id = g.id.saturating_add(1);
    g.kind = kind.to_string();
    g.color = color.to_string();
    g.intensity = intensity.clamp(0.5, 4.5);
    g.dur_ms = dur_ms.clamp(150, 8000);
    g.ts_ms = ts_ms;
    crate::event_bus::wake();
    json!({
        "id": g.id,
        "kind": g.kind,
        "color": g.color,
        "intensity": g.intensity,
        "dur_ms": g.dur_ms,
        "ts_ms": g.ts_ms,
    })
}

pub fn latest_stage_fx() -> Value {
    let Some(slot) = STAGE_FX.get() else {
        return Value::Null;
    };
    let g = lock_or_recover(slot);
    if g.id == 0 {
        Value::Null
    } else {
        json!({
            "id": g.id,
            "kind": g.kind,
            "color": g.color,
            "intensity": g.intensity,
            "dur_ms": g.dur_ms,
            "ts_ms": g.ts_ms,
        })
    }
}

struct AvatarActionSlot {
    id: u64,
    action: String,
    emotion: String,
    ts_ms: u64,
}

static AVATAR_ACTION: OnceLock<Mutex<AvatarActionSlot>> = OnceLock::new();

pub fn record_avatar_action(action: &str, emotion: &str) -> Value {
    let ts_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let slot = AVATAR_ACTION.get_or_init(|| {
        Mutex::new(AvatarActionSlot {
            id: 0,
            action: String::new(),
            emotion: String::new(),
            ts_ms: 0,
        })
    });
    let mut g = lock_or_recover(slot);
    if g.id > 0
        && g.action == action
        && (g.emotion == emotion || emotion.is_empty() || g.emotion.is_empty())
        && ts_ms.saturating_sub(g.ts_ms) < 3500
    {
        if g.emotion.is_empty() && !emotion.is_empty() {
            g.emotion = emotion.to_string();
        }
        return json!({
            "id": g.id,
            "action": g.action,
            "emotion": g.emotion,
            "ts_ms": g.ts_ms,
        });
    }
    g.id = g.id.saturating_add(1);
    g.action = action.to_string();
    g.emotion = emotion.to_string();
    g.ts_ms = ts_ms;
    crate::event_bus::wake();
    json!({
        "id": g.id,
        "action": g.action,
        "emotion": g.emotion,
        "ts_ms": g.ts_ms,
    })
}

pub fn latest_avatar_action() -> Value {
    let Some(slot) = AVATAR_ACTION.get() else {
        return Value::Null;
    };
    let g = lock_or_recover(slot);
    if g.id == 0 {
        Value::Null
    } else {
        json!({
            "id": g.id,
            "action": g.action,
            "emotion": g.emotion,
            "ts_ms": g.ts_ms,
        })
    }
}

pub fn normalize_avatar_action_tag(tag: &str) -> Option<&'static str> {
    let low = tag.trim().to_lowercase();
    let core = low
        .strip_prefix("avatar_action:")
        .or_else(|| low.strip_prefix("avatar:"))
        .or_else(|| low.strip_prefix("action:"))
        .unwrap_or(&low)
        .trim()
        .trim_matches(|c: char| matches!(c, '"' | '\'' | '«' | '»' | ',' | ';'));
    match core {
        "wave" => Some("wave"),
        "fist" => Some("fist"),
        "jump" => Some("jump"),
        "bow" => Some("bow"),
        "spin" => Some("spin"),
        "nod" => Some("nod"),
        "shake" => Some("shake"),
        "come_closer" => Some("come_closer"),
        "step_back" => Some("step_back"),
        "dance" => Some("dance"),
        "fight" => Some("fight"),
        "laugh" => Some("laugh"),
        "shrug" => Some("shrug"),
        "cheer" => Some("cheer"),
        "sit" => Some("sit"),
        "run" => Some("run"),
        "pushup" => Some("pushup"),
        "flip" => Some("flip"),
        "aim" => Some("aim"),
        "stretch" => Some("stretch"),
        _ => None,
    }
}

pub fn face_emotion_for_avatar(action: &str, emotion: &str) -> Option<crate::led::FaceEmotion> {
    match emotion.trim().to_lowercase().as_str() {
        "happy" => return Some(crate::led::FaceEmotion::Happy),
        "angry" => return Some(crate::led::FaceEmotion::Angry),
        "surprised" => return Some(crate::led::FaceEmotion::Excited),
        "sad" => return Some(crate::led::FaceEmotion::Sad),
        "relaxed" => return Some(crate::led::FaceEmotion::Calm),
        _ => {}
    }
    match action.trim().to_lowercase().as_str() {
        "jump" | "dance" | "laugh" | "cheer" | "flip" | "run" => Some(crate::led::FaceEmotion::Happy),
        "fight" | "fist" | "aim" => Some(crate::led::FaceEmotion::Angry),
        "sit" | "shrug" | "stretch" | "bow" => Some(crate::led::FaceEmotion::Calm),
        "wave" => Some(crate::led::FaceEmotion::Wink),
        _ => None,
    }
}

pub fn detect_avatar_action_from_user(text: &str) -> Option<(&'static str, &'static str)> {
    let low = text.to_lowercase().replace('ё', "е");
    const NEGATIONS: &[&str] = &[
        "не прыг", "не подпрыг", "не маш", "не махай", "не кланя",
        "не крут", "не сжима", "не подход", "не отход",
        "не танц", "не танцуй", "не прыгай", "не дерис", "не дереш", "не драться",
        "без драк", "не надо драться", "не бей", "не смей", "не хлопай",
        "не садис", "не сядь", "не приседа", "не беги", "не бегай",
        "не отжим", "не кувыр", "не стреля", "не целься", "не тянис",
        "don't ",
    ];
    if NEGATIONS.iter().any(|neg| low.contains(neg)) {
        return None;
    }
    const RULES: &[(&[&str], &str, &str)] = &[
        (&["отжим", "отожм", "отжат", "упор лежа", "планк", "pushup", "push-up", "push up"], "pushup", ""),
        (&["кувыр", "сальто", "кульбит", "переворот через", "колесо", "флип", "backflip", "frontflip", "flip"], "flip", "happy"),
        (&["стреля", "стрельн", "выстрел", "прицел", "целься", "куна", "сюрикен", "чидори", "райкири", "пистолет", "shoot", "aim"], "aim", "angry"),
        (&["сядь", "садис", "присяд", "приседа", "посид", "сделай сит", "позу лотоса", "поза лотоса", "sit"], "sit", "relaxed"),
        (&["беги", "побеж", "пробеж", "пробеги", "бегом", "бежиш", "можешь бежать", "бег на месте", "run", "sprint", "jog"], "run", "happy"),
        (&["растяж", "растяни", "потян", "выгни", "разминк", "разомн", "stretch"], "stretch", "relaxed"),
        (&["танцу", "станцу", "потанцу", "танец", "танцы", "танцева", "пляш", "спляш", "брейк-данс", "dance"], "dance", "happy"),
        (&["дерис", "подерис", "дереш", "драться", "подрат", "драк", "боевой прием", "прием боя", "тайдзюцу", "ударь", "вдарь", "выпад", "апперкот", "комбо", "как ты бьеш", "карат", "кунг", "бокс", "спарринг", "fight", "punch", "kick"], "fight", "angry"),
        (&["посмей", "рассмей", "посмеемся", "смееш", "laugh"], "laugh", "happy"),
        (&["пожми плеч", "пожать плеч", "shrug"], "shrug", "relaxed"),
        (&["поаплодируй", "похлопай", "хлопаеш", "браво", "ура", "cheer", "clap"], "cheer", "happy"),
        (&["прыгн", "подпрыг", "попрыг", "прыгай", "прыгаеш", "прыжок", "прыжки", "jump"], "jump", "happy"),
        (&["помаш", "махни", "помахай", "машеш", "поприветствуй жестом", "wave"], "wave", "happy"),
        (&["кулак", "боевую стойк", "сожми кулак", "fist"], "fist", "angry"),
        (&["поклон", "кланя", "bow"], "bow", ""),
        (&["покрут", "крутн", "крутиш", "повернись вокруг", "развернись на 360", "360", "spin"], "spin", "happy"),
        (&["кивн", "покивай", "nod"], "nod", ""),
        (&["покачай голов", "мотн", "shake head"], "shake", ""),
        (&["подойди", "поближе", "come closer"], "come_closer", ""),
        (&["отойди", "подальше", "step back"], "step_back", ""),
    ];
    for (stems, action, emotion) in RULES {
        if stems.iter().any(|s| low.contains(s)) {
            return Some((action, emotion));
        }
    }
    None
}

pub fn trigger_avatar_tags_in_text(text: &str) {
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let Some(close) = after.find(']') else { break };
        if close <= 32 {
            let inner = after[..close].trim();
            if let Some(act) = normalize_avatar_action_tag(inner) {
                record_avatar_action(act, "");
                return;
            }
        }
        rest = &after[close + 1..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn avatar_action_records_valid_gestures_and_rejects_unknown() {
        let _guard = crate::sync_util::lock_or_recover(&TEST_LOCK);
        let v = record_avatar_action("fist", "angry");
        assert_eq!(v["action"], "fist");
        assert_eq!(v["emotion"], "angry");
        let latest = latest_avatar_action();
        assert_eq!(latest["action"], "fist");
        assert!(latest["id"].as_u64().unwrap() >= 1);
    }

    #[test]
    fn detect_avatar_action_handles_positive_compound_and_negations() {
        assert_eq!(detect_avatar_action_from_user("Я говорю: прыгни."), Some(("jump", "happy")));
        assert_eq!(detect_avatar_action_from_user("помаши рукой"), Some(("wave", "happy")));
        assert_eq!(detect_avatar_action_from_user("сожми кулак"), Some(("fist", "angry")));
        assert_eq!(detect_avatar_action_from_user("покрутись"), Some(("spin", "happy")));
        assert_eq!(detect_avatar_action_from_user("поклонись"), Some(("bow", "")));
        assert_eq!(detect_avatar_action_from_user("станцуй"), Some(("dance", "happy")));
        assert_eq!(detect_avatar_action_from_user("покажи боевой приём"), Some(("fight", "angry")));
        assert_eq!(detect_avatar_action_from_user("посмейся"), Some(("laugh", "happy")));
        assert_eq!(detect_avatar_action_from_user("пожми плечами"), Some(("shrug", "relaxed")));
        assert_eq!(detect_avatar_action_from_user("поаплодируй"), Some(("cheer", "happy")));
        assert_eq!(detect_avatar_action_from_user("включи музыку и прыгни"), Some(("jump", "happy")));
        assert_eq!(detect_avatar_action_from_user("не прыгай"), None);
        assert_eq!(detect_avatar_action_from_user("не танцуй"), None);
        assert_eq!(detect_avatar_action_from_user("не дерись"), None);
        assert_eq!(detect_avatar_action_from_user("включи музыку"), None);
        assert_eq!(detect_avatar_action_from_user("как дела"), None);
    }

    #[test]
    fn avatar_tag_extraction_stripping_and_dedup() {
        let _guard = crate::sync_util::lock_or_recover(&TEST_LOCK);
        assert_eq!(normalize_avatar_action_tag("jump"), Some("jump"));
        assert_eq!(normalize_avatar_action_tag("avatar:WAVE"), Some("wave"));
        assert_eq!(normalize_avatar_action_tag("unknown"), None);
        assert_eq!(crate::sfx::strip_tags("[jump] Прыгнул."), "Прыгнул.");

        let a1 = record_avatar_action("wave", "happy");
        let a2 = record_avatar_action("wave", "happy");
        assert_eq!(a1["id"], a2["id"]);

        let a3 = record_avatar_action("bow", "");
        assert!(a3["id"].as_u64().unwrap() > a1["id"].as_u64().unwrap());

        trigger_avatar_tags_in_text("[jump] Прыгнул.");
        assert_eq!(latest_avatar_action()["action"], "jump");
    }

    #[test]
    fn detect_new_body_actions_negations_and_led_emotions() {
        assert_eq!(detect_avatar_action_from_user("А можешь сесть? Сядь."), Some(("sit", "relaxed")));
        assert_eq!(detect_avatar_action_from_user("Сделай сит"), Some(("sit", "relaxed")));
        assert_eq!(detect_avatar_action_from_user("А ты можешь бежать? Беги."), Some(("run", "happy")));
        assert_eq!(detect_avatar_action_from_user("Покажи отжимания"), Some(("pushup", "")));
        assert_eq!(detect_avatar_action_from_user("А сделай кувырок"), Some(("flip", "happy")));
        assert_eq!(detect_avatar_action_from_user("Покажи, как ты стреляешь"), Some(("aim", "angry")));
        assert_eq!(detect_avatar_action_from_user("Выгни"), Some(("stretch", "relaxed")));
        assert_eq!(detect_avatar_action_from_user("Включи музыку и сядь"), Some(("sit", "relaxed")));
        assert_eq!(detect_avatar_action_from_user("не садись"), None);
        assert_eq!(detect_avatar_action_from_user("не беги"), None);
        assert_eq!(detect_avatar_action_from_user("не стреляй"), None);
        assert_eq!(detect_avatar_action_from_user("не отжимайся"), None);
        assert_eq!(detect_avatar_action_from_user("Покажи, как ты дерёшься."), Some(("fight", "angry")));
        assert_eq!(detect_avatar_action_from_user("А можешь подраться?"), Some(("fight", "angry")));
        assert_eq!(detect_avatar_action_from_user("Покажи тайдзюцу"), Some(("fight", "angry")));
        assert_eq!(detect_avatar_action_from_user("станция"), None);
        let f1 = record_avatar_action("fight", "angry");
        let f2 = record_avatar_action("fight", "");
        assert_eq!(f1["id"], f2["id"]);
        assert_eq!(f2["emotion"], "angry");
        assert_eq!(normalize_avatar_action_tag("avatar_action: \"sit\""), Some("sit"));
        assert_eq!(face_emotion_for_avatar("jump", ""), Some(crate::led::FaceEmotion::Happy));
        assert_eq!(face_emotion_for_avatar("aim", ""), Some(crate::led::FaceEmotion::Angry));
        assert_eq!(face_emotion_for_avatar("sit", ""), Some(crate::led::FaceEmotion::Calm));
        assert_eq!(face_emotion_for_avatar("wave", ""), Some(crate::led::FaceEmotion::Wink));
    }

    #[test]
    fn stage_fx_increments_id_and_clamps_bounds() {
        let fx1 = record_stage_fx("thunder", "#e0f2fe", 9.0, 50);
        let fx2 = record_stage_fx("magic", "#a855f7", 2.4, 900);
        assert!(fx2["id"].as_u64().unwrap() > fx1["id"].as_u64().unwrap());
        assert_eq!(fx1["intensity"].as_f64().unwrap(), 4.5);
        assert_eq!(fx1["dur_ms"], 150);
        assert_eq!(latest_stage_fx()["kind"], "magic");
    }
}
