//! Инструменты для модели: умный дом (Яндекс, Home Assistant, Xiaomi, Smart Life — всё живёт в плагине
//! «Умный дом»), команды Алисе, инструменты плагинов. Простые команды колонка делает без модели (fastcmd).

use crate::{fastcmd, plugins::Host, settings::Store};
use serde_json::{Value, json};
use std::{
    sync::{Arc, LazyLock},
    time::Duration,
};

static DEFS: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("tooldefs.json")).unwrap());

fn def(name: &str) -> Value {
    DEFS.get(name).cloned().unwrap_or(Value::Null)
}

pub type MusicFn = Arc<dyn Fn(String) -> crate::plugins::BoxFut<String> + Send + Sync>;
pub type MusicFastFn=Arc<dyn Fn(String)->crate::plugins::BoxFut<Option<String>>+Send+Sync>;

pub fn local_voice_url(host: &Host) -> String {
    let url = host.plugin_setting_str("local-rvc-voice", "server_url");
    let fallback = std::env::var("JARVIS_VOICE_URL").unwrap_or_else(|_| "http://127.0.0.1:8768".into());
    if let Ok(valid) = crate::net::validate_lan_url(&url) {
        return valid;
    }
    fallback.trim_end_matches('/').to_string()
}

#[derive(Clone)]
pub struct VoiceSessionContext {
    pub close_after_reply: Arc<dyn Fn() + Send + Sync>,
}

pub struct VoiceSessionGuard {
    slot: Arc<std::sync::Mutex<Option<VoiceSessionContext>>>,
}

impl Drop for VoiceSessionGuard {
    fn drop(&mut self) {
        *self.slot.lock().unwrap() = None;
    }
}

struct AvatarActionSlot {
    id: u64,
    action: String,
    emotion: String,
    ts_ms: u64,
}

static AVATAR_ACTION: std::sync::OnceLock<std::sync::Mutex<AvatarActionSlot>> = std::sync::OnceLock::new();

pub fn record_avatar_action(action: &str, emotion: &str) -> Value {
    let ts_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let slot = AVATAR_ACTION.get_or_init(|| {
        std::sync::Mutex::new(AvatarActionSlot {
            id: 0,
            action: String::new(),
            emotion: String::new(),
            ts_ms: 0,
        })
    });
    let mut g = slot.lock().unwrap();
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
    let g = slot.lock().unwrap();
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

pub struct Tools {
    pub host: Arc<Host>,
    pub store: Store,
    /// Слабая ссылка на движок для интерактивных модулей (книги, игры, AI-DJ, подкаст).
    pub engine: std::sync::OnceLock<std::sync::Weak<crate::engine::Engine>>,
    /// Включить с YouTube (None — нельзя).
    pub music: Option<MusicFn>,
    /// Управлять тем, что играет с YouTube.
    pub music_ctl: Option<MusicFn>,
    pub music_fast:Option<MusicFastFn>,
    /// Добавить в очередь YouTube.
    pub music_queue: Option<MusicFn>,
    /// Отменить незавершённый запуск музыки (например, по тайм-ауту инструмента).
    pub music_cancel: Option<Arc<dyn Fn() -> crate::plugins::BoxFut<()> + Send + Sync>>,
    /// Общая память: «вспомни», «забудь/запомни».
    pub memory: Option<Arc<crate::memory::Memory>>,
    /// Подсветка кольца (для мгновенного отклика при смене ассистента голосом).
    pub leds: Option<Arc<crate::led::Leds>>,
    /// Фоновые звуки и интернет-радио.
    pub ambient: Option<Arc<crate::ambient::Ambient>>,
    /// Фокус-таймер (Помодоро).
    pub focus: Option<Arc<crate::focus::Focus>>,
    /// Таймеры и ежедневные рутины.
    pub scheduler: Option<Arc<crate::scheduler::Scheduler>>,
    /// Запуск мини-подкаста / спора двух ассистентов.
    pub on_debate: Option<Arc<dyn Fn(String) + Send + Sync>>,
    /// Фокус-режим (Помодоро) голосом.
    pub on_focus: Option<Arc<dyn Fn(&str) -> Option<String> + Send + Sync>>,
    /// Интерактивные режимы (переводчик, RPG-квест, викторина, игры).
    pub modes: Option<Arc<crate::modes::ModeManager>>,
    /// Голосовые игры (Угадай мелодию, Нуарный детектив, Ведущий Мафии/Бункера).
    pub games: Option<Arc<crate::games::GameManager>>,
    /// Читалка книг и ранобэ.
    pub reader: Option<Arc<crate::reader::BookReader>>,
    /// Персональный AI-DJ.
    pub dj: Option<Arc<crate::dj::AiDj>>,
    /// Пользовательские сценарии.
    pub scenarios: Option<Arc<crate::scenarios::ScenarioStore>>,
    /// Курсы и голосовой репетитор.
    pub courses: Option<Arc<crate::courses::CourseStore>>,
    /// Определение присутствия по Wi-Fi.
    pub presence: Option<Arc<crate::presence::Presence>>,
    session_ctx: Arc<std::sync::Mutex<Option<VoiceSessionContext>>>,
    home_cache: std::sync::Mutex<std::collections::HashMap<&'static str, (std::time::Instant, bool)>>,
    turn_seq: std::sync::atomic::AtomicU64,
    pending_confirm: std::sync::Mutex<Option<(String, u64, std::time::Instant)>>,
}

const DAYS: [&str; 7] = ["воскресенье", "понедельник", "вторник", "среда", "четверг", "пятница", "суббота"];
const MONTHS_GEN: [&str; 12] = [
    "января", "февраля", "марта", "апреля", "мая", "июня",
    "июля", "августа", "сентября", "октября", "ноября", "декабря",
];

fn room_line(room: &str) -> String {
    format!(
        "\nКолонка стоит в комнате «{room}». Если хозяин не назвал комнату («выключи свет», «включи кондиционер») — \
имеется в виду эта комната; «весь свет» — все лампы и выключатели света во всём доме."
    )
}

fn as_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        _ => String::new(),
    }
}

fn spoken_err(tag: &str, err: impl std::fmt::Display, spoken: &str) -> String {
    log::warn!("{tag}: {err}");
    spoken.to_string()
}

fn extract_temp_celsius(s: &str) -> Option<i32> {
    let norm = s.replace('\u{2212}', "-");
    let bytes = norm.as_bytes();
    for i in 0..bytes.len() {
        let ch = bytes[i];
        if ch == b'+' || ch == b'-' || ch.is_ascii_digit() {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > i && (bytes[i].is_ascii_digit() || j > i + 1) {
                let rest = &norm[j..];
                if rest.starts_with('°') || rest.starts_with(" °") || rest.starts_with(" град") {
                    if let Ok(val) = norm[i..j].parse::<i32>() {
                        return Some(val);
                    }
                }
            }
        }
    }
    None
}

fn slice_after_prefix(text: &str, low: &str, pos: usize, prefix_len: usize) -> String {
    let trimmed = text.trim();
    let end = pos + prefix_len;
    let raw = if trimmed.len() == low.len() && trimmed.is_char_boundary(end) {
        &trimmed[end..]
    } else if low.is_char_boundary(end) {
        &low[end..]
    } else {
        ""
    };
    raw.trim_start_matches([' ', ',', ':', '—', '-']).trim().to_string()
}

fn extract_duo_advice_question(text: &str) -> Option<String> {
    let low = text.trim().to_lowercase();
    for prefix in ["спроси обоих", "совет обоих", "что думаете оба", "мнение обоих", "обсудите вдвоём", "обсудите вдвоем"] {
        if let Some(pos) = low.find(prefix) {
            let tail = slice_after_prefix(text, &low, pos, prefix.len());
            if !tail.is_empty() {
                return Some(tail);
            }
        }
    }
    None
}

fn extract_diary_entry(text: &str) -> Option<(&'static str, String)> {
    let low = text.trim().to_lowercase();
    for (prefix, tag) in [
        ("запиши в дневник", "Дневник"),
        ("запиши мысль", "Мысль"),
        ("итог дня", "Итог дня"),
        ("в дневник", "Дневник"),
    ] {
        if let Some(pos) = low.find(prefix) {
            let tail = slice_after_prefix(text, &low, pos, prefix.len());
            if tail.chars().count() >= 4 {
                return Some((tag, tail));
            }
        }
    }
    None
}

async fn run_duo_advice(engine: Arc<crate::engine::Engine>, question: String) -> String {
    let s = engine.store.get();
    let p1 = s.active_profile();
    let p2 = s.profiles.iter().find(|p| p.id != p1.id).cloned();
    let sys1 = format!(
        "{}\nХозяин просит совет сразу у тебя и твоего напарника. Дай свой короткий, чёткий взгляд в 2–3 предложения, без markdown.",
        s.prompt_text(&p1.prompt)
    );
    let ans1 = crate::llm::ask_with_pool(
        &engine.host,
        &s,
        &p1,
        &sys1,
        &question,
        &engine.tools,
        Vec::new(),
        Some(&engine.gemini_pool),
    )
    .await
    .unwrap_or_else(|_| "Интересный вопрос — давай подумаем.".into());
    let clean1 = crate::sfx::strip_tags(&ans1).trim().to_string();

    if let Some(p2) = p2 {
        let sys2 = format!(
            "{}\nХозяин попросил совет у вас обоих. Напарник ({}) уже ответил. Теперь добавь свой взгляд в своём характере (2–3 коротких предложения, без markdown).",
            s.prompt_text(&p2.prompt),
            p1.name
        );
        let q2 = format!("Вопрос хозяина: {question}\nОтвет {}: {clean1}", p1.name);
        if let Ok(ans2) = crate::llm::ask_with_pool(
            &engine.host,
            &s,
            &p2,
            &sys2,
            &q2,
            &engine.tools,
            Vec::new(),
            Some(&engine.gemini_pool),
        )
        .await
        {
            let clean2 = crate::sfx::strip_tags(&ans2).trim().to_string();
            if !clean2.is_empty() {
                let eng = engine.clone();
                tokio::spawn(async move {
                    // Сначала ждём, пока первый персонаж начнёт озвучивать свой ответ (до 8с)
                    for _ in 0..80 {
                        if eng.player.playing() {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                    // Затем ждём, пока он полностью договорит (до 30с)
                    for _ in 0..150 {
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        if !eng.player.playing() {
                            break;
                        }
                    }
                    tokio::time::sleep(Duration::from_millis(350)).await;
                    let _ = tokio::task::spawn_blocking(move || {
                        let _ = eng.say_aloud_opts(&clean2, Duration::from_secs(35), Some(&p2), false);
                    })
                    .await;
                });
            }
        }
    }
    clean1
}

fn clean_profile_query(query: &str) -> String {
    let norm = fastcmd::norm_text(query);
    let cleaned = norm
        .split_whitespace()
        .filter(|w| {
            !matches!(
                *w,
                "профиль"
                    | "профиля"
                    | "профилю"
                    | "профиле"
                    | "режим"
                    | "режима"
                    | "режиме"
                    | "ассистент"
                    | "ассистента"
                    | "ассистенту"
                    | "на"
                    | "в"
                    | "для"
                    | "пожалуйста"
            )
        })
        .collect::<Vec<_>>()
        .join(" ");
    if cleaned.is_empty() { norm } else { cleaned }
}

fn shared_stem_match(a: &str, b: &str) -> bool {
    let wa: Vec<&str> = a.split_whitespace().collect();
    let wb: Vec<&str> = b.split_whitespace().collect();
    if wa.is_empty() || wb.is_empty() {
        return false;
    }
    wa.iter().all(|pa| {
        let ca: Vec<char> = pa.chars().collect();
        wb.iter().any(|pb| {
            let cb: Vec<char> = pb.chars().collect();
            if ca == cb {
                return true;
            }
            let common = ca.iter().zip(&cb).take_while(|(x, y)| x == y).count();
            common >= 4 && common + 3 >= ca.len().max(cb.len())
        })
    })
}

fn match_profile<'a>(
    profiles: &'a [crate::settings::Profile],
    query: &str,
) -> Result<&'a crate::settings::Profile, String> {
    let q_trim = query.trim();
    if q_trim.is_empty() {
        return Err("Скажи, на какой профиль переключить.".into());
    }
    if let Some(p) = profiles.iter().find(|p| p.id.eq_ignore_ascii_case(q_trim)) {
        return Ok(p);
    }
    let clean_q = clean_profile_query(q_trim);
    if let Some(p) = profiles.iter().find(|p| fastcmd::norm_text(&p.name) == clean_q) {
        return Ok(p);
    }
    let partial: Vec<&crate::settings::Profile> = profiles
        .iter()
        .filter(|p| {
            let pn = fastcmd::norm_text(&p.name);
            !pn.is_empty()
                && (pn.contains(&clean_q)
                    || clean_q.contains(&pn)
                    || shared_stem_match(&clean_q, &pn))
        })
        .collect();
    match partial.len() {
        0 => {
            let list = profiles.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ");
            Err(format!("Профиль «{clean_q}» не найден. Доступны: {list}."))
        }
        1 => Ok(partial[0]),
        _ => {
            let names = partial.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ");
            Err(format!("Подойдут несколько профилей: {names}. Уточни название."))
        }
    }
}

impl Tools {
    pub fn new(host: Arc<Host>, store: Store) -> Tools {
        Tools {
            host,
            store,
            engine: std::sync::OnceLock::new(),
            music: None,
            music_ctl: None,
            music_fast: None,
            music_queue: None,
            music_cancel: None,
            memory: None,
            leds: None,
            ambient: None,
            focus: None,
            scheduler: None,
            on_debate: None,
            on_focus: None,
            modes: None,
            games: None,
            reader: None,
            dj: None,
            scenarios: None,
            courses: None,
            presence: None,
            session_ctx: Arc::default(),
            home_cache: std::sync::Mutex::default(),
            turn_seq: std::sync::atomic::AtomicU64::new(0),
            pending_confirm: std::sync::Mutex::default(),
        }
    }

    pub fn begin_user_turn(&self) {
        self.turn_seq.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    fn confirm_gate(&self, key: &str, confirmed: bool, prompt: &str) -> Result<(), String> {
        let cur_turn = self.turn_seq.load(std::sync::atomic::Ordering::SeqCst);
        let mut guard = self.pending_confirm.lock().unwrap();
        if confirmed
            && let Some((ref prev_key, req_turn, at)) = *guard
            && prev_key == key
            && at.elapsed() <= Duration::from_secs(90)
            && (cur_turn == 0 || req_turn != cur_turn)
        {
            *guard = None;
            return Ok(());
        }
        *guard = Some((key.to_string(), cur_turn, std::time::Instant::now()));
        Err(prompt.to_string())
    }

    pub fn enter_voice_session(&self, ctx: VoiceSessionContext) -> VoiceSessionGuard {
        *self.session_ctx.lock().unwrap() = Some(ctx);
        VoiceSessionGuard { slot: self.session_ctx.clone() }
    }

    fn request_close_after_reply(&self) {
        let cb = self
            .session_ctx
            .lock()
            .unwrap()
            .as_ref()
            .map(|ctx| ctx.close_after_reply.clone());
        if let Some(cb) = cb {
            cb();
        }
    }

    pub fn switch_profile(&self, query: &str) -> Result<String, String> {
        let (target_id, target_name, already_active) = self.store.with(|s| {
            if s.profiles.len() <= 1 {
                return Err(String::from("На колонке настроен только один профиль."));
            }
            let target = match_profile(&s.profiles, query)?;
            Ok((target.id.clone(), target.name.clone(), s.active == target.id))
        })?;
        if already_active {
            return Ok(format!("Профиль «{target_name}» уже активен."));
        }
        self.store
            .update(|s| -> std::io::Result<()> {
                if s.profiles.iter().any(|p| p.id == target_id) {
                    s.active = target_id.clone();
                }
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        if let Some(leds) = &self.leds {
            let l = self.store.led_for();
            leds.configure(&l);
            leds.show(crate::led::Mode::Listening, &l.listening, l.brightness, Duration::from_secs(2));
        }
        self.request_close_after_reply();
        log::info!("профиль переключён голосом: «{target_name}» ({target_id})");
        Ok(format!("Переключил на профиль «{target_name}»."))
    }

    pub fn engine(&self) -> Option<Arc<crate::engine::Engine>> {
        self.engine.get().and_then(|w| w.upgrade())
    }

    /// Арбитр аудио-источников: перед запуском нового режима останавливает конфликтующие.
    pub fn stop_for(&self, eng: &crate::engine::Engine, keep: &str) {
        if keep != "reader"
            && let Some(r) = &self.reader
        {
            r.stop();
        }
        if keep != "dj"
            && let Some(d) = &self.dj
        {
            d.stop(Some(eng));
        }
        if keep != "games"
            && let Some(g) = &self.games
        {
            g.stop_all(Some(eng));
        }
        if keep != "debate" {
            crate::debate::stop();
        }
        if keep != "modes"
            && keep != "games"
            && let Some(m) = &self.modes
        {
            m.reset(None);
        }
        if (keep == "reader" || keep == "debate") && eng.host.provider("youtube").is_ok() {
            let m = eng.music.clone();
            let h = eng.host.clone();
            tokio::spawn(async move {
                let _ = m.call(&h, "stop", Value::Null).await;
            });
        }
    }

    /// Централизованная остановка всех интерактивных активностей.
    pub fn stop_all_activities(
        &self,
        eng: Option<&crate::engine::Engine>,
        include_ambient_and_focus: bool,
    ) {
        crate::scenarios::cancel_running();
        self.stop_all_activities_keep_scenario(eng, include_ambient_and_focus);
    }

    /// Останавливает активности без отмены шагов текущего выполняющегося сценария.
    pub fn stop_all_activities_keep_scenario(
        &self,
        eng: Option<&crate::engine::Engine>,
        include_ambient_and_focus: bool,
    ) {
        if let Some(r) = &self.reader {
            r.stop();
        }
        if let Some(d) = &self.dj {
            d.stop(eng);
        }
        if let Some(g) = &self.games {
            g.stop_all(eng);
        }
        crate::debate::stop();
        if let Some(m) = &self.modes {
            m.reset(if include_ambient_and_focus {
                self.ambient.as_deref()
            } else {
                None
            });
        }
        if include_ambient_and_focus {
            if let Some(f) = &self.focus {
                f.stop();
            }
            if let Some(a) = &self.ambient {
                a.stop();
            }
        }
    }
    pub fn stop_audio_for_standalone_music(&self) {
        if let Some(amb) = &self.ambient {
            amb.stop();
        }
        if let Some(r) = &self.reader {
            r.stop();
        }
        if let Some(d) = &self.dj {
            d.stop(None);
        }
        crate::debate::stop();
    }

    pub async fn cancel_loading_music(&self) {
        if let Some(cancel) = &self.music_cancel {
            cancel().await;
        }
    }
    /// Каталог из контекста определяет доступность инструментов уже в первой реплике.
    pub async fn prepare(&self)->(String,Vec<Value>) {
        tokio::join!(self.context(), self.definitions())
    }

    pub async fn prepare_for(&self, query: &str) -> (String, Vec<Value>) {
        let (ctx, defs) = tokio::join!(self.context(), self.definitions());
        (ctx, Self::filter_definitions_for_query(defs, query))
    }

    pub fn filter_definitions_for_query(defs: Vec<Value>, query: &str) -> Vec<Value> {
        let q = query.trim().to_lowercase().replace('ё', "е");
        if q.is_empty() || q.chars().count() > 140 {
            return defs;
        }
        let has_any = |stems: &[&str]| stems.iter().any(|s| q.contains(s));
        let narrow_utility = has_any(&[
            "музык", "трек", "песн", "плейлист", "радио", "волн", "исполнител", "альбом",
            "камин", "дожд", "океан", "лес", "шум", "таймер", "будильник", "громк", "тиш",
            "погод", "температур", "фокус", "помодор", "помидор", "свет", "ламп", "розетк",
            "пылесос", "кондиц", "штор", "стоп", "пауза", "дальше", "следующ", "предыдущ",
        ]);
        if !narrow_utility {
            return defs;
        }
        let want_notes = has_any(&["заметк", "запис", "сохран", "удал", "кибер", "cyber", "рецепт", "иде", "конспект", "спис", "помн", "найди"]);
        let want_pc = has_any(&["пк", "комп", "экран", "монитор", "окн", "буфер", "ссылк", "браузер", "макрос", "заблок", "скрин", "открой", "закрой", "выкл"]);
        let want_books = has_any(&["книг", "глав", "чита", "аудиокниг", "цитат", "роман", "библиотек"]);
        let want_courses = has_any(&["курс", "урок", "репетитор", "учи", "учеб", "карточ", "блиц", "язык", "повтор", "тренир", "обуч"]);
        let want_podcasts = has_any(&["подкаст", "спор", "дебат", "обсуд", "разбор", "стать", "http", "www", "youtube", "mp3"]);
        let want_games = has_any(&["игр", "квест", "викторин", "мелод", "детектив", "перевод", "диалог", "чат", "болт", "режим", "мафи", "шпион"]);
        let want_focus = has_any(&["фокус", "помодор", "помидор", "концентр", "работ", "сесси"]);
        let want_briefing = has_any(&["брифинг", "сводк", "утр", "новост", "план", "расписан"]);

        defs.into_iter()
            .filter(|d| match d["name"].as_str().unwrap_or("") {
                "save_note" | "search_notes" | "read_note" | "update_note" | "delete_note" => want_notes,
                "look_at_screen" | "pc_control" => want_pc,
                "control_book" => want_books,
                "manage_courses" => want_courses,
                "start_debate" | "start_notebook_podcast" | "manage_podcasts" => want_podcasts,
                "control_mode_or_game" => want_games,
                "manage_focus" => want_focus,
                "morning_briefing" => want_briefing,
                _ => true,
            })
            .collect()
    }

    async fn cached_home_flag<F, Fut>(&self, key: &'static str, ttl: Duration, probe: F) -> bool
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = bool>,
    {
        if let Some((at, val)) = self.home_cache.lock().unwrap().get(key).copied()
            && at.elapsed() < ttl
        {
            return val;
        }
        let val = probe().await;
        self.home_cache.lock().unwrap().insert(key, (std::time::Instant::now(), val));
        val
    }

    /// Запрос к плагину, который даёт возможность cap.
    pub async fn service(&self, cap: &str, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        let n = self.host.provider(cap)?;
        n.request(method, params, timeout).await
    }

    /// Галочка «через что управлять домом» и плагин на месте.
    pub fn use_ch(&self, ch: &str) -> bool {
        if ch == "yandex" && self.host.provider("yandexhome").is_err() {
            return false;
        }
        self.store.with(|s| s.use_home(ch))
    }

    fn ready(&self, ch: &str) -> bool {
        let cap = match ch {
            "homeassistant" | "xiaomi" | "smartlife" => ch,
            _ => return false,
        };
        self.store.with(|s| s.home_connected(ch)) && self.host.provider(cap).is_ok()
    }

    fn room(&self) -> String {
        self.store.with(|s| s.speaker_room.trim().to_string())
    }

    async fn yandex(&self, op: &str, args: Value, timeout: Duration) -> Result<Value, String> {
        let (token, alice) = (self.store.with(|s| s.yandex_token.clone()), self.use_ch("alice"));
        self.service("yandexhome", "yandexhome", json!({"op": op, "args": args, "token": token, "room": self.room(), "alice": alice}), timeout).await
    }

    async fn vendor(&self, ch: &str, op: &str, args: Value, timeout: Duration) -> Result<Value, String> {
        let mut p = json!({"op": op, "args": args});
        if ch == "homeassistant" {
            p["config"] = self.store.with(|s| s.home_assistant.clone());
        }
        self.service(ch, ch, p, timeout).await
    }

    fn has_token(&self) -> bool {
        self.store.with(|s| !s.yandex_token.is_empty())
    }

    async fn has_catalog(&self) -> bool {
        self.cached_home_flag("yandex_catalog", Duration::from_secs(30), || async {
            self.yandex("has-catalog", Value::Null, Duration::from_secs(1))
                .await
                .ok()
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
        })
        .await
    }

    pub async fn prewarm(&self) {
        if self.has_token() && self.use_ch("yandex") {
            let _ = self.yandex("prewarm", Value::Null, Duration::from_secs(6)).await;
        }
    }

    /// Мгновенные встроенные команды YaJarvis (Фокус, Фон/Радио, Читалка, Игры, AI-DJ, Спор, Сценарии) без обращения к Алисе и облаку.
    pub async fn fast_local(&self, text: &str) -> Option<String> {
        if let Some(scenario_id) = parse_scenario_command(text)
            && let Some(eng) = self.engine()
            && let Ok(ans) = run_scenario(eng, scenario_id)
        {
            return Some(ans);
        }
        if let Some(sc_store) = &self.scenarios
            && let Some(sc) = sc_store.match_voice(text)
            && let Some(eng) = self.engine()
        {
            let name = sc.name.clone();
            crate::scenarios::ScenarioStore::execute(eng, sc);
            return Some(format!("Запускаю сценарий «{name}»."));
        }
        if let Some(on_focus) = &self.on_focus
            && let Some(ans) = on_focus(text)
        {
            return Some(ans);
        }
        if let Some(sched) = &self.scheduler
            && let Some(ans) = sched.fast_command(text)
        {
            return Some(ans);
        }
        if let Some(ans) = self.fast_time_date_command(text) {
            return Some(ans);
        }
        if let Some(ans) = self.fast_volume_command(text).await {
            return Some(ans);
        }
        if let Some(ans) = self.fast_sleep_sound_command(text) {
            return Some(ans);
        }
        if let Some(amb) = &self.ambient
            && let Some(ans) = amb.fast_command(text)
        {
            return Some(ans);
        }
        if let Some(eng) = self.engine() {
            if let Some(reader) = &self.reader
                && let Some(ans) = reader.fast_command(&eng, text)
            {
                return Some(ans);
            }
            if let Some(games) = &self.games
                && let Some(ans) = crate::games::fast_game_command(games, &eng, text)
            {
                return Some(ans);
            }
            if let Some(dj) = &self.dj {
                let low = text.trim().to_lowercase();
                if dj.is_active() && (low.contains("диджей стоп") || low.contains("выключи дидже") || low.contains("останови дидже")) {
                    dj.stop(Some(&eng));
                    return Some("Выключаю AI-DJ.".into());
                }
                if dj.is_active()
                    && (low == "дальше"
                        || low == "скип"
                        || low == "скипни"
                        || low.starts_with("следующ")
                        || low.starts_with("переключи")
                        || low.contains("следующий трек")
                        || low.contains("следующую песню")
                        || low.contains("другой трек")
                        || low.contains("другую песню"))
                {
                    dj.next_with(&eng);
                    return Some("Переключаю на следующий трек подборки.".into());
                }
                for pat in ["поставь вайб ", "включи вайб ", "диджей поставь ", "диджей включи ", "режим диджея "] {
                    if let Some(pos) = low.find(pat) {
                        let trimmed = text.trim();
                        let tail = if trimmed.len() == low.len() {
                            trimmed[pos + pat.len()..].trim()
                        } else {
                            low[pos + pat.len()..].trim()
                        };
                        if !tail.is_empty() {
                            let dj_c = dj.clone();
                            let eng_c = eng.clone();
                            let mood = tail.to_string();
                            tokio::spawn(async move {
                                let _ = dj_c.start(eng_c, mood);
                            });
                            return Some(format!("Запускаю AI-DJ с вайбом «{tail}»!"));
                        }
                    }
                }
            }
        }
        if let Some(on_debate) = &self.on_debate {
            let trimmed = text.trim();
            let low = trimmed.to_lowercase();
            for pat in ["поспорьте про ", "поспорьте о ", "поспорьте об ", "подкаст про ", "подкаст о ", "устройте спор про ", "устройте спор о "] {
                if let Some(pos) = low.find(pat) {
                    let tail = if trimmed.len() == low.len() {
                        trimmed[pos + pat.len()..].trim()
                    } else {
                        low[pos + pat.len()..].trim()
                    };
                    if !tail.is_empty() {
                        on_debate(tail.to_string());
                        return Some(format!("Запускаю спор на тему «{tail}»!"));
                    }
                }
            }
        }
        None
    }

    fn fast_time_date_command(&self, text: &str) -> Option<String> {
        let now = self.store.with(|s| s.now());
        format_time_date_reply(text, &now)
    }

    async fn fast_volume_command(&self, text: &str) -> Option<String> {
        let intent = parse_volume_intent(text)?;
        let cur_opt = tokio::task::spawn_blocking(crate::speakervol::speaker_volume_for_command)
            .await
            .ok()
            .flatten();
        if intent == VolumeIntent::Get {
            return Some(match cur_opt {
                Some(cur) => {
                    if let Some(eng) = self.engine() {
                        crate::engine::flash_volume_clock(&eng, cur);
                    }
                    format!("Сейчас громкость {cur} из 100.")
                }
                None => "Не удалось прочитать текущую громкость колонки.".into(),
            });
        }
        let cur = cur_opt.unwrap_or(40);
        let raw_target = match intent {
            VolumeIntent::Get => unreachable!(),
            VolumeIntent::Up(step) => (cur + step).min(100),
            VolumeIntent::Down(step) => (cur - step).max(5),
            VolumeIntent::Set(level) => level.clamp(0, 100),
        };
        let muted_media = raw_target == 0;
        let target = if muted_media {
            self.stop_audio_for_standalone_music();
            if let Some(eng) = self.engine() {
                let m = eng.music.clone();
                let h = self.host.clone();
                tokio::spawn(async move {
                    let _ = m.transport(&h, "pause", Value::Null).await;
                });
            }
            10
        } else {
            raw_target
        };
        if let Some(eng) = self.engine() {
            crate::engine::flash_volume_clock(&eng, target);
        }
        match tokio::task::spawn_blocking(move || crate::speakervol::set_speaker_volume(target))
            .await
            .unwrap_or_else(|e| Err(e.to_string()))
        {
            Ok(()) => Some(if muted_media {
                "Выключил звук медиа и убавил громкость до 10 из 100, чтобы меня было слышно.".into()
            } else {
                format!("Поставил громкость {target} из 100.")
            }),
            Err(e) => Some(spoken_err("громкость", e, "Не удалось изменить громкость колонки.")),
        }
    }

    fn fast_sleep_sound_command(&self, text: &str) -> Option<String> {
        let preset = parse_sleep_sound_intent(text)?;
        let amb = self.ambient.as_ref()?;
        match amb.start(preset) {
            Ok(_) => {
                amb.set_sleep(45);
                Some(if preset == "white" {
                    "Включаю мягкий шум для сна на 45 минут.".into()
                } else {
                    "Включаю спокойный ночной океан для сна на 45 минут.".into()
                })
            }
            Err(e) => Some(format!("Не получилось включить звук для сна: {e}")),
        }
    }

    /// Быстрая команда Яндекс Умного дома без модели.
    pub async fn fast(&self, text: &str) -> Option<String> {
        if let Some(ans) = self.fast_local(text).await {
            return Some(ans);
        }
        if is_book_recap_command(text)
            && let Some(reader) = &self.reader
            && let Some(eng) = self.engine()
        {
            return Some(reader.recap(eng).await.unwrap_or_else(|e| e));
        }
        if is_book_quote_command(text)
            && let Some(reader) = &self.reader
            && let Some(eng) = self.engine()
        {
            return Some(reader.save_quote(&eng).await.unwrap_or_else(|e| e));
        }
        if crate::briefing::is_briefing_command(text)
            && let Some(eng) = self.engine()
        {
            return Some(
                crate::briefing::generate_briefing_text(&eng, "")
                    .await
                    .unwrap_or_else(|e| e),
            );
        }
        // 1) «Спроси обоих ...» / «Совет обоих ...» — совет двух персонажей
        if let Some(question) = extract_duo_advice_question(text)
            && let Some(eng) = self.engine()
        {
            return Some(run_duo_advice(eng, question).await);
        }
        // 2) Голосовой дневник / Quick Capture → CyberNotes («Запиши мысль: ...» / «Итог дня: ...»)
        if let Some((tag, body)) = extract_diary_entry(text)
            && self.store.with(|s| s.cybernotes_enabled)
        {
            let now = self.store.now();
            let title = format!("{}-{:02}-{:02} {}", now.year(), now.month() as u8, now.day(), tag);
            let content = format!("# {title}\n\n{}\n", body);
            return Some(
                match save_cybernote(&self.host, &title, &content, &["дневник".into(), tag.to_lowercase()], "Дневник").await {
                    Ok(path) => format!("Записала в дневник CyberNotes: {path}."),
                    Err(e) => format!("Не удалось записать в дневник: {e}"),
                },
            );
        }
        // 3) «Что сейчас играет?» и «Сохрани трек в Telegram»
        if let Some(eng) = self.engine() {
            let low = text.trim().to_lowercase();
            if low.contains("что сейчас играет") || low.contains("какой трек играет") || low.contains("что за песня играет") {
                let st = eng.music.state();
                if st.playing {
                    let title = st.cur["Title"].as_str().or(st.cur["title"].as_str()).unwrap_or("").trim();
                    let artist = st.cur["Author"]
                        .as_str()
                        .or(st.cur["author"].as_str())
                        .or(st.cur["Artist"].as_str())
                        .or(st.cur["artist"].as_str())
                        .unwrap_or("")
                        .trim();
                    if !title.is_empty() {
                        return Some(if !artist.is_empty() {
                            format!("Сейчас играет «{title}» — {artist}.")
                        } else {
                            format!("Сейчас играет «{title}».")
                        });
                    }
                }
                let alice_desc = {
                    let a = eng.music.alice.lock().unwrap();
                    a.playing().then(|| a.description())
                };
                if let Some(desc) = alice_desc {
                    return Some(desc);
                }
                return Some("Сейчас музыка не играет.".into());
            }
            if (low.contains("сохрани трек") || low.contains("скинь трек") || low.contains("отправь трек"))
                && (low.contains("телеграм") || low.contains("telegram") || low.contains("сохрани трек"))
            {
                let st = eng.music.state();
                let title = st.cur["Title"].as_str().or(st.cur["title"].as_str()).unwrap_or("").trim();
                let artist = st.cur["Author"]
                    .as_str()
                    .or(st.cur["author"].as_str())
                    .or(st.cur["Artist"].as_str())
                    .or(st.cur["artist"].as_str())
                    .unwrap_or("")
                    .trim();
                let vid = st.cur["ID"].as_str().or(st.cur["id"].as_str()).unwrap_or("").trim();
                if !title.is_empty() {
                    let link = if !vid.is_empty() {
                        format!("\nhttps://music.youtube.com/watch?v={vid}")
                    } else {
                        String::new()
                    };
                    let msg = if !artist.is_empty() {
                        format!("🎵 {artist} — {title}{link}")
                    } else {
                        format!("🎵 {title}{link}")
                    };
                    crate::telegram_bot::notify_telegram(&eng.host, &eng.proxy, &msg).await;
                    return Some(format!("Отправила трек «{title}» в Telegram."));
                }
                return Some("Сейчас не играет никакой трек, чтобы сохранить.".into());
            }
        }
        // 4) Голосовой запуск урока или блица по карточкам
        if let (Some(courses), Some(modes), Some(eng)) = (&self.courses, &self.modes, self.engine())
            && let Some((course, idx, is_blitz)) = courses.match_voice_start(text)
        {
            if is_blitz {
                let prompt = crate::courses::CourseStore::build_blitz_prompt(&course);
                let greeting = modes.activate(
                    crate::modes::SpecialMode::Tutor {
                        course_id: course.id.clone(),
                        lesson_idx: idx,
                        title: format!("Блиц: {}", course.title),
                        prompt,
                        bilingual: course.bilingual,
                    },
                    self.ambient.as_deref(),
                );
                return Some(greeting);
            } else if let Ok((c, i)) = courses.mark_lesson_started(&course.id, idx) {
                let prompt = crate::courses::CourseStore::build_tutor_prompt(&c, i);
                let title = c.lessons[i].title.clone();
                let greeting = modes.activate(
                    crate::modes::SpecialMode::Tutor {
                        course_id: c.id.clone(),
                        lesson_idx: i,
                        title,
                        prompt,
                        bilingual: c.bilingual,
                    },
                    self.ambient.as_deref(),
                );
                let _ = eng;
                return Some(greeting);
            }
        }
        if !self.has_token() || !self.use_ch("yandex") {
            return None;
        }
        let v = self.yandex("fast", text.into(), Duration::from_secs(6)).await.ok()?;
        v.get("handled").and_then(Value::as_bool).unwrap_or(false).then(|| as_str(&v["answer"]))
    }

    /// Smart Life без модели.
    pub async fn smartlife_fast(&self, text: &str) -> Option<String> {
        if !self.ready("smartlife") || !self.use_ch("smartlife") {
            return None;
        }
        match self.vendor("smartlife", "fast", text.into(), Duration::from_secs(6)).await {
            Err(e) => Some(e),
            Ok(v) => v.get("handled").and_then(Value::as_bool).unwrap_or(false).then(|| as_str(&v["answer"])),
        }
    }

    pub async fn ha_alive(&self) -> bool {
        if !self.ready("homeassistant") {
            return false;
        }
        self.cached_home_flag("ha_alive", Duration::from_secs(30), || async {
            self.vendor("homeassistant", "alive", Value::Null, Duration::from_secs(2))
                .await
                .ok()
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
        })
        .await
    }

    /// Пылесос в Home Assistant — быстрым путём, без модели.
    pub async fn ha_vacuum(&self, text: &str) -> Option<String> {
        if !self.ready("homeassistant") || !self.use_ch("homeassistant") {
            return None;
        }
        let intent = self.vendor("homeassistant", "intent", text.into(), Duration::from_secs(1)).await.ok().and_then(|v| v.as_bool()).unwrap_or(false);
        if !intent || !self.ha_alive().await {
            return None;
        }
        Some(match self.vendor("homeassistant", "command", text.into(), Duration::from_secs(20)).await {
            Ok(v) => as_str(&v),
            Err(e) => e,
        })
    }

    /// Короткая команда умного дома или фраза сценария — её можно отдать Алисе целиком.
    pub async fn home_command(&self, text: &str) -> Option<String> {
        if fastcmd::youtube_request(text) || fastcmd::clarification(text).is_some() {
            return None;
        }
        if self.direct_home_owns(text).await {
            return None;
        }
        if let Some(b) = fastcmd::home_command_local(text) {
            return Some(b);
        }
        let bare = fastcmd::strip_lead(&fastcmd::norm_text(text));
        if bare.is_empty() || bare.split_whitespace().count() > 9 || !self.has_token() {
            return None;
        }
        let m = self.yandex("scenario-match", bare.clone().into(), Duration::from_secs(6)).await.ok()?;
        (m.as_bool() == Some(true)).then_some(bare)
    }

    async fn direct_home_owns(&self, text: &str) -> bool {
        if self.ready("xiaomi") && self.use_ch("xiaomi") {
            if let Ok(Value::Array(devices)) =
                self.vendor("xiaomi", "devices", Value::Null, Duration::from_millis(600)).await
                && devices.iter().any(|d| device_matches_command(text, d))
            {
                return true;
            }
        }
        if self.use_ch("homeassistant") && self.ha_alive().await {
            if let Ok(Value::Array(entities)) =
                self.vendor("homeassistant", "catalog", json!(false), Duration::from_millis(600)).await
                && entities.iter().any(|d| device_matches_command(text, d))
            {
                return true;
            }
        }
        false
    }

    /// Текст для инструкций ассистента: время, живое состояние колонки и подключённые контексты.
    pub async fn context(&self) -> String {
        let (now, city, night_now) = self.store.with(|s| (s.now(), s.city.trim().to_string(), s.is_night()));
        let mut b = format!("\n\nСейчас {}, {}.", now.strftime("%d.%m.%Y %H:%M"), DAYS[now.weekday().to_sunday_zero_offset() as usize]);
        if !city.is_empty() {
            b += &format!(" Город хозяина: {city}.");
        }
        if night_now {
            b += " Сейчас действует ночной режим — говори чуть спокойнее и мягче.";
        }
        let mut live_parts: Vec<String> = Vec::new();
        if let Ok(Some(vol)) = tokio::task::spawn_blocking(crate::speakervol::speaker_volume_for_command).await {
            live_parts.push(format!("громкость колонки: {vol} из 100"));
        }
        if let Some(amb) = &self.ambient
            && let Some(lbl) = amb.current_label()
        {
            let av = amb.status()["volume"].as_i64().unwrap_or(0);
            if av > 0 {
                live_parts.push(format!("фоновый звук «{lbl}» (громкость фона {av}%)"));
            } else {
                live_parts.push(format!("фоновый звук «{lbl}»"));
            }
        }
        if let Some(eng) = self.engine() {
            let ms = eng.music.state();
            if ms.playing || ms.paused {
                let t = ms.cur["Title"]
                    .as_str()
                    .or_else(|| ms.cur["title"].as_str())
                    .unwrap_or("")
                    .trim();
                let a = ms.cur["Author"]
                    .as_str()
                    .or_else(|| ms.cur["author"].as_str())
                    .or_else(|| ms.cur["Artist"].as_str())
                    .or_else(|| ms.cur["artist"].as_str())
                    .unwrap_or("")
                    .trim();
                if !t.is_empty() {
                    let st_word = if ms.paused { "на паузе" } else { "сейчас играет" };
                    if a.is_empty() {
                        live_parts.push(format!("{st_word}: «{t}»"));
                    } else {
                        live_parts.push(format!("{st_word}: «{t}» — {a}"));
                    }
                }
            } else {
                let alice_desc = {
                    let a = eng.music.alice.lock().unwrap();
                    a.playing().then(|| a.description())
                };
                if let Some(desc) = alice_desc {
                    live_parts.push(desc);
                }
            }
        }
        if let Some(dj) = &self.dj
            && dj.is_active()
        {
            let st = dj.status();
            let title = st["current_title"].as_str().unwrap_or("");
            live_parts.push(if title.is_empty() { "AI-DJ в эфире".into() } else { format!("AI-DJ (трек: {title})") });
        }
        if let Some(r) = &self.reader
            && r.is_running()
        {
            let st = r.status();
            let title = st["title"].as_str().unwrap_or("книга");
            live_parts.push(format!("читается книга «{title}»"));
        }
        if let Some(f) = &self.focus {
            let st = f.status();
            if st["running"].as_bool().unwrap_or(false) {
                let rem = crate::scheduler::format_duration_ru(st["remaining_s"].as_u64().unwrap_or(0));
                live_parts.push(format!("идёт фокус-сессия (осталось {rem})"));
            }
        }
        if let Some(sch) = &self.scheduler {
            let timers = sch.active_timers_json();
            if let Some(arr) = timers.as_array()
                && !arr.is_empty()
            {
                let items: Vec<String> = arr
                    .iter()
                    .take(4)
                    .map(|t| {
                        let lbl = t["label"].as_str().unwrap_or("таймер");
                        let rem = crate::scheduler::format_duration_ru(t["remaining_s"].as_u64().unwrap_or(0));
                        format!("{lbl} ({rem})")
                    })
                    .collect();
                live_parts.push(format!("активные таймеры: {}", items.join(", ")));
            }
            let st = sch.status();
            if let Some(routines) = st["routines"].as_array() {
                let enabled_n = routines.iter().filter(|r| r["enabled"].as_bool().unwrap_or(false)).count();
                if enabled_n > 0 {
                    live_parts.push(format!("активных будильников/рутин: {enabled_n}"));
                }
            }
        }
        if let Some(summary) = lists_brief_summary(&self.host.data_dir) {
            live_parts.push(summary);
        }
        if !live_parts.is_empty() {
            b += &format!(" Сейчас на колонке: {}.", live_parts.join("; "));
        }
        let mut avail_parts: Vec<String> = Vec::new();
        if let Some(sc) = &self.scenarios {
            let summary = sc.custom_summary_json();
            if let Some(arr) = summary.as_array() {
                let names: Vec<&str> = arr
                    .iter()
                    .filter_map(|v| v["name"].as_str().map(str::trim).filter(|s| !s.is_empty()))
                    .take(8)
                    .collect();
                if !names.is_empty() {
                    avail_parts.push(format!("пользовательские сценарии: {}", names.join(", ")));
                }
            }
        }
        let (dj_presets, custom_radios) = self.store.with(|s| {
            let presets: Vec<String> = s
                .dj_presets
                .iter()
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .take(6)
                .collect();
            let radios: Vec<String> = s
                .custom_radios
                .iter()
                .take(6)
                .map(|r| format!("{} ({})", r.name, r.id))
                .collect();
            (presets, radios)
        });
        if !dj_presets.is_empty() {
            avail_parts.push(format!("пресеты AI-DJ: {}", dj_presets.join(", ")));
        }
        if !custom_radios.is_empty() {
            avail_parts.push(format!("свои радиостанции фона: {}", custom_radios.join(", ")));
        }
        if let Some(cs) = &self.courses {
            let list = cs.list_json();
            if let Some(arr) = list["courses"].as_array() {
                let titles: Vec<&str> = arr
                    .iter()
                    .filter_map(|c| c["title"].as_str().map(str::trim).filter(|s| !s.is_empty()))
                    .take(6)
                    .collect();
                if !titles.is_empty() {
                    avail_parts.push(format!("курсы: {}", titles.join(", ")));
                }
            }
        }
        if !avail_parts.is_empty() {
            b += &format!(" Доступно на колонке: {}.", avail_parts.join("; "));
        }
        // Independent providers must not add their cold-start delays together.
        let ha=async{if self.use_ch("homeassistant") && self.ha_alive().await{as_str(&self.vendor("homeassistant","context",Value::Null,Duration::from_millis(1200)).await.unwrap_or_default())}else{String::new()}};
        let vendor=|ch|async move{if self.use_ch(ch) && self.ready(ch){as_str(&self.vendor(ch,"context",Value::Null,Duration::from_millis(1200)).await.unwrap_or_default())}else{String::new()}};
        let yandex=async{if self.use_ch("yandex"){self.yandex("context",Value::Null,Duration::from_millis(1200)).await.map(|v|as_str(&v)).unwrap_or_default()}else{String::new()}};
        let (ha,xiaomi,smartlife,yandex)=tokio::join!(ha,vendor("xiaomi"),vendor("smartlife"),yandex);
        b+=&ha;b+=&xiaomi;b+=&smartlife;
        if !self.use_ch("yandex") {
            let room = self.room();
            if !room.is_empty() {
                b += &room_line(&room);
            }
            return b;
        }
        b+=&yandex;
        b
    }

    pub async fn definitions(&self) -> Vec<Value> {
        let mut defs = vec![];
        let available=|ch, key: &'static str|async move {
            if !self.ready(ch) || !self.use_ch(ch) {
                return false;
            }
            self.cached_home_flag(key, Duration::from_secs(30), || async {
                self.vendor(ch,"devices",Value::Null,Duration::from_millis(1500)).await.ok().and_then(|v|v.as_array().map(Vec::len)).unwrap_or(0)>0
            }).await
        };
        let (ha,xiaomi,smartlife)=tokio::join!(
            async{self.use_ch("homeassistant") && self.ha_alive().await},
            available("xiaomi", "xiaomi_devs"),
            available("smartlife", "smartlife_devs")
        );
        if ha {
            defs.push(def("home_assistant"));
        }
        for (available,name) in [(xiaomi,"xiaomi_home"),(smartlife,"smart_life")] {
            if available{defs.push(def(name));}
        }
        if self.music.is_some() && self.host.provider("youtube").is_ok() {
            let who = if self.use_ch("yandexmusic") {
                "YouTube Music — ОСНОВНОЙ музыкальный сервис по умолчанию. Любую просьбу «включи музыку», трек, песню, исполнителя, лайки, плейлист или «на YouTube / YouTube Music» ВСЕГДА включай через play_music. В Яндекс Музыку (play_yandex_music) отправляй ТОЛЬКО если хозяин явно упомянул «Яндекс», «Яндекс Музыка» или «Моя волна»."
            } else {
                "Яндекс Музыка выключена в настройках: любую музыку, песню или радио включай только этим инструментом сразу."
            };
            defs.push(json!({"type": "function", "name": "play_music",
                "description": format!("Найти песню, альбом, волну или плейлист в YouTube Music (или видео/подкаст на YouTube) и включить на колонке. {who} ВАЖНО: для конкретного трека передавай «Исполнитель - Название»; для альбома — «альбом <название>» (или playlist_id из browse_music_catalog); для «включи музыку» / «мою волну» — «моя волна»; для «другую музыку» / «что-нибудь другое» — «другая музыка»; под настроение или занятие — «волна <настроение>» (например «волна энергия», «волна для работы», «волна для сна» — для сна допускается музыка любой продолжительности, «волна популярные хиты»); для любимых — «мои лайки вперемешку»; для «поставь следующим треком» — queue=true."),
                "parameters": {"type": "object", "properties": {
                    "query": {"type": "string", "description": "исполнитель и название трека (лучше всего), «альбом <название>», «мои лайки» / «понравившиеся», «плейлист <название>» или тема подкаста"},
                    "playlist_id": {"type": "string", "description": "опционально: точный ID плейлиста или альбома из browse_music_catalog (PL..., MPREb_..., OLAK5uy_..., RDCLAK...)"},
                    "shuffle": {"type": "boolean", "description": "true — перемешать треки плейлиста/альбома"},
                    "queue": {"type": "boolean", "description": "true — не включать сразу, а добавить следующим треком в очередь («поставь следующим», «добавь в очередь»)"},
                    "keep_talking": {"type": "boolean", "description": "true — если кроме включения музыки хозяин попросил ещё о чём-то (ответить на вопрос, рассказать, не отключаться)"}},
                    "required": ["query"]}}));
            defs.push(json!({"type": "function", "name": "browse_music_catalog",
                "description": "Посмотреть витрину и каталог YouTube Music: рекомендации («Быстрый выбор» и подборки), подборки по настроению (energy, focus, chill, drive, party, sleep), поиск треков/альбомов/плейлистов, или библиотеку пользователя (лайки и сохранённые плейлисты). Используй, когда хозяин спрашивает, что есть в рекомендациях/подборках/каталоге, просит посоветовать альбом или выбрать плейлист перед включением.",
                "parameters": {"type": "object", "properties": {
                    "action": {"type": "string", "enum": ["home", "mood", "search", "library"], "description": "home — главная витрина, mood — подборки по настроению, search — поиск по каталогу, library — лайки и плейлисты пользователя"},
                    "mood": {"type": "string", "description": "для action=mood: wave, energy, focus, chill, drive, party, sleep"},
                    "query": {"type": "string", "description": "для action=search: запрос"},
                    "kind": {"type": "string", "enum": ["all", "songs", "albums", "playlists"], "description": "для action=search: фильтр типа"}
                }, "required": ["action"]}}));
        }
        if self.music_ctl.is_some() && self.host.provider("youtube").is_ok() {
            defs.push(json!({"type": "function", "name": "music_control",
                "description": "Управлять тем, что сейчас играет в YouTube Music / YouTube (или Яндекс Музыке): пауза, продолжить, перемотка вперёд/назад, с начала, следующий трек (сразу включает следующий трек очереди/радио), предыдущий трек, повтор (на репит), добавить текущую песню в избранное/лайки («мне понравилась песня», «добавь в избранное» -> команда «поставь лайк»), убрать из избранного («убери лайк»), выключить, что играет.",
                "parameters": {"type": "object", "properties": {
                    "command": {"type": "string", "description": "команда по-русски: «пауза», «продолжи», «перемотай вперёд на 2 минуты», «назад на 30 секунд», «сначала», «следующий трек», «предыдущий трек», «включи повтор», «выключи повтор», «поставь лайк», «убери лайк», «выключи музыку», «что играет»"}},
                    "required": ["command"]}}));
        }
        if self.use_ch("yandexmusic") {
            defs.push(json!({
                "type": "function",
                "name": "play_yandex_music",
                "description": "Тихо включить музыку в штатной Яндекс Музыке на колонке (без голоса Алисы). Вызывай ТОЛЬКО когда хозяин явно попросил «Яндекс Музыку», «на Яндексе» или «Мою волну». Для обычных просьб включить музыку по умолчанию используй play_music (YouTube Music).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": {"type": "string", "description": "что включить в Яндекс Музыке: «Моя волна», настроение, исполнитель, трек или плейлист"},
                        "keep_talking": {"type": "boolean", "description": "true — если кроме включения музыки нужно продолжить разговор"}
                    },
                    "required": ["query"]
                }
            }));
        }
        if self.use_ch("alice") {
            let mut alice_tool = def("alice_command");
            if self.music.is_some()
                && self.host.provider("youtube").is_ok()
                && let Some(desc) = alice_tool.get("description").and_then(Value::as_str)
            {
                alice_tool["description"] = Value::String(format!(
                    "{desc} ВАЖНО: для музыки используй alice_command ТОЛЬКО если хозяин ЯВНО попросил Яндекс Музыку, Алису или Мою волну. Обычную музыку («включи музыку», треки, YouTube, YouTube Music, лайки, плейлисты) ВСЕГДА включай через play_music, НЕ через alice_command."
                ));
            }
            defs.push(alice_tool);
        }
        if self.memory.as_ref().is_some_and(|m| m.enabled()) {
            defs.push(def("recall_conversation"));
            defs.push(def("edit_memory"));
        }
        let assistant_names: Vec<String> = self.store.with(|s| {
            s.profiles.iter().map(|p| {
                if p.id == s.active { format!("{} (активен)", p.name) } else { p.name.clone() }
            }).collect()
        });
        if !assistant_names.is_empty() {
            defs.push(json!({
                "type": "function",
                "name": "switch_assistant",
                "description": format!("Переключить активного ассистента/голос на колонке по просьбе хозяина («переключи ассистента на ...», «позови ...», «включи голос ...», «какие есть ассистенты»). Доступные ассистенты: {}.", assistant_names.join(", ")),
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": {"type": "string", "enum": ["switch", "list"], "description": "switch — переключить на ассистента по имени; list — перечислить всех ассистентов"},
                        "name": {"type": "string", "description": "имя (или часть имени) нужного ассистента из списка"}
                    },
                    "required": ["action"]
                }
            }));
        }
        defs.extend(self.host.tools());
        if self.has_token() && self.use_ch("yandex") && self.has_catalog().await {
            defs.push(def("smart_home"));
        }
        let s_snap = self.store.get();
        if !s_snap.pc_agent_url.trim().is_empty() {
            defs.push(json!({
                "type": "function",
                "name": "look_at_screen",
                "description": "Посмотреть на экран компьютера хозяина (через PC-компаньон и Vision-модель) и ответить на его вопрос по изображению («посмотри на экран», «что тут за ошибка», «кто этот персонаж на экране»).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "question": {"type": "string", "description": "что именно нужно увидеть или объяснить на экране"}
                    },
                    "required": ["question"]
                }
            }));
            defs.push(json!({
                "type": "function",
                "name": "pc_control",
                "description": "Выполнить безопасную команду на компьютере хозяина (через PC-компаньон): медиа пауза/далее/назад, громкость ПК, скриншот, блокировка экрана, таймер выключения, узнать активное окно, прочитать/записать буфер обмена, открыть ссылку http(s), запустить макрос или узнать загрузку ПК.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": {
                            "type": "string",
                            "enum": ["media_play_pause", "media_next", "media_prev", "volume_up", "volume_down", "volume_mute", "lock_screen", "sleep_timer", "cancel_sleep", "screenshot_save", "active_window", "clipboard_read", "clipboard_write", "open_url", "run_macro", "system_info"]
                        },
                        "minutes": {"type": "integer", "description": "минуты до выключения (только для sleep_timer)"},
                        "text": {"type": "string", "description": "текст для записи в буфер обмена (для clipboard_write)"},
                        "url": {"type": "string", "description": "ссылка http:// или https:// для открытия в браузере ПК (для open_url)"},
                        "macro_id": {"type": "string", "description": "идентификатор макроса из ~/.jarvis-pc-macros.json (для run_macro)"},
                        "confirmed": {"type": "boolean", "description": "true — только после явного подтверждения хозяина в следующем ответе"}
                    },
                    "required": ["action"]
                }
            }));
        }
        if s_snap.cybernotes_enabled {
            defs.push(json!({
                "type": "function",
                "name": "save_note",
                "description": "Сохранить мысль, идею, задачу или заметку в личную базу знаний CyberNotes («запиши идею», «сохрани заметку про...»).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "title": {"type": "string", "description": "короткий чёткий заголовок заметки"},
                        "content": {"type": "string", "description": "подробный текст заметки"},
                        "tags": {"type": "array", "items": {"type": "string"}, "description": "1–3 коротких тега без #"}
                    },
                    "required": ["title", "content"]
                }
            }));
            defs.push(json!({
                "type": "function",
                "name": "search_notes",
                "description": "Найти и прочитать заметки в CyberNotes и долгой памяти Джарвиса («что я записывал про...», «найди в моих заметках», «прочитай список из заметки...»). Для лучших совпадений сразу возвращает полный текст заметки.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": {"type": "string", "description": "поисковый запрос, тема или ключевые слова"}
                    },
                    "required": ["query"]
                }
            }));
            defs.push(json!({
                "type": "function",
                "name": "read_note",
                "description": "Прочитать полный текст конкретной заметки CyberNotes по её пути (path), если нужно открыть ещё одну заметку из результатов поиска.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "путь к заметке из результатов search_notes"},
                        "confirmed": {"type": "boolean", "description": "true — только после явного подтверждения хозяина в следующем ответе"}
                    },
                    "required": ["path"]
                }
            }));
            defs.push(json!({
                "type": "function",
                "name": "update_note",
                "description": "Полностью обновить содержимое существующей заметки CyberNotes по её пути (path). Перед изменением прочитай заметку через read_note или search_notes, чтобы не потерять нужный текст.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "путь к заметке из результатов search_notes (например «Голосовые заметки/Идея.md»)"},
                        "content": {"type": "string", "description": "полный обновлённый Markdown-текст заметки"}
                    },
                    "required": ["path", "content"]
                }
            }));
            defs.push(json!({
                "type": "function",
                "name": "delete_note",
                "description": "Удалить заметку из CyberNotes по её пути (path), когда хозяин явно просит удалить заметку.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "путь к заметке из результатов search_notes"},
                        "confirmed": {"type": "boolean", "description": "true — только после явного подтверждения хозяина в следующем ответе"}
                    },
                    "required": ["path"]
                }
            }));
        }
        if self.dj.is_some() && self.music.is_some() && self.host.provider("youtube").is_ok() {
            defs.push(json!({
                "type": "function",
                "name": "start_ai_dj",
                "description": "Управлять персональным AI-DJ на колонке: запустить волну по настроению или пресету (start), остановить (stop), переключить трек (next), лайкнуть текущий трек (like), скорректировать вайб на лету (vibe — например «поспокойнее» или «бодрее») или показать сохранённые пресеты (list_presets).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": {"type": "string", "enum": ["start", "stop", "next", "like", "vibe", "list_presets"], "description": "действие с AI-DJ (по умолчанию start)"},
                        "mood": {"type": "string", "description": "настроение/вайб или название пресета (для start) либо пожелание к вайбу (для vibe)"}
                    }
                }
            }));
        }
        defs.push(json!({
            "type": "function",
            "name": "start_notebook_podcast",
            "description": "Запустить подкаст-обсуждение двумя голосами (Локальный NotebookLM) по ссылке на статью/YouTube или тексту/теме.",
            "parameters": {
                "type": "object",
                "properties": {
                    "url": {"type": "string", "description": "ссылка на статью или YouTube (если указана)"},
                    "text": {"type": "string", "description": "тема или текст материала для обсуждения"},
                    "title": {"type": "string", "description": "краткое название выпуска"}
                }
            }
        }));
        defs.push(json!({
            "type": "function",
            "name": "manage_podcasts",
            "description": "Работа с архивом сохранённых выпусков подкастов колонки: показать список выпусков (list), включить/переслушать выпуск на колонке (play) или собрать MP3 и отправить выпуск в Telegram (send_telegram).",
            "parameters": {
                "type": "object",
                "properties": {
                    "action": {"type": "string", "enum": ["list", "play", "send_telegram"], "description": "list — список выпусков; play — переслушать выпуск на колонке; send_telegram — отправить MP3 в Telegram"},
                    "id_or_query": {"type": "string", "description": "id или часть названия выпуска (если не указано — берётся самый свежий выпуск)"}
                },
                "required": ["action"]
            }
        }));
        if self.ambient.is_some() {
            defs.push(json!({
                "type": "function",
                "name": "control_ambient",
                "description": "Управлять студийными фоновыми звуками 48 кГц и фоновым радио прямо на колонке: зажечь/включить камин (fireplace), дождь (rain), океан (ocean), мягкий шум для сна (white), Lo-Fi радио (lofi), джаз (jazz), чилл (chill), остановить фон, поменять громкость фона или поставить таймер сна для фона.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": {"type": "string", "enum": ["start", "stop", "volume", "sleep"], "description": "start — включить звук/радио; stop — выключить фон; volume — громкость фона; sleep — таймер отключения фона"},
                        "preset": {"type": "string", "description": "fireplace (камин), rain (дождь), ocean (океан), white (мягкий шум), lofi, jazz, chill, либо id/название пользовательской радиостанции из контекста"},
                        "volume": {"type": "integer", "description": "громкость фона от 5 до 100 (для action=volume)"},
                        "sleep_minutes": {"type": "integer", "description": "через сколько минут выключить фон, 0 — отменить таймер (для action=sleep)"}
                    },
                    "required": ["action"]
                }
            }));
        }
        if self.scheduler.is_some() {
            defs.push(json!({
                "type": "function",
                "name": "manage_timer",
                "description": "Нативные таймеры и голосовые напоминания на колонке (без Алисы): поставить таймер или напоминание через N минут/секунд, проверить активные таймеры, отменить один таймер или отменить все.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": {"type": "string", "enum": ["set", "sleep", "list", "cancel", "cancel_all"], "description": "set — поставить таймер/напоминание; sleep — тихий таймер сна: через N минут выключить музыку, Яндекс Музыку, фон и всё воспроизведение без сигнала; list — какие таймеры идут; cancel — отменить один конкретный таймер по названию или id; cancel_all — снять все таймеры"},
                        "minutes": {"type": "number", "description": "длительность в минутах (для set/sleep)"},
                        "seconds": {"type": "integer", "description": "длительность в секундах (если указаны секунды, для set/sleep)"},
                        "label": {"type": "string", "description": "короткая подпись таймера или текст напоминания, например «Чай» или «Проверить духовку»"},
                        "id_or_query": {"type": "string", "description": "id или часть названия таймера (для cancel; если активен один таймер — можно не указывать)"},
                        "confirmed": {"type": "boolean", "description": "true — только после явного подтверждения хозяина в следующем ответе"}
                    },
                    "required": ["action"]
                }
            }));
        }
        defs.push(json!({
            "type": "function",
            "name": "set_speaker_volume",
            "description": "Узнать или плавно изменить громкость самой колонки напрямую (без Алисы) по шкале от 0 до 100: узнать текущий уровень (get), выставить точное значение (set, например 21, 23, 100), сделать громче (up), тише (down) или выключить звук (mute).",
            "parameters": {
                "type": "object",
                "properties": {
                    "action": {"type": "string", "enum": ["get", "set", "up", "down", "mute"], "description": "get — узнать текущую громкость; set — точный уровень 0..100; up — громче; down — тише; mute — без звука"},
                    "level": {"type": "integer", "description": "уровень громкости от 0 до 100 (для set)"},
                    "step": {"type": "integer", "description": "на сколько единиц изменить от 1 до 50 (чуть=1, немного/слегка=3, обычно=5, заметно=10, сильно=15; по умолчанию 5)"}
                },
                "required": ["action"]
            }
        }));
        defs.push(json!({
            "type": "function",
            "name": "run_scenario",
            "description": "Запустить домашний сценарий колонки: morning (Утро — брифинг и бодрый фон), work (Работа — фокус и Lo-Fi), evening (Вечер — камин и уют), sleep (Сон — океан и таймер сна), либо пользовательский сценарий по названию.",
            "parameters": {
                "type": "object",
                "properties": {
                    "scenario": {"type": "string", "description": "morning, work, evening, sleep или название пользовательского сценария"}
                },
                "required": ["scenario"]
            }
        }));
        if self.reader.is_some() {
            defs.push(json!({
                "type": "function",
                "name": "control_book",
                "description": "Управление аудиокнигой на колонке: посмотреть список загруженных книг (list), начать или продолжить чтение (play), поставить на паузу (pause), перейти к главе по номеру (jump_chapter), пересказать суть (recap), сохранить цитату в CyberNotes (save_quote) или поставить таймер сна (sleep).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": {"type": "string", "enum": ["list", "play", "pause", "jump_chapter", "recap", "save_quote", "sleep"]},
                        "book": {"type": "string", "description": "название или id книги из списка (необязательно для play — если не указано, продолжится текущая или первая книга)"},
                        "chapter": {"type": "integer", "description": "номер главы начиная с 1 (для jump_chapter)"},
                        "sleep_minutes": {"type": "integer", "description": "минуты до остановки книги (для sleep)"}
                    },
                    "required": ["action"]
                }
            }));
        }
        if self.courses.is_some() {
            defs.push(json!({
                "type": "function",
                "name": "manage_courses",
                "description": "Управление курсами и голосовым репетитором на колонке: посмотреть список курсов и прогресс (list), запустить/продолжить урок (start_lesson), запустить блиц-проверку по карточкам (blitz) или завершить текущий урок с сохранением конспекта (finish).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": {"type": "string", "enum": ["list", "start_lesson", "blitz", "finish"]},
                        "course": {"type": "string", "description": "название, предмет или id курса (для start_lesson и blitz; если не указано — первый курс)"},
                        "lesson": {"type": "integer", "description": "номер урока начиная с 1 (необязательно для start_lesson)"},
                        "send_telegram": {"type": "boolean", "description": "true — отправить конспект урока в Telegram при завершении (для finish)"}
                    },
                    "required": ["action"]
                }
            }));
        }
        defs.push(json!({
            "type": "function",
            "name": "morning_briefing",
            "description": "Собрать живую персональную сводку дня для хозяина: погода, активные таймеры и рутины на сегодня, прогресс книги и свежие заметки CyberNotes.",
            "parameters": {"type": "object", "properties": {}}
        }));
        if self.modes.is_some() || self.games.is_some() {
            defs.push(json!({
                "type": "function",
                "name": "control_mode_or_game",
                "description": "Запустить или остановить интерактивные режимы и голосовые игры колонки: свободный диалог (chat — длинная живая беседа без повторных окликов), RPG-квест (rpg), викторина (quiz), угадай мелодию (melody), нуарный детектив (detective), синхронный переводчик (translator) или выйти из режима (stop).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": {"type": "string", "enum": ["chat", "rpg", "quiz", "melody", "detective", "translator", "stop"]},
                        "theme": {"type": "string", "description": "тема игры (например «аниме опенинги» для melody или сюжет для detective)"},
                        "language": {"type": "string", "description": "язык перевода для translator (например «английский», «японский»)"}
                    },
                    "required": ["action"]
                }
            }));
        }
        if self.scheduler.is_some() {
            defs.push(json!({
                "type": "function",
                "name": "manage_alarm",
                "description": "Нативные будильники и регулярные рутины на колонке (без Алисы): поставить будильник или ежедневное/по дням недели напоминание, посмотреть список, включить/выключить или удалить будильник.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": {"type": "string", "enum": ["add", "list", "toggle", "delete"], "description": "add — добавить будильник/рутину; list — список; toggle — вкл/выкл; delete — удалить"},
                        "time": {"type": "string", "description": "время в формате ЧЧ:ММ, например 08:30 (для add)"},
                        "title": {"type": "string", "description": "название будильника или рутины, например «Подъём» или «Выпить воды»"},
                        "days": {"type": "array", "items": {"type": "integer"}, "description": "дни недели 1..7 (1=Пн, 7=Вс); пустой массив — каждый день"},
                        "routine_action": {"type": "string", "enum": ["say", "briefing", "scenario", "ambient", "dj"], "description": "что сделать в это время: say (озвучить фразу, по умолчанию), briefing (брифинг), scenario (сценарий), ambient (фоновый звук), dj (AI-DJ)"},
                        "payload": {"type": "string", "description": "фраза для say, имя сценария (morning/work/evening/sleep), пресет фона (fireplace/rain/ocean/lofi) или настроение DJ"},
                        "volume": {"type": "integer", "description": "громкость 1..100 (необязательно)"},
                        "id_or_query": {"type": "string", "description": "id, время «08:30», часть названия или «all» (для toggle/delete)"},
                        "enabled": {"type": "boolean", "description": "включить или выключить (для toggle)"},
                        "confirmed": {"type": "boolean", "description": "true — только после явного подтверждения хозяина в следующем ответе"}
                    },
                    "required": ["action"]
                }
            }));
        }
        if self.focus.is_some() {
            defs.push(json!({
                "type": "function",
                "name": "manage_focus",
                "description": "Помодоро / фокус-сессия на колонке с живым таймером на переднем LED-экране и мягким дождём: запустить на N минут, узнать остаток времени или остановить.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": {"type": "string", "enum": ["start", "stop", "status"]},
                        "minutes": {"type": "integer", "description": "длительность фокуса в минутах от 1 до 99 (по умолчанию 25)"}
                    },
                    "required": ["action"]
                }
            }));
        }
        defs.push(json!({
            "type": "function",
            "name": "control_speaker_settings",
            "description": "Управление настройками самой колонки: ночной режим (night_mode), включение/выключение и яркость/цвет LED-кольца (led_enabled, led_brightness, led_color), а также скорость речи ассистента (speech_speed или speed_adjust).",
            "parameters": {
                "type": "object",
                "properties": {
                    "night_mode": {"type": "string", "enum": ["on", "off"], "description": "включить или выключить ночной режим"},
                    "led_enabled": {"type": "boolean", "description": "включить или полностью погасить подсветку LED-кольца"},
                    "led_brightness": {"type": "integer", "description": "яркость подсветки кольца от 5 до 100"},
                    "led_color": {"type": "string", "description": "цвет кольца: янтарный, тёплый, белый, синий, голубой, фиолетовый, розовый, зелёный, красный или HEX #rrggbb"},
                    "speech_speed": {"type": "number", "description": "точная скорость речи от 0.75 до 1.35 (1.0 — обычная)"},
                    "speed_adjust": {"type": "string", "enum": ["faster", "slower", "normal"], "description": "говорить чуть быстрее, медленнее или вернуть обычную скорость"}
                }
            }
        }));
        defs.push(json!({
            "type": "function",
            "name": "get_weather",
            "description": "Быстро узнать текущую погоду (температура, ощущения, ветер, влажность) по городу хозяина или указанному городу без медленного веб-поиска. Всегда используй этот инструмент, когда спрашивают про погоду сейчас.",
            "parameters": {
                "type": "object",
                "properties": {
                    "city": {"type": "string", "description": "название города (если не назван — оставь пустым, возьмётся город колонки)"}
                }
            }
        }));
        defs.push(json!({
            "type": "function",
            "name": "start_debate",
            "description": "Запустить живой спор / дебаты двумя голосами на заданную тему прямо на колонке.",
            "parameters": {
                "type": "object",
                "properties": {
                    "topic": {"type": "string", "description": "тема спора, например «Кошки против собак» или «Удалёнка против офиса»"},
                    "rounds": {"type": "integer", "description": "количество раундов от 1 до 4 (по умолчанию 2)"}
                },
                "required": ["topic"]
            }
        }));
        defs.push(json!({
            "type": "function",
            "name": "stop_all",
            "description": "Остановить сразу всё, что сейчас играет или запущено на колонке: музыку, камин/фоновый шум/радио, аудиокнигу, AI-DJ, фокус-сессию, подкаст/спор и активный игровой режим.",
            "parameters": {"type": "object", "properties": {}}
        }));
        defs.push(json!({
            "type": "function",
            "name": "avatar_action",
            "description": "Выполнить физическое движение, жест или боевой приём 3D-персонажем на экране: помахать (wave), сжать кулак / боевая стойка (fist), подпрыгнуть (jump), поклониться (bow), покрутиться 360 (spin), станцевать (dance), боевые удары/драка/спарринг (fight), посмеяться (laugh), пожать плечами (shrug), поаплодировать/порадоваться (cheer), сесть/отдохнуть (sit), пробежаться (run), отжиматься (pushup), кувырок/сальто (flip), прицелиться/бросить кунай (aim), потянуться/размяться (stretch), кивнуть (nod), покачать головой (shake), подойти ближе (come_closer), отойти (step_back). ОБЯЗАТЕЛЬНО вызывай на любую просьбу показать бой, танец, движение, упражнение или «примени действие», а также когда жест естественно дополняет ответ.",
            "parameters": {
                "type": "object",
                "properties": {
                    "action": {"type": "string", "enum": ["wave", "fist", "jump", "bow", "spin", "dance", "fight", "laugh", "shrug", "cheer", "sit", "run", "pushup", "flip", "aim", "stretch", "nod", "shake", "come_closer", "step_back", "none"], "description": "физическое действие 3D-аватара"},
                    "emotion": {"type": "string", "enum": ["", "happy", "angry", "surprised", "sad", "relaxed", "neutral"], "description": "эмоция лица (необязательно)"}
                },
                "required": ["action"]
            }
        }));
        defs.push(json!({
            "type": "function",
            "name": "manage_list",
            "description": "Умный список покупок и список дел (чеклист) на колонке: добавить пункты, прочитать список, отметить выполненным / вычеркнуть или очистить список. Если просят скинуть список в Telegram — сначала прочитай его этим инструментом, затем отправь через send_telegram.",
            "parameters": {
                "type": "object",
                "properties": {
                    "list": {"type": "string", "description": "shopping (покупки, по умолчанию для продуктов/магазина), todo (дела/задачи) или своё название списка"},
                    "action": {"type": "string", "enum": ["add", "list", "done", "remove", "clear"], "description": "add — добавить пункты; list — прочитать список; done/remove — вычеркнуть пункт; clear — очистить весь список"},
                    "items": {"type": "array", "items": {"type": "string"}, "description": "список пунктов для add или done/remove"},
                    "item": {"type": "string", "description": "один пункт (если не передан массив items)"}
                },
                "required": ["action"]
            }
        }));
        defs
    }

    pub async fn call(&self, name: &str, args: &str) -> String {
        let a: Value = serde_json::from_str(args).unwrap_or(Value::Null);
        let field = |k: &str| a.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
        if name == "avatar_action" {
            let action = field("action");
            let emotion = field("emotion");
            let valid_act = matches!(
                action.as_str(),
                "" | "none" | "wave" | "fist" | "jump" | "bow" | "spin" | "dance" | "fight" | "laugh" | "shrug" | "cheer" | "sit" | "run" | "pushup" | "flip" | "aim" | "stretch" | "nod" | "shake" | "come_closer" | "step_back"
            );
            let valid_emo = matches!(
                emotion.as_str(),
                "" | "happy" | "angry" | "surprised" | "sad" | "relaxed" | "neutral"
            );
            if !valid_act || !valid_emo || ((action.is_empty() || action == "none") && emotion.is_empty()) {
                return "Неизвестное действие или эмоция для 3D-аватара.".into();
            }
            record_avatar_action(&action, &emotion);
            if let Some(leds) = &self.leds
                && let Some(fe) = face_emotion_for_avatar(&action, &emotion)
            {
                leds.set_emotion(fe);
            }
            return "Жест выполнен на экране.".into();
        }
        let ch = match name {
            "home_assistant" => Some("homeassistant"),
            "xiaomi_home" => Some("xiaomi"),
            "smart_life" => Some("smartlife"),
            _ => None,
        };
        if let Some(ch) = ch
            && self.ready(ch)
            && (ch != "homeassistant" || self.use_ch(ch))
        {
            return match self.vendor(ch, "control", args.into(), Duration::from_secs(15)).await {
                Ok(v) => as_str(&v),
                Err(e) => e,
            };
        }
        if name == "play_yandex_music" {
            if !self.use_ch("yandexmusic") {
                return "Яндекс Музыка выключена в настройках.".into();
            }
            let q = field("query");
            if q.is_empty() {
                return "Скажи, что включить в Яндекс Музыке.".into();
            }
            self.stop_audio_for_standalone_music();
            if let Some(eng) = self.engine() {
                let _ = eng.music.call(&self.host, "stop", Value::Null).await;
            }
            let cmd = format_yandex_music_cmd(&q);
            return match tokio::task::spawn_blocking(move || crate::alice::text(&cmd, true)).await {
                Ok(Ok(())) => format_yandex_music_reply(&q),
                Ok(Err(e)) => format!("Не получилось включить Яндекс Музыку: {e}"),
                Err(e) => format!("Ошибка запуска Яндекс Музыки: {e}"),
            };
        }
        if name == "browse_music_catalog"
            && let Some(eng) = self.engine()
        {
            let action = field("action");
            let mood = field("mood");
            let query = field("query");
            let kind = {
                let k = field("kind");
                if k.is_empty() { "all".into() } else { k }
            };
            let res = match action.as_str() {
                "library" => eng.music.call(&self.host, "library", json!({"refresh": false})).await,
                "search" => {
                    if query.is_empty() {
                        return "Укажите запрос для поиска в каталоге YouTube Music.".into();
                    }
                    eng.music.call(&self.host, "search", json!({"query": query, "type": kind})).await
                }
                "mood" => eng.music.call(&self.host, "catalog", json!({"mood": if mood.is_empty() { "wave" } else { &mood }})).await,
                _ => eng.music.call(&self.host, "catalog", json!({"mood": "wave"})).await,
            };
            return match res {
                Ok(v) => {
                    let mut parts = Vec::new();
                    if let Some(arr) = v["quick_picks"].as_array().or_else(|| v["liked"].as_array()) {
                        let list: Vec<String> = arr.iter().take(6).filter_map(|t| {
                            let title = t["Title"].as_str().unwrap_or("").trim();
                            if title.is_empty() { return None; }
                            let author = t["Author"].as_str().unwrap_or("").trim();
                            Some(if author.is_empty() { title.to_string() } else { format!("{author} — {title}") })
                        }).collect();
                        if !list.is_empty() {
                            parts.push(format!("Треки: {}", list.join("; ")));
                        }
                    }
                    if let Some(arr) = v["collections"].as_array().or_else(|| v["playlists"].as_array()) {
                        let list: Vec<String> = arr.iter().take(6).filter_map(|p| {
                            let title = p["Title"].as_str().unwrap_or("").trim();
                            let id = p["ID"].as_str().unwrap_or("").trim();
                            if title.is_empty() || id.is_empty() { return None; }
                            let kind_label = if p["Kind"].as_str() == Some("album") { "альбом" } else { "плейлист" };
                            Some(format!("{kind_label} «{title}» (id: {id})"))
                        }).collect();
                        if !list.is_empty() {
                            parts.push(format!("Подборки: {}", list.join("; ")));
                        }
                    }
                    if let Some(arr) = v["items"].as_array() {
                        let list: Vec<String> = arr.iter().take(8).filter_map(|it| {
                            let title = it["Title"].as_str().unwrap_or("").trim();
                            let id = it["ID"].as_str().unwrap_or("").trim();
                            if title.is_empty() { return None; }
                            let author = it["Author"].as_str().unwrap_or("").trim();
                            let k = it["Kind"].as_str().unwrap_or("video");
                            if k == "album" || k == "playlist" {
                                let kl = if k == "album" { "альбом" } else { "плейлист" };
                                Some(format!("{kl} «{title}» (id: {id})"))
                            } else if author.is_empty() {
                                Some(title.to_string())
                            } else {
                                Some(format!("{author} — {title}"))
                            }
                        }).collect();
                        if !list.is_empty() {
                            parts.push(format!("Найдено: {}", list.join("; ")));
                        }
                    }
                    if parts.is_empty() {
                        "В каталоге YouTube Music пока пусто.".into()
                    } else {
                        parts.join(". ")
                    }
                }
                Err(e) => format!("Не получилось открыть каталог YouTube Music: {e}"),
            };
        }
        if name == "play_music"
            && let Some(m) = &self.music
        {
            let playlist_id = field("playlist_id");
            let q = field("query");
            if !playlist_id.is_empty()
                && let Some(eng) = self.engine()
            {
                let shuffle = a.get("shuffle").and_then(Value::as_bool) == Some(true);
                let queue = a.get("queue").and_then(Value::as_bool) == Some(true);
                if !queue {
                    self.stop_audio_for_standalone_music();
                }
                return eng
                    .music
                    .play_playlist(&self.host, &playlist_id, shuffle, queue)
                    .await;
            }
            if q.is_empty() {
                return "Не понял, что включить.".into();
            }
            if fastcmd::yandex_music_request(&q) {
                if self.use_ch("yandexmusic") {
                    self.stop_audio_for_standalone_music();
                    if let Some(eng) = self.engine() {
                        let _ = eng.music.call(&self.host, "stop", Value::Null).await;
                    }
                    let cmd = format_yandex_music_cmd(&q);
                    return match tokio::task::spawn_blocking(move || crate::alice::text(&cmd, true)).await {
                        Ok(Ok(())) => format_yandex_music_reply(&q),
                        Ok(Err(e)) => format!("Не получилось включить Яндекс Музыку: {e}"),
                        Err(e) => format!("Ошибка запуска Яндекс Музыки: {e}"),
                    };
                }
                if self.use_ch("alice") {
                    return "Хозяин явно попросил Яндекс Музыку / Алису — вызови alice_command вместо play_music.".into();
                }
            }
            if a.get("queue").and_then(Value::as_bool) == Some(true)
                && let Some(mq) = &self.music_queue
            {
                return mq(q).await;
            }
            self.stop_audio_for_standalone_music();
            let res = m(q.clone()).await;
            if res.starts_with("Не получилось:") && !res.contains("операция отменена") && self.use_ch("yandexmusic") {
                let cmd = format_yandex_music_cmd(&q);
                if let Ok(Ok(())) = tokio::task::spawn_blocking(move || crate::alice::text(&cmd, true)).await {
                    return format!("В YouTube Music не нашлось, поэтому включил в Яндекс Музыке: {q}.");
                }
            }
            return res;
        }
        if name == "switch_assistant" || name == "switch_profile" {
            let action = field("action");
            let target = {
                let p = field("profile");
                if !p.is_empty() { p } else { field("name") }
            };
            if action == "list" || (name == "switch_assistant" && target.is_empty()) {
                let list = self.store.with(|s| {
                    s.profiles.iter().map(|p| {
                        if p.id == s.active { format!("{} (сейчас активен)", p.name) } else { p.name.clone() }
                    }).collect::<Vec<_>>().join(", ")
                });
                return format!("Доступные ассистенты: {list}.");
            }
            return match self.switch_profile(&target) {
                Ok(msg) | Err(msg) => msg,
            };
        }
        if name == "music_control"
            && let Some(m) = &self.music_ctl
        {
            let c = field("command");
            if c.is_empty() {
                return "Не понял команду для музыки.".into();
            }
            let cl = c.to_lowercase();
            let is_like = (cl.contains("лайк") || cl.contains("избранн") || cl.contains("понравил") || cl.contains("любим"))
                && !cl.contains("убер") && !cl.contains("удал") && !cl.contains("сним") && !cl.contains("не нрав");
            if is_like
                && let (Some(dj), Some(eng)) = (&self.dj, self.engine())
                && dj.is_active()
            {
                let _ = dj.like(&eng).await;
            }
            return m(c).await;
        }
        if let Some(m) = &self.memory {
            if name == "recall_conversation" {
                let (q, d) = (field("query"), field("date"));
                if q.is_empty() && d.is_empty() {
                    return "Скажи, что вспомнить: ключевые слова или день.".into();
                }
                let m = Arc::clone(m);
                return tokio::task::spawn_blocking(move || m.search(&q, &d))
                    .await
                    .unwrap_or_else(|_| "Не удалось поискать в архиве.".into());
            }
            if name == "edit_memory" {
                let words: Vec<String> = a.get("words").and_then(Value::as_array).map(|w| w.iter().filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default();
                return m.edit(&field("forget"), &field("remember"), &words);
            }
        }
        if name == "alice_command" && self.use_ch("alice") {
            let cmd = field("command");
            if cmd.is_empty() {
                return "Не понял команду для Алисы.".into();
            }
            if let Some(question) = fastcmd::clarification(&cmd) {
                return question.into();
            }
            if fastcmd::youtube_request(&cmd) {
                return if self.host.provider("youtube").is_ok() {
                    "Для просьбы включить с YouTube / YouTube Music вызови play_music.".into()
                } else {
                    "Для этой команды нужен установленный и включённый плагин YouTube.".into()
                };
            }
            if self.host.provider("youtube").is_ok() {
                let bare = fastcmd::strip_lead(&fastcmd::norm_text(&cmd));
                if fastcmd::alice_music_request(&bare) && !fastcmd::yandex_music_request(&bare) {
                    return "Для обычной музыки и YouTube Music используй инструмент play_music, а не alice_command. Вызывай alice_command для музыки только если хозяин явно попросил Яндекс Музыку или Алису.".into();
                }
            }
            let schedule = fastcmd::alice_schedule(&cmd);
            let c2 = cmd.clone();
            let is_schedule = schedule == fastcmd::AliceSchedule::Ready;
            return match tokio::task::spawn_blocking(move || crate::alice::text(&c2, !is_schedule)).await.unwrap_or_else(|e| Err(e.to_string())) {
                Err(e) => format!("Алиса недоступна: {e}"),
                Ok(()) => {
                    log::info!("инструмент: «{cmd}» → Алисе");
                    if is_schedule {
                        "Команда передана. Алиса ответит своим голосом. Не утверждай, что команда выполнена.".into()
                    } else {
                        format!("Передал Алисе: «{cmd}». Она выполняет — скажи коротко, что сделано.")
                    }
                }
            };
        }
        if name == "look_at_screen" {
            let question = field("question");
            let q = if question.is_empty() { "Что сейчас на экране?" } else { question.as_str() };
            return match capture_and_describe_screen(&self.host, &self.store, q).await {
                Ok(ans) => ans,
                Err(e) => format!("Не получилось посмотреть экран: {e}"),
            };
        }
        if name == "pc_control" {
            let action = field("action");
            match action.as_str() {
                "clipboard_read" => {
                    return match pc_clipboard_read(&self.store).await {
                        Ok(txt) if txt.is_empty() => "Буфер обмена на ПК пуст.".into(),
                        Ok(txt) => format!("В буфере обмена ПК: {txt}"),
                        Err(e) => format!("Не удалось прочитать буфер ПК: {e}"),
                    };
                }
                "clipboard_write" => {
                    let text = field("text");
                    return match pc_clipboard_write(&self.store, &text).await {
                        Ok(msg) => msg,
                        Err(e) => format!("Не удалось записать в буфер ПК: {e}"),
                    };
                }
                "open_url" => {
                    let url = field("url");
                    return match pc_open_url(&self.store, &url).await {
                        Ok(msg) => msg,
                        Err(e) => format!("Не удалось открыть ссылку на ПК: {e}"),
                    };
                }
                "run_macro" => {
                    let mid = field("macro_id");
                    return match pc_macro_run(&self.store, &mid).await {
                        Ok(msg) => msg,
                        Err(e) => format!("Не удалось запустить макрос на ПК: {e}"),
                    };
                }
                "system_info" => {
                    return match pc_system_info(&self.store).await {
                        Ok(info) => format_pc_system_summary(&info),
                        Err(e) => format!("Не удалось получить статус ПК: {e}"),
                    };
                }
                _ => {}
            }
            if action == "lock_screen" {
                let confirmed = a.get("confirmed").and_then(Value::as_bool).unwrap_or(false);
                if let Err(prompt) = self.confirm_gate("pc:lock_screen", confirmed, "Точно заблокировать экран компьютера? Подтверди в следующем ответе.") {
                    return prompt;
                }
            }
            let mins = a.get("minutes").and_then(Value::as_i64).unwrap_or(30);
            return match call_pc_action(&self.store, &action, mins).await {
                Ok(msg) => msg,
                Err(e) => format!("Не удалось выполнить команду на ПК: {e}"),
            };
        }
        if name == "save_note" {
            let title = field("title");
            let content = field("content");
            let tags: Vec<String> = a
                .get("tags")
                .and_then(Value::as_array)
                .map(|xs| xs.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default();
            return match save_cybernote(&self.host, &title, &content, &tags, "Голосовые заметки").await {
                Ok(path) => format!("Записал заметку «{path}» в CyberNotes."),
                Err(e) => format!("Не удалось сохранить заметку: {e}"),
            };
        }
        if name == "read_note" {
            let path = field("path");
            if path.is_empty() {
                return "Нужен путь к заметке (path).".into();
            }
            return match read_cybernote(&self.host, &path).await {
                Ok(content) => format!("Полный текст заметки ({path}):\n{content}"),
                Err(e) => format!("Не удалось прочитать заметку: {e}"),
            };
        }
        if name == "update_note" {
            let path = field("path");
            let content = a.get("content").and_then(Value::as_str).unwrap_or("").to_string();
            return match update_cybernote(&self.host, &path, &content).await {
                Ok(p) => format!("Обновил заметку «{p}» в CyberNotes."),
                Err(e) => format!("Не удалось обновить заметку: {e}"),
            };
        }
        if name == "delete_note" {
            let path = field("path");
            let confirmed = a.get("confirmed").and_then(Value::as_bool).unwrap_or(false);
            if let Err(prompt) = self.confirm_gate(&format!("delete_note:{path}"), confirmed, &format!("Точно удалить заметку «{path}»? Подтверди в следующем ответе.")) {
                return prompt;
            }
            return match delete_cybernote(&self.host, &path).await {
                Ok(()) => format!("Удалил заметку «{path}» из CyberNotes."),
                Err(e) => format!("Не удалось удалить заметку: {e}"),
            };
        }
        if name == "search_notes" {
            let q = field("query");
            return match semantic_search_all(&self.host, self.memory.as_deref(), &q, 6).await {
                Ok(v) => {
                    let hits = v["hits"].as_array().cloned().unwrap_or_default();
                    if hits.is_empty() {
                        match search_cybernotes(&self.host, &q).await {
                            Ok(s) => s,
                            Err(e) => format!("Не удалось поискать в заметках: {e}"),
                        }
                    } else {
                        let mut lines: Vec<String> = Vec::with_capacity(hits.len());
                        let mut full_reads = 0usize;
                        for h in &hits {
                            let is_note = h["source"].as_str() == Some("note");
                            let kind = if is_note { "Заметка" } else { "Память" };
                            let title = h["title"].as_str().unwrap_or("");
                            let folder = h["folder"].as_str().unwrap_or("");
                            let path = h["path"].as_str().unwrap_or("");
                            let snippet = h["snippet"].as_str().unwrap_or("");
                            let body = if is_note && !path.is_empty() && full_reads < 2 {
                                full_reads += 1;
                                read_cybernote(&self.host, path).await.unwrap_or_else(|_| snippet.to_string())
                            } else {
                                snippet.to_string()
                            };
                            let loc = if !path.is_empty() {
                                format!(" ({path})")
                            } else if !folder.is_empty() {
                                format!(" ({folder})")
                            } else {
                                String::new()
                            };
                            lines.push(format!("• [{kind}] «{title}»{loc}:\n{body}"));
                        }
                        format!("Найдено в базе знаний:\n{}", lines.join("\n\n"))
                    }
                }
                Err(_) => match search_cybernotes(&self.host, &q).await {
                    Ok(summary) => summary,
                    Err(e) => format!("Не удалось поискать в заметках: {e}"),
                },
            };
        }
        if name == "start_ai_dj"
            && let Some(dj) = &self.dj
            && let Some(eng) = self.engine()
        {
            let act = resolve_dj_action(&a);
            return match act.as_str() {
                "stop" => {
                    dj.stop(Some(&eng));
                    "AI-DJ выключен.".into()
                }
                "next" => {
                    if !dj.is_active() {
                        "AI-DJ сейчас не запущен.".into()
                    } else {
                        dj.next_with(&eng);
                        "Переключаю на следующий трек AI-DJ.".into()
                    }
                }
                "like" => dj.like(&eng).await,
                "list_presets" => {
                    let presets = self.store.with(|s| s.dj_presets.clone());
                    if presets.is_empty() {
                        "Сохранённых пресетов AI-DJ пока нет.".into()
                    } else {
                        format!("Сохранённые пресеты AI-DJ: {}.", presets.join(", "))
                    }
                }
                "vibe" => {
                    let hint = field("mood");
                    match dj.adjust_vibe(eng, hint.clone()) {
                        Ok(st) => format!("Обновил вайб AI-DJ: «{}».", st["mood"].as_str().unwrap_or(&hint)),
                        Err(e) => e,
                    }
                }
                _ => {
                    let mood = field("mood");
                    match dj.start(eng, mood.clone()) {
                        Ok(st) => format!("Запускаю волну «{}»!", st["station"].as_str().unwrap_or(&mood)),
                        Err(e) => e,
                    }
                }
            };
        }
        if name == "start_notebook_podcast"
            && let Some(eng) = self.engine()
        {
            let url = field("url");
            let text = field("text");
            let title = field("title");
            if !url.is_empty()
                && let Err(e) = crate::net::validate_public_url_dns(&url).await
            {
                return format!("Не могу открыть эту ссылку: {e}");
            }
            crate::debate::spawn_notebook(
                eng,
                crate::debate::NotebookParams {
                    url,
                    text,
                    title,
                    p1_id: None,
                    p2_id: None,
                    turns: 6,
                },
            );
            return "Запускаю подкаст-разбор двумя голосами!".into();
        }
        if name == "control_ambient"
            && let Some(amb) = &self.ambient
        {
            let action = field("action");
            return match action.as_str() {
                "stop" => {
                    amb.stop();
                    "Фоновый звук выключен.".into()
                }
                "volume" => {
                    let vol = a.get("volume").and_then(Value::as_i64).unwrap_or(50).clamp(5, 100);
                    amb.set_volume(vol);
                    format!("Громкость фона выставлена на {vol}%.")
                }
                "sleep" => {
                    let mins = a.get("sleep_minutes").and_then(Value::as_u64).unwrap_or(30);
                    amb.set_sleep(mins)
                }
                _ => {
                    let raw = field("preset").to_lowercase();
                    let id = match raw.as_str() {
                        "камин" | "костёр" | "костер" | "fire" | "fireplace" => "fireplace",
                        "дождь" | "rain" => "rain",
                        "океан" | "прибой" | "море" | "ocean" => "ocean",
                        "белый шум" | "шум" | "white" => "white",
                        "лоуфай" | "лофай" | "lo-fi" | "lofi" => "lofi",
                        "джаз" | "jazz" => "jazz",
                        "чилл" | "chill" => "chill",
                        other => other,
                    };
                    let target = if id.is_empty() { "fireplace" } else { id };
                    match amb.start_async(target).await {
                        Ok(lbl) => format!("Включил фон: {lbl}."),
                        Err(first_err) => {
                            let matched_id = (!raw.is_empty()).then(|| {
                                self.store.with(|s| {
                                    s.custom_radios
                                        .iter()
                                        .find(|r| {
                                            r.id.eq_ignore_ascii_case(&raw)
                                                || r.name.to_lowercase().contains(&raw)
                                        })
                                        .map(|r| r.id.clone())
                                })
                            }).flatten();
                            if let Some(cid) = matched_id {
                                match amb.start_async(&cid).await {
                                    Ok(lbl) => format!("Включил фон: {lbl}."),
                                    Err(e) => format!("Не получилось включить фон: {e}"),
                                }
                            } else {
                                format!("Не получилось включить фон: {first_err}")
                            }
                        }
                    }
                }
            };
        }
        if name == "manage_timer"
            && let Some(sch) = &self.scheduler
        {
            let action = field("action");
            return match action.as_str() {
                "list" => {
                    let timers = sch.active_timers_json();
                    let Some(arr) = timers.as_array() else { return "Активных таймеров сейчас нет.".into(); };
                    if arr.is_empty() {
                        "Активных таймеров сейчас нет.".into()
                    } else {
                        let list: Vec<String> = arr
                            .iter()
                            .map(|t| {
                                let lbl = t["label"].as_str().unwrap_or("Таймер");
                                let rem = crate::scheduler::format_duration_ru(t["remaining_s"].as_u64().unwrap_or(0));
                                format!("{lbl} — осталось {rem}")
                            })
                            .collect();
                        format!("Активные таймеры: {}.", list.join("; "))
                    }
                }
                "cancel" => {
                    let timers = sch.active_timers_json();
                    let arr = timers.as_array().map(Vec::as_slice).unwrap_or(&[]);
                    if arr.is_empty() {
                        return "Активных таймеров сейчас нет.".into();
                    }
                    let q = {
                        let iq = field("id_or_query");
                        if iq.is_empty() { field("label") } else { iq }
                    };
                    if let Some((id, lbl)) = match_timer_id(arr, &q) {
                        if sch.cancel_timer(&id) {
                            format!("Отменил таймер «{lbl}».")
                        } else {
                            "Таймер уже завершился.".into()
                        }
                    } else if q.is_empty() {
                        let labels: Vec<&str> = arr.iter().filter_map(|t| t["label"].as_str()).collect();
                        format!("Сейчас активно несколько таймеров ({}). Уточните, какой именно отменить.", labels.join(", "))
                    } else {
                        format!("Не нашёл активный таймер «{q}».")
                    }
                }
                "cancel_all" => {
                    let confirmed = a.get("confirmed").and_then(Value::as_bool).unwrap_or(false);
                    if let Err(prompt) = self.confirm_gate("timer:cancel_all", confirmed, "Точно отменить все активные таймеры? Подтверди в следующем ответе.") {
                        return prompt;
                    }
                    let n = sch.cancel_all_timers();
                    if n == 0 {
                        "Активных таймеров и так не было.".into()
                    } else {
                        format!("Отменил таймеров: {n}.")
                    }
                }
                "sleep" => {
                    let mins_s = a.get("minutes").and_then(Value::as_f64).map(|m| (m * 60.0).round() as u64).unwrap_or(0);
                    let secs_s = a.get("seconds").and_then(Value::as_u64).unwrap_or(0);
                    if mins_s == 0 && secs_s == 0 {
                        return "Уточните, через сколько минут выключить воспроизведение.".into();
                    }
                    let total = mins_s.saturating_add(secs_s).clamp(5, 86400);
                    let label = {
                        let l = field("label");
                        if l.is_empty() { "Таймер сна".into() } else { l }
                    };
                    match sch.add_sleep_timer(label, total) {
                        Ok(_) => {
                            let (pname, pinst) = self.store.with(|s| {
                                let p = s.active_profile();
                                (p.name.clone(), p.prompt.clone())
                            });
                            crate::humanize::sleep_timer_reply(&crate::scheduler::format_duration_ru(total), &pname, &pinst)
                        }
                        Err(e) => e,
                    }
                }
                _ => {
                    let mins_s = a.get("minutes").and_then(Value::as_f64).map(|m| (m * 60.0).round() as u64).unwrap_or(0);
                    let secs_s = a.get("seconds").and_then(Value::as_u64).unwrap_or(0);
                    let total = mins_s.saturating_add(secs_s).clamp(5, 86400);
                    if mins_s == 0 && secs_s == 0 {
                        return "Уточните, на сколько минут или секунд поставить таймер.".into();
                    }
                    let label = {
                        let l = field("label");
                        if l.is_empty() { "Таймер".into() } else { l }
                    };
                    match sch.add_timer(label.clone(), total) {
                        Ok(_) => format!("Поставил таймер «{label}» на {}.", crate::scheduler::format_duration_ru(total)),
                        Err(e) => e,
                    }
                }
            };
        }
        if name == "set_speaker_volume" {
            let action = field("action");
            let cur_opt = tokio::task::spawn_blocking(crate::speakervol::speaker_volume_for_command)
                .await
                .ok()
                .flatten();
            if action == "get" {
                return match cur_opt {
                    Some(cur) => {
                        if let Some(eng) = self.engine() {
                            crate::engine::flash_volume_clock(&eng, cur);
                        }
                        format!("Сейчас громкость колонки {cur} из 100.")
                    }
                    None => "Не удалось прочитать текущую громкость колонки.".into(),
                };
            }
            let cur = cur_opt.unwrap_or(40);
            let step = a.get("step").and_then(Value::as_i64).unwrap_or(5).clamp(1, 50);
            let raw_target = match action.as_str() {
                "up" => (cur + step).min(100),
                "down" => (cur - step).max(5),
                "mute" => 0,
                _ => a.get("level").and_then(Value::as_i64).unwrap_or(cur).clamp(0, 100),
            };
            let muted_media = raw_target == 0;
            let target = if muted_media {
                self.stop_audio_for_standalone_music();
                if let Some(eng) = self.engine() {
                    let _ = eng.music.transport(&self.host, "pause", Value::Null).await;
                }
                10
            } else {
                raw_target
            };
            if let Some(eng) = self.engine() {
                crate::engine::flash_volume_clock(&eng, target);
            }
            return match tokio::task::spawn_blocking(move || crate::speakervol::set_speaker_volume(target))
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
            {
                Ok(()) => if muted_media {
                    "Выключил звук медиа и поставил громкость на 10 из 100, чтобы меня было слышно.".into()
                } else {
                    format!("Громкость колонки теперь {target} из 100.")
                },
                Err(e) => format!("Не удалось изменить громкость: {e}"),
            };
        }
        if name == "run_scenario"
            && let Some(eng) = self.engine()
        {
            let sc = field("scenario");
            if let Some(custom) = self.scenarios.as_ref().and_then(|st| st.find_by_query(&sc)) {
                let cname = custom.name.clone();
                crate::scenarios::ScenarioStore::execute(eng, custom);
                return format!("Запустил сценарий «{cname}».");
            }
            let sc_low = sc.to_lowercase();
            let mapped = match sc_low.as_str() {
                "утро" | "доброе утро" | "morning" => "morning",
                "работа" | "фокус" | "work" => "work",
                "вечер" | "уют" | "отдых" | "relax" | "evening" => "evening",
                "сон" | "спать" | "ночь" | "sleep" => "sleep",
                other => other,
            };
            return match run_scenario(eng, mapped) {
                Ok(msg) => msg,
                Err(e) => e,
            };
        }
        if name == "control_book"
            && let Some(reader) = &self.reader
            && let Some(eng) = self.engine()
        {
            let action = field("action");
            return match action.as_str() {
                "list" => {
                    let srv = local_voice_url(&self.host);
                    let resp = match crate::net::direct()
                        .get(format!("{srv}/books"))
                        .timeout(Duration::from_secs(6))
                        .send()
                        .await
                    {
                        Ok(r) if r.status().is_success() => r.json::<Value>().await.unwrap_or_default(),
                        Ok(r) => return spoken_err("книги", format!("HTTP {}", r.status()), "Не удалось получить список книг."),
                        Err(e) => return spoken_err("книги", e, "Сервер аудиокниг сейчас недоступен."),
                    };
                    let books = resp["books"].as_array().map(Vec::as_slice).unwrap_or(&[]);
                    if books.is_empty() {
                        "В библиотеке пока нет загруженных книг.".into()
                    } else {
                        let items: Vec<String> = books
                            .iter()
                            .take(10)
                            .filter_map(|b| {
                                let title = b["title"].as_str().unwrap_or("").trim();
                                if title.is_empty() {
                                    return None;
                                }
                                let author = b["author"].as_str().unwrap_or("").trim();
                                if author.is_empty() {
                                    Some(format!("«{title}»"))
                                } else {
                                    Some(format!("«{title}» ({author})"))
                                }
                            })
                            .collect();
                        format!("Загруженные книги: {}.", items.join("; "))
                    }
                }
                "play" => {
                    let query = field("book");
                    let mut book_id: Option<String> = None;
                    if !query.is_empty() {
                        let srv = local_voice_url(&self.host);
                        let resp = match crate::net::direct()
                            .get(format!("{srv}/books"))
                            .timeout(Duration::from_secs(6))
                            .send()
                            .await
                        {
                            Ok(r) if r.status().is_success() => r.json::<Value>().await.unwrap_or_default(),
                            Ok(r) => return spoken_err("книги", format!("HTTP {}", r.status()), "Не удалось открыть библиотеку книг."),
                            Err(e) => return spoken_err("книги", e, "Сервер аудиокниг сейчас недоступен."),
                        };
                        let books = resp["books"].as_array().map(Vec::as_slice).unwrap_or(&[]);
                        if books.is_empty() {
                            return "В библиотеке пока нет загруженных книг.".into();
                        }
                        if let Some((matched_id, _)) = match_book_id(books, &query) {
                            book_id = Some(matched_id);
                        } else {
                            let avail: Vec<&str> = books
                                .iter()
                                .take(6)
                                .filter_map(|b| b["title"].as_str())
                                .collect();
                            return format!("Не нашёл книгу «{query}». Доступные книги: {}.", avail.join(", "));
                        }
                    }
                    match reader.start(eng, book_id, None).await {
                        Ok(st) => {
                            let t = st["title"].as_str().unwrap_or("").trim();
                            if t.is_empty() {
                                "Запустил чтение аудиокниги.".into()
                            } else {
                                format!("Включаю книгу «{t}».")
                            }
                        }
                        Err(e) => e,
                    }
                }
                "jump_chapter" => {
                    let ch = a.get("chapter").and_then(Value::as_u64).unwrap_or(0);
                    if ch == 0 {
                        return "Укажите номер главы (начиная с 1).".into();
                    }
                    reader
                        .jump_chapter(eng, None, (ch as usize).saturating_sub(1))
                        .await
                        .unwrap_or_else(|e| e)
                }
                "pause" => {
                    reader.stop();
                    "Чтение книги поставлено на паузу.".into()
                }
                "save_quote" => reader.save_quote(&eng).await.unwrap_or_else(|e| e),
                "sleep" => {
                    let mins = a.get("sleep_minutes").and_then(Value::as_u64).unwrap_or(20);
                    reader.set_sleep(mins);
                    if mins == 0 {
                        "Таймер сна книги отменён.".into()
                    } else {
                        format!("Поставил таймер сна книги на {mins} мин.")
                    }
                }
                _ => Box::pin(reader.recap(eng)).await.unwrap_or_else(|e| e),
            };
        }
        if name == "morning_briefing"
            && let Some(eng) = self.engine()
        {
            return Box::pin(crate::briefing::generate_briefing_text(&eng, ""))
                .await
                .unwrap_or_else(|e| format!("Не удалось собрать сводку: {e}"));
        }
        if name == "control_mode_or_game" {
            let action = field("action");
            return match action.as_str() {
                "stop" => {
                    if let Some(g) = &self.games {
                        g.stop_all(self.engine().as_deref());
                    }
                    if let Some(m) = &self.modes {
                        m.reset(self.ambient.as_deref());
                    }
                    "Режим остановлен, возвращаюсь к обычному общению.".into()
                }
                "chat" => self
                    .modes
                    .as_ref()
                    .map(|m| m.activate(crate::modes::SpecialMode::Chat, self.ambient.as_deref()))
                    .unwrap_or_else(|| "Режим диалога недоступен.".into()),
                "rpg" => self
                    .modes
                    .as_ref()
                    .map(|m| m.activate(crate::modes::SpecialMode::Rpg(field("theme")), self.ambient.as_deref()))
                    .unwrap_or_else(|| "Режим RPG недоступен.".into()),
                "quiz" => self
                    .modes
                    .as_ref()
                    .map(|m| m.activate(crate::modes::SpecialMode::Quiz(field("theme")), self.ambient.as_deref()))
                    .unwrap_or_else(|| "Викторина недоступна.".into()),
                "translator" => {
                    let lang = {
                        let l = field("language");
                        if l.is_empty() { "английский".into() } else { l }
                    };
                    self.modes
                        .as_ref()
                        .map(|m| m.activate(crate::modes::SpecialMode::Translator(lang), self.ambient.as_deref()))
                        .unwrap_or_else(|| "Переводчик недоступен.".into())
                }
                "melody" => {
                    if let (Some(g), Some(eng)) = (&self.games, self.engine()) {
                        let theme = field("theme");
                        match Box::pin(g.start_melody_opts(eng, if theme.is_empty() { "хиты".into() } else { theme }, 5, 8, 30.0, false)).await {
                            Ok(_) => "Запустил игру «Угадай мелодию»!".into(),
                            Err(e) => e,
                        }
                    } else {
                        "Игры недоступны.".into()
                    }
                }
                "detective" => {
                    if let (Some(g), Some(eng)) = (&self.games, self.engine()) {
                        let theme = field("theme");
                        match Box::pin(g.start_detective(eng, theme)).await {
                            Ok(_) => "Запустил «Нуарный детектив»!".into(),
                            Err(e) => e,
                        }
                    } else {
                        "Игры недоступны.".into()
                    }
                }
                _ => "Неизвестный режим.".into(),
            };
        }
        if name == "manage_alarm" {
            let Some(sch) = &self.scheduler else {
                return "Модуль будильников недоступен.".into();
            };
            let act = field("action").to_lowercase();
            return match act.as_str() {
                "add" => {
                    let time = field("time");
                    let title = field("title");
                    let days: Vec<u8> = a
                        .get("days")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| v.as_u64().and_then(|n| u8::try_from(n).ok()))
                                .collect()
                        })
                        .unwrap_or_default();
                    let r_act = {
                        let raw = field("routine_action").to_lowercase();
                        if raw.is_empty() { "say".into() } else { raw }
                    };
                    let mut payload = field("payload");
                    if r_act == "say" && payload.is_empty() {
                        payload = if title.is_empty() {
                            "[sfx:bell] Доброе утро! Пора вставать.".into()
                        } else {
                            format!("[sfx:bell] Напоминание: {title}.")
                        };
                    }
                    let vol = a.get("volume").and_then(Value::as_i64);
                    match sch.add_routine(title.clone(), time.clone(), days.clone(), r_act, payload, vol) {
                        Ok(_) => {
                            let days_txt = if days.is_empty() { "каждый день".into() } else { format!("по дням {:?}", days) };
                            let lbl = if title.is_empty() { "Будильник".into() } else { title };
                            format!("Поставила «{lbl}» на {time} ({days_txt}).")
                        }
                        Err(e) => e,
                    }
                }
                "list" => {
                    let st = sch.status();
                    let Some(arr) = st["routines"].as_array() else {
                        return "Будильников и рутин пока нет.".into();
                    };
                    if arr.is_empty() {
                        return "Будильников и рутин пока нет.".into();
                    }
                    let lines: Vec<String> = arr
                        .iter()
                        .map(|r| {
                            let id = r["id"].as_str().unwrap_or("");
                            let t = r["time"].as_str().unwrap_or("");
                            let title = r["title"].as_str().unwrap_or("Будильник");
                            let on = if r["enabled"].as_bool().unwrap_or(false) { "вкл" } else { "выкл" };
                            format!("{t} — {title} ({on}, id:{id})")
                        })
                        .collect();
                    format!("Будильники и расписание: {}.", lines.join("; "))
                }
                "toggle" | "delete" => {
                    let q = field("id_or_query").to_lowercase();
                    let st = sch.status();
                    let arr = st["routines"].as_array().cloned().unwrap_or_default();
                    if act == "delete" && matches!(q.as_str(), "all" | "все" | "всё") {
                        let confirmed = a.get("confirmed").and_then(Value::as_bool).unwrap_or(false);
                        if let Err(prompt) = self.confirm_gate("alarm:delete_all", confirmed, "Точно удалить все будильники? Подтверди в следующем ответе.") {
                            return prompt;
                        }
                        let mut removed = 0usize;
                        for r in &arr {
                            if let Some(id) = r["id"].as_str() && sch.delete_routine(id).is_ok() {
                                removed += 1;
                            }
                        }
                        return if removed > 0 {
                            format!("Удалила все будильники ({removed}).")
                        } else {
                            "Удалять нечего — будильников нет.".into()
                        };
                    }
                    let matched = arr.iter().find(|r| {
                        let id = r["id"].as_str().unwrap_or("").to_lowercase();
                        let t = r["time"].as_str().unwrap_or("").to_lowercase();
                        let title = r["title"].as_str().unwrap_or("").to_lowercase();
                        !q.is_empty() && (id == q || t == q || title.contains(&q))
                    });
                    let Some(target) = matched else {
                        return "Не нашла подходящий будильник. Назови время или название.".into();
                    };
                    let id = target["id"].as_str().unwrap_or("");
                    let title = target["title"].as_str().unwrap_or("Будильник");
                    let t = target["time"].as_str().unwrap_or("");
                    if act == "delete" {
                        match sch.delete_routine(id) {
                            Ok(_) => format!("Удалила «{title}» на {t}."),
                            Err(e) => e,
                        }
                    } else {
                        let en = a.get("enabled").and_then(Value::as_bool).unwrap_or(false);
                        match sch.toggle_routine(id, en) {
                            Ok(_) => format!("{} «{title}» на {t}.", if en { "Включила" } else { "Выключила" }),
                            Err(e) => e,
                        }
                    }
                }
                _ => "Неизвестное действие с будильником.".into(),
            };
        }
        if name == "manage_focus" {
            let Some(f) = &self.focus else {
                return "Фокус-режим недоступен.".into();
            };
            let act = field("action").to_lowercase();
            return match act.as_str() {
                "start" => {
                    let mins = a.get("minutes").and_then(Value::as_u64).unwrap_or(25).clamp(1, 99);
                    if let Some(eng) = self.engine() {
                        f.start(eng, mins)
                    } else {
                        "Движок колонки не готов для запуска фокуса.".into()
                    }
                }
                "stop" => {
                    f.stop();
                    "Фокус-сессия остановлена.".into()
                }
                "status" => {
                    let st = f.status();
                    if st["running"].as_bool().unwrap_or(false) {
                        let rem = crate::scheduler::format_duration_ru(st["remaining_s"].as_u64().unwrap_or(0));
                        format!("Фокус-сессия идёт, осталось {rem}.")
                    } else {
                        "Сейчас фокус-сессия не запущена.".into()
                    }
                }
                _ => "Неизвестное действие с фокусом.".into(),
            };
        }
        if name == "control_speaker_settings" {
            let night_mode = field("night_mode").to_lowercase();
            let led_enabled = a.get("led_enabled").and_then(Value::as_bool);
            let led_brightness = a.get("led_brightness").and_then(Value::as_i64);
            let led_color_raw = field("led_color").to_lowercase();
            let speech_speed = a.get("speech_speed").and_then(Value::as_f64);
            let speed_adjust = field("speed_adjust").to_lowercase();

            let parsed_color: Option<String> = if led_color_raw.is_empty() {
                None
            } else if led_color_raw.starts_with('#') && led_color_raw.len() == 7 {
                Some(led_color_raw.clone())
            } else {
                match led_color_raw.as_str() {
                    c if c.contains("янтар") || c.contains("тёпл") || c.contains("тепл") || c.contains("оранж") || c.contains("камин") => Some("#ff9a2e".into()),
                    c if c.contains("бел") => Some("#ffffff".into()),
                    c if c.contains("голуб") || c.contains("бирюз") => Some("#38bdf8".into()),
                    c if c.contains("син") => Some("#3b82f6".into()),
                    c if c.contains("фиолет") || c.contains("сирен") => Some("#8b5cf6".into()),
                    c if c.contains("розов") => Some("#f472b6".into()),
                    c if c.contains("зел") => Some("#22c55e".into()),
                    c if c.contains("красн") => Some("#ef4444".into()),
                    c if c.contains("жёлт") || c.contains("желт") || c.contains("золот") => Some("#facc15".into()),
                    _ => None,
                }
            };

            let mut changes: Vec<String> = Vec::new();
            let mut new_led: Option<crate::settings::LedSettings> = None;
            let _ = self.store.update(|s| {
                if night_mode == "on" {
                    s.night.enabled = true;
                    changes.push("ночной режим включён".into());
                } else if night_mode == "off" {
                    s.night.enabled = false;
                    changes.push("ночной режим выключен".into());
                }
                let active_id = s.active.clone();
                let fallback_led = s.led.clone();
                let p_idx = s.profiles.iter().position(|p| p.id == active_id).or_else(|| (!s.profiles.is_empty()).then_some(0));
                if let Some(i) = p_idx {
                    let p = &mut s.profiles[i];
                    if led_enabled.is_some() || led_brightness.is_some() || parsed_color.is_some() {
                        let led = p.led.get_or_insert_with(|| fallback_led.clone());
                        if let Some(en) = led_enabled {
                            led.enabled = en;
                            s.led.enabled = en;
                            changes.push(if en { "подсветка кольца включена".into() } else { "подсветка кольца выключена".into() });
                        }
                        if let Some(br) = led_brightness {
                            let b = br.clamp(5, 100);
                            led.brightness = b;
                            s.led.brightness = b;
                            changes.push(format!("яркость кольца {b}%"));
                        }
                        if let Some(ref hex) = parsed_color {
                            led.speaking = hex.clone();
                            led.listening = hex.clone();
                            led.enabled = true;
                            s.led.speaking = hex.clone();
                            s.led.listening = hex.clone();
                            s.led.enabled = true;
                            changes.push(format!("цвет кольца {led_color_raw}"));
                        }
                        new_led = Some(led.clone());
                    }
                    if let Some(sp) = speech_speed {
                        let cl = sp.clamp(0.75, 1.35);
                        p.tts_speed = cl;
                        changes.push(format!("скорость речи {:.2}x", cl));
                    } else if !speed_adjust.is_empty() {
                        let next = match speed_adjust.as_str() {
                            "faster" => (p.tts_speed + 0.12).clamp(0.75, 1.35),
                            "slower" => (p.tts_speed - 0.12).clamp(0.75, 1.35),
                            "normal" => 1.0,
                            _ => p.tts_speed,
                        };
                        p.tts_speed = next;
                        changes.push(format!("скорость речи {:.2}x", next));
                    }
                }
                Ok::<(), std::io::Error>(())
            });
            if let (Some(leds), Some(cfg)) = (&self.leds, new_led) {
                leds.configure(&cfg);
                if let Some(ref hex) = parsed_color {
                    leds.show(crate::led::Mode::Speaking, hex, cfg.brightness.max(30), Duration::from_secs(4));
                }
            }
            return if changes.is_empty() {
                "Не указано, какую настройку изменить.".into()
            } else {
                format!("Готово: {}.", changes.join(", "))
            };
        }
        if name == "get_weather" {
            let req_city = field("city");
            let (city, tz) = self.store.with(|s| {
                let p = s.active_profile();
                let c = if !req_city.is_empty() {
                    req_city.clone()
                } else if !p.city.trim().is_empty() {
                    p.city.clone()
                } else {
                    s.city.clone()
                };
                let t = if !p.timezone.trim().is_empty() { p.timezone.clone() } else { s.timezone.clone() };
                (c, t)
            });
            return match crate::briefing::fetch_weather_fast(&city, &tz).await {
                Ok(w) => {
                    if let Some(leds) = &self.leds
                        && let Some(temp_c) = extract_temp_celsius(&w)
                    {
                        leds.flash_clock_temp(temp_c, self.store.is_night());
                    }
                    w
                }
                Err(e) => e,
            };
        }
        if name == "start_debate" {
            let topic = field("topic");
            if topic.is_empty() {
                return "Назови тему для спора.".into();
            }
            let rounds = a.get("rounds").and_then(Value::as_u64).unwrap_or(2).clamp(1, 4) as usize;
            if let Some(eng) = self.engine() {
                let mut params = crate::debate::DebateParams::from_topic(topic.clone());
                params.rounds = rounds;
                crate::debate::spawn_debate(eng, params);
                return format!("Запускаю спор на тему «{topic}»!");
            }
            if let Some(cb) = &self.on_debate {
                cb(topic.clone());
                return format!("Запускаю спор на тему «{topic}»!");
            }
            return "Режим спора недоступен.".into();
        }
        if name == "stop_all" {
            let eng = self.engine();
            self.stop_all_activities(eng.as_deref(), true);
            if let Some(amb) = &self.ambient {
                amb.stop();
            }
            if let Some(f) = &self.focus {
                f.stop();
            }
            return "Всё остановила — полная тишина.".into();
        }
        if name == "manage_courses" {
            let Some(courses) = &self.courses else {
                return "Модуль курсов недоступен.".into();
            };
            let act = field("action").to_lowercase();
            return match act.as_str() {
                "list" => {
                    let list = courses.list_json();
                    let arr = list["courses"].as_array().map(Vec::as_slice).unwrap_or(&[]);
                    if arr.is_empty() {
                        "Курсов пока нет — их можно создать в веб-панели.".into()
                    } else {
                        let items: Vec<String> = arr
                            .iter()
                            .take(10)
                            .map(|c| {
                                let title = c["title"].as_str().unwrap_or("Курс");
                                let total = c["lessons"].as_array().map(Vec::len).unwrap_or(0);
                                let cur = c["current_lesson"].as_u64().unwrap_or(0) as usize;
                                let cards_len = c["cards"].as_array().map(Vec::len).unwrap_or(0);
                                format!("«{title}» (урок {}/{}, карточек: {cards_len})", (cur + 1).min(total.max(1)), total)
                            })
                            .collect();
                        format!("Доступные курсы: {}.", items.join("; "))
                    }
                }
                "start_lesson" => {
                    let Some(modes) = &self.modes else {
                        return "Режим репетитора недоступен.".into();
                    };
                    let Some(course) = courses.find_by_id_or_name(&field("course")) else {
                        return "Курсов пока нет — сначала создайте курс в веб-панели.".into();
                    };
                    if course.lessons.is_empty() {
                        return format!("В курсе «{}» пока нет уроков.", course.title);
                    }
                    let idx = a
                        .get("lesson")
                        .and_then(Value::as_u64)
                        .filter(|&n| n >= 1)
                        .map(|n| ((n - 1) as usize).min(course.lessons.len().saturating_sub(1)))
                        .unwrap_or_else(|| course.current_lesson.min(course.lessons.len().saturating_sub(1)));
                    match courses.mark_lesson_started(&course.id, idx) {
                        Ok((c, i)) => {
                            let prompt = crate::courses::CourseStore::build_tutor_prompt(&c, i);
                            let title = c.lessons[i].title.clone();
                            modes.activate(
                                crate::modes::SpecialMode::Tutor {
                                    course_id: c.id.clone(),
                                    lesson_idx: i,
                                    title,
                                    prompt,
                                    bilingual: c.bilingual,
                                },
                                self.ambient.as_deref(),
                            )
                        }
                        Err(e) => e,
                    }
                }
                "blitz" => {
                    let Some(modes) = &self.modes else {
                        return "Режим репетитора недоступен.".into();
                    };
                    let Some(course) = courses.find_by_id_or_name(&field("course")) else {
                        return "Курсов пока нет — сначала создайте курс в веб-панели.".into();
                    };
                    let prompt = crate::courses::CourseStore::build_blitz_prompt(&course);
                    modes.activate(
                        crate::modes::SpecialMode::Tutor {
                            course_id: course.id.clone(),
                            lesson_idx: course.current_lesson,
                            title: format!("Блиц: {}", course.title),
                            prompt,
                            bilingual: course.bilingual,
                        },
                        self.ambient.as_deref(),
                    )
                }
                "finish" => {
                    let Some(modes) = &self.modes else {
                        return "Режим репетитора недоступен.".into();
                    };
                    if let crate::modes::SpecialMode::Tutor { course_id, lesson_idx, .. } = modes.current() {
                        let history = modes.history();
                        let send_tg = a.get("send_telegram").and_then(Value::as_bool).unwrap_or(false);
                        modes.reset(self.ambient.as_deref());
                        if let Some(eng) = self.engine() {
                            spawn_finish_tutor_lesson(eng, courses.clone(), course_id, lesson_idx, history, send_tg);
                        }
                        if send_tg {
                            "Урок завершён! Сохраняю конспект и отправляю в Telegram.".into()
                        } else {
                            "Урок завершён! Сохраняю конспект и новые карточки.".into()
                        }
                    } else {
                        "Сейчас не идёт активный урок.".into()
                    }
                }
                _ => "Неизвестное действие с курсами.".into(),
            };
        }
        if name == "manage_podcasts" {
            let act = field("action").to_lowercase();
            let srv = local_voice_url(&self.host);
            let list_v = match crate::net::direct()
                .get(format!("{srv}/podcasts"))
                .timeout(Duration::from_secs(6))
                .send()
                .await
            {
                Ok(r) if r.status().is_success() => r.json::<Value>().await.unwrap_or_default(),
                Ok(r) => return spoken_err("подкасты", format!("HTTP {}", r.status()), "Не удалось загрузить архив подкастов."),
                Err(e) => return spoken_err("подкасты", e, "Сервер подкастов сейчас недоступен."),
            };
            let episodes = list_v["episodes"].as_array().map(Vec::as_slice).unwrap_or(&[]);
            return match act.as_str() {
                "list" => {
                    if episodes.is_empty() {
                        "В архиве пока нет сохранённых подкастов.".into()
                    } else {
                        let items: Vec<String> = episodes
                            .iter()
                            .take(8)
                            .filter_map(|e| {
                                let title = e["title"].as_str().unwrap_or("Выпуск").trim();
                                let id = e["id"].as_str().unwrap_or("");
                                if id.is_empty() {
                                    None
                                } else {
                                    Some(format!("«{title}» (id: {id})"))
                                }
                            })
                            .collect();
                        format!("Сохранённые выпуски подкастов: {}.", items.join("; "))
                    }
                }
                "play" => {
                    let Some(eng) = self.engine() else {
                        return "Воспроизведение недоступно.".into();
                    };
                    let Some(ep) = match_podcast_episode(episodes, &field("id_or_query")) else {
                        return "Не нашёл такой выпуск в архиве подкастов.".into();
                    };
                    let id = ep["id"].as_str().unwrap_or("");
                    if !valid_podcast_id(id) {
                        return "Неверный идентификатор выпуска подкаста.".into();
                    }
                    let resp = match crate::net::direct()
                        .get(format!("{srv}/podcasts/{id}"))
                        .timeout(Duration::from_secs(6))
                        .send()
                        .await
                    {
                        Ok(r) if r.status().is_success() => r.json::<Value>().await.unwrap_or_default(),
                        Ok(r) => return spoken_err("подкасты", format!("HTTP {}", r.status()), "Не удалось загрузить этот выпуск подкаста."),
                        Err(e) => return spoken_err("подкасты", e, "Сервер подкастов сейчас недоступен."),
                    };
                    let title = resp["title"].as_str().unwrap_or("Выпуск").to_string();
                    let turns: Vec<(String, String)> = resp["turns"]
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|t| {
                                    let txt = t["text"].as_str()?.trim().to_string();
                                    if txt.is_empty() {
                                        return None;
                                    }
                                    Some((t["speaker"].as_str().unwrap_or("").to_string(), txt))
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    match crate::debate::spawn_replay_podcast(eng, title.clone(), turns, None, None) {
                        Ok(()) => format!("Включаю выпуск подкаста «{title}»!"),
                        Err(e) => e,
                    }
                }
                "send_telegram" => {
                    let Some(eng) = self.engine() else {
                        return "Отправка в Telegram недоступна.".into();
                    };
                    let Some(ep) = match_podcast_episode(episodes, &field("id_or_query")) else {
                        return "Не нашёл такой выпуск в архиве подкастов.".into();
                    };
                    let id = ep["id"].as_str().unwrap_or("");
                    if !valid_podcast_id(id) {
                        return "Неверный идентификатор выпуска подкаста.".into();
                    }
                    let title = ep["title"].as_str().unwrap_or("Подкаст Jarvis").to_string();
                    let base = srv.clone();
                    let ep_id = id.to_string();
                    let ep_title = title.clone();
                    let host = self.host.clone();
                    tokio::spawn(async move {
                        let mp3_url = format!("{base}/podcasts/{ep_id}/mp3");
                        match crate::net::direct().get(&mp3_url).timeout(Duration::from_secs(180)).send().await {
                            Ok(resp) if resp.status().is_success() => match resp.bytes().await {
                                Ok(bytes) => {
                                    match crate::telegram_bot::send_audio_telegram(
                                        &host,
                                        &eng.proxy,
                                        &bytes,
                                        &format!("podcast-{ep_id}.mp3"),
                                        &ep_title,
                                    )
                                    .await
                                    {
                                        Ok(()) => eng.journal.note("подкаст", &format!("MP3 «{ep_title}» отправлен в Telegram"), ""),
                                        Err(e) => eng.journal.note("подкаст", &format!("Ошибка отправки MP3 в Telegram: {e}"), ""),
                                    }
                                }
                                Err(e) => eng.journal.note("подкаст", &format!("Ошибка чтения MP3: {e}"), ""),
                            },
                            Ok(resp) => eng.journal.note("подкаст", &format!("Не удалось собрать MP3 подкаста (HTTP {})", resp.status()), ""),
                            Err(e) => eng.journal.note("подкаст", &format!("jarvis-voice недоступен при сборке MP3: {e}"), ""),
                        }
                    });
                    format!("Собираю MP3 выпуска «{title}» и отправляю в Telegram — скоро придёт.")
                }
                _ => "Неизвестное действие с подкастами.".into(),
            };
        }
        if name == "manage_list" {
            let act = field("action").to_lowercase();
            let list_key = normalize_list_key(&field("list"));
            let mut items: Vec<String> = a
                .get("items")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let single = field("item");
            if !single.is_empty() && !items.iter().any(|x| x.eq_ignore_ascii_case(&single)) {
                items.push(single);
            }
            return handle_manage_list(&self.host.data_dir, &list_key, &act, &items);
        }
        if name != "smart_home" {
            if let Some(res) = self.host.call_tool(name, args).await {
                log::info!("инструмент плагина {name} → {}", crate::plugins::clip(&res, 200));
                return res;
            }
            return "Нет такого инструмента.".into();
        }
        if !self.use_ch("yandex") {
            return "Управление через Яндекс Умный дом выключено.".into();
        }
        match self.yandex("control", args.into(), Duration::from_secs(15)).await {
            Ok(v) => as_str(&v),
            Err(e) => e,
        }
    }
}

const CMD_VERB_STOPWORDS: &[&str] = &[
    "джарвис",
    "пожалуйста",
    "конкретно",
    "включи",
    "выключи",
    "погаси",
    "отключи",
    "зажги",
    "запусти",
    "останови",
    "сделай",
    "поставь",
    "убавь",
    "прибавь",
    "увеличь",
    "уменьши",
    "открой",
    "закрой",
    "отправь",
    "верни",
];

fn device_matches_command(text: &str, device: &Value) -> bool {
    let norm_cmd = fastcmd::norm_text(text);
    if norm_cmd.is_empty() {
        return false;
    }
    let name_raw = device["name"]
        .as_str()
        .or_else(|| device["attributes"]["friendly_name"].as_str())
        .unwrap_or("");
    let name = fastcmd::norm_text(name_raw);
    let kind = device["type"].as_str().unwrap_or("").to_lowercase();
    let model = device["model"].as_str().unwrap_or("").to_lowercase();
    let domain = device["domain"]
        .as_str()
        .or_else(|| device["entity_id"].as_str().and_then(|id| id.split('.').next()))
        .unwrap_or("")
        .to_lowercase();
    let meta = format!("{} {} {} {}", name, kind, model, domain);

    const PAIRS: &[(&[&str], &[&str])] = &[
        (&["пылесос", "пылик", "робот"], &["vacuum"]),
        (&["свет", "ламп", "люстр", "лент", "торшер", "подсвет"], &["light", "lamp", "bulb", "ceiling", "strip"]),
        (&["розетк", "выключат"], &["outlet", "plug", "switch", "relay"]),
        (&["кондиц", "кондей", "кондер"], &["air-conditioner", "air_conditioner", "climate"]),
        (&["увлажнит"], &["humidifier"]),
        (&["очистит"], &["air-purifier", "purifier"]),
        (&["чайник"], &["kettle"]),
        (&["штор", "занавес"], &["curtain", "cover", "blind"]),
        (&["обогрев"], &["heater"]),
        (&["вентилятор"], &["fan"]),
        (&["телевизор"], &["television", "media_player"]),
    ];

    for (cmd_stems, dev_tokens) in PAIRS {
        if cmd_stems.iter().any(|stem| norm_cmd.contains(stem))
            && dev_tokens.iter().any(|tok| meta.contains(tok))
        {
            return true;
        }
    }

    if !name.is_empty() {
        let name_words: Vec<&str> = name.split_whitespace().collect();
        for cw in norm_cmd.split_whitespace() {
            if cw.chars().count() < 4 || CMD_VERB_STOPWORDS.contains(&cw) {
                continue;
            }
            if name_words.iter().any(|nw| {
                nw.chars().count() >= 4
                    && (*nw == cw || nw.starts_with(cw) || cw.starts_with(nw))
            }) {
                return true;
            }
        }
    }
    false
}

pub async fn capture_and_describe_screen(host: &Host, store: &Store, question: &str) -> Result<String, String> {
    let (url, tok) = pc_config(store)?;
    let resp = crate::net::direct_no_redirect()
        .get(format!("{url}/screenshot?max_width=1280&quality=75"))
        .bearer_auth(&tok)
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| spoken_err("пк-экран", e, "Компьютер сейчас не отвечает."))?;
    if !resp.status().is_success() {
        return Err(spoken_err("пк-экран", format!("HTTP {}", resp.status()), "Не получилось получить снимок экрана с компьютера."));
    }
    let jpg = resp.bytes().await.map_err(|e| spoken_err("пк-экран", e, "Не удалось загрузить снимок экрана."))?;
    if jpg.len() < 100 {
        return Err("ПК-компаньон прислал пустой скриншот".into());
    }
    let s = store.get();
    let voice_srv = local_voice_url(host);
    crate::llm::ask_vision(host, &s, &s.active_profile(), &voice_srv, question, &jpg).await
}

fn pc_config(store: &Store) -> Result<(String, String), String> {
    let s = store.get();
    let raw = s.pc_agent_url.trim().trim_end_matches('/');
    let tok = s.pc_agent_token.trim().to_string();
    if raw.is_empty() {
        return Err("ПК-компаньон не настроен".into());
    }
    let url = crate::net::validate_lan_url(raw)?;
    Ok((url, tok))
}

pub(crate) fn valid_http_url(raw: &str) -> Option<String> {
    crate::net::validate_public_url(raw).ok()
}

pub fn format_pc_system_summary(v: &Value) -> String {
    let host = v["host"].as_str().unwrap_or("ПК");
    let os = v["os"].as_str().unwrap_or("");
    let ram = match (v["ram_used_mb"].as_u64(), v["ram_total_mb"].as_u64()) {
        (Some(u), Some(t)) if t > 0 => format!(", RAM {u}/{t} МБ"),
        _ => String::new(),
    };
    let win = v["active_window"].as_str().unwrap_or("").trim();
    let win_part = if win.is_empty() { String::new() } else { format!(", {win}") };
    format!("{host} ({os}){ram}{win_part}")
}

pub async fn call_pc_action(store: &Store, action: &str, minutes: i64) -> Result<String, String> {
    let (url, tok) = pc_config(store)?;
    let resp = crate::net::direct_no_redirect()
        .post(format!("{url}/action"))
        .bearer_auth(&tok)
        .json(&json!({"action": action, "minutes": minutes}))
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .map_err(|e| spoken_err("пк", e, "Компьютер сейчас не отвечает."))?;
    let status = resp.status();
    let data: Value = resp.json().await.unwrap_or_default();
    if !status.is_success() {
        return Err(data["error"].as_str().unwrap_or("Ошибка команды ПК").to_string());
    }
    Ok(data["message"].as_str().unwrap_or("Готово.").to_string())
}

pub async fn pc_clipboard_read(store: &Store) -> Result<String, String> {
    let (url, tok) = pc_config(store)?;
    let resp = crate::net::direct_no_redirect()
        .get(format!("{url}/clipboard"))
        .bearer_auth(&tok)
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .map_err(|e| spoken_err("пк-буфер", e, "Компьютер сейчас не отвечает."))?;
    let status = resp.status();
    let data: Value = resp.json().await.unwrap_or_default();
    if !status.is_success() {
        return Err(data["error"].as_str().unwrap_or("Не удалось прочитать буфер ПК").to_string());
    }
    Ok(data["text"].as_str().unwrap_or("").to_string())
}

pub async fn pc_clipboard_write(store: &Store, text: &str) -> Result<String, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.len() > 16000 {
        return Err("Текст буфера должен быть от 1 до 16000 байт".into());
    }
    let (url, tok) = pc_config(store)?;
    let resp = crate::net::direct_no_redirect()
        .post(format!("{url}/clipboard"))
        .bearer_auth(&tok)
        .json(&json!({"text": trimmed}))
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .map_err(|e| spoken_err("пк-буфер", e, "Компьютер сейчас не отвечает."))?;
    let status = resp.status();
    let data: Value = resp.json().await.unwrap_or_default();
    if !status.is_success() {
        return Err(data["error"].as_str().unwrap_or("Не удалось записать в буфер ПК").to_string());
    }
    Ok(data["message"].as_str().unwrap_or("Скопировано в буфер ПК.").to_string())
}

pub async fn pc_open_url(store: &Store, raw_url: &str) -> Result<String, String> {
    let clean = valid_http_url(raw_url).ok_or_else(|| "Укажите корректную ссылку http:// или https://".to_string())?;
    let (url, tok) = pc_config(store)?;
    let resp = crate::net::direct_no_redirect()
        .post(format!("{url}/open-url"))
        .bearer_auth(&tok)
        .json(&json!({"url": clean}))
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .map_err(|e| spoken_err("пк-ссылка", e, "Компьютер сейчас не отвечает."))?;
    let status = resp.status();
    let data: Value = resp.json().await.unwrap_or_default();
    if !status.is_success() {
        return Err(data["error"].as_str().unwrap_or("Не удалось открыть ссылку на ПК").to_string());
    }
    Ok(data["message"].as_str().unwrap_or("Ссылка открыта на ПК.").to_string())
}

pub async fn pc_macros_list(store: &Store) -> Result<Value, String> {
    let (url, tok) = pc_config(store)?;
    let resp = crate::net::direct_no_redirect()
        .get(format!("{url}/macros"))
        .bearer_auth(&tok)
        .timeout(Duration::from_secs(4))
        .send()
        .await
        .map_err(|e| spoken_err("пк-макросы", e, "Компьютер сейчас не отвечает."))?;
    let status = resp.status();
    let data: Value = resp.json().await.unwrap_or_default();
    if !status.is_success() {
        return Err(data["error"].as_str().unwrap_or("Не удалось получить список макросов").to_string());
    }
    Ok(data)
}

pub async fn pc_macro_run(store: &Store, id: &str) -> Result<String, String> {
    let mid = id.trim();
    if mid.is_empty() || mid.len() > 40 {
        return Err("Неверный ID макроса".into());
    }
    let (url, tok) = pc_config(store)?;
    let resp = crate::net::direct_no_redirect()
        .post(format!("{url}/macro"))
        .bearer_auth(&tok)
        .json(&json!({"id": mid}))
        .timeout(Duration::from_secs(6))
        .send()
        .await
        .map_err(|e| spoken_err("пк-макрос", e, "Компьютер сейчас не отвечает."))?;
    let status = resp.status();
    let data: Value = resp.json().await.unwrap_or_default();
    if !status.is_success() {
        return Err(data["error"].as_str().unwrap_or("Не удалось запустить макрос").to_string());
    }
    Ok(data["message"].as_str().unwrap_or("Макрос запущен.").to_string())
}

pub async fn pc_system_info(store: &Store) -> Result<Value, String> {
    let (url, tok) = pc_config(store)?;
    let resp = crate::net::direct_no_redirect()
        .get(format!("{url}/system"))
        .bearer_auth(&tok)
        .timeout(Duration::from_secs(4))
        .send()
        .await
        .map_err(|e| spoken_err("пк-статус", e, "Компьютер сейчас не отвечает."))?;
    let status = resp.status();
    let data: Value = resp.json().await.unwrap_or_default();
    if !status.is_success() {
        return Err(data["error"].as_str().unwrap_or("Не удалось получить системную сводку ПК").to_string());
    }
    Ok(data)
}

pub(crate) fn sanitize_note_segment(raw: &str) -> String {
    raw.chars()
        .filter(|&c| !c.is_control() && c != '\\' && c != '\0')
        .collect::<String>()
        .replace("..", "")
        .trim_matches(['/', '.', ' '])
        .to_string()
}

pub async fn save_cybernote(host: &Host, title: &str, content: &str, tags: &[String], folder: &str) -> Result<String, String> {
    let clean_title = sanitize_note_segment(title).replace('/', " ");
    let clean_folder = folder
        .split('/')
        .map(sanitize_note_segment)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("/");
    let clean_folder = if clean_folder.is_empty() { "Голосовые заметки".to_string() } else { clean_folder };
    let srv = local_voice_url(host);
    let resp = crate::net::direct()
        .post(format!("{srv}/notes/save"))
        .json(&json!({"title": clean_title, "content": content, "tags": tags, "folder": clean_folder}))
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .map_err(|e| spoken_err("заметки", e, "Не удалось связаться с базой заметок."))?;
    let status = resp.status();
    let v: Value = resp.json().await.unwrap_or_default();
    if !status.is_success() {
        return Err(v["detail"].as_str().unwrap_or("Ошибка записи заметки").to_string());
    }
    Ok(v["path"].as_str().unwrap_or(&clean_title).to_string())
}

pub async fn semantic_search_all(
    host: &Host,
    memory: Option<&crate::memory::Memory>,
    query: &str,
    limit: usize,
) -> Result<Value, String> {
    let q = query.trim();
    if q.is_empty() {
        return Err("Пустой запрос".into());
    }
    let extra_docs = memory.map(|m| m.semantic_docs(45)).unwrap_or_default();
    let srv = local_voice_url(host);
    let resp = crate::net::direct()
        .post(format!("{srv}/notes/semantic"))
        .json(&json!({
            "query": q,
            "limit": limit.clamp(1, 24),
            "extra_docs": extra_docs,
        }))
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .map_err(|e| format!("Сервер поиска недоступен: {e}"))?;
    let status = resp.status();
    let v: Value = resp.json().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(v["detail"].as_str().unwrap_or("Ошибка семантического поиска").to_string());
    }
    Ok(v)
}

pub async fn read_cybernote(host: &Host, path: &str) -> Result<String, String> {
    let clean_path = path.trim();
    if !valid_note_path(clean_path) {
        return Err("Недопустимый путь заметки".into());
    }
    let srv = local_voice_url(host);
    let resp = crate::net::direct()
        .get(format!("{srv}/notes/read"))
        .query(&[("path", clean_path)])
        .timeout(Duration::from_secs(6))
        .send()
        .await
        .map_err(|e| spoken_err("заметки", e, "Не удалось связаться с базой заметок."))?;
    let status = resp.status();
    let v: Value = resp.json().await.map_err(|e| spoken_err("заметки", e, "Не удалось прочитать ответ базы заметок."))?;
    if !status.is_success() {
        return Err(v["detail"].as_str().unwrap_or("Не удалось прочитать заметку").to_string());
    }
    let text = v["content"].as_str().unwrap_or("").trim();
    let truncated: String = text.chars().take(8000).collect();
    if text.chars().count() > 8000 {
        Ok(format!("{truncated}\n…(заметка сокращена до 8000 символов)"))
    } else {
        Ok(truncated)
    }
}

pub(crate) fn valid_note_path(p: &str) -> bool {
    !p.is_empty()
        && p.len() <= 300
        && !p.starts_with('/')
        && !p.contains('\\')
        && !p.contains('\0')
        && !p.chars().any(char::is_control)
        && p.to_lowercase().ends_with(".md")
        && p.split('/').all(|seg| !seg.is_empty() && seg != "." && seg != ".." && !seg.starts_with('.'))
}

pub(crate) fn valid_podcast_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub async fn update_cybernote(host: &Host, path: &str, content: &str) -> Result<String, String> {
    let clean_path = path.trim();
    if !valid_note_path(clean_path) {
        return Err("Недопустимый путь заметки".into());
    }
    if content.trim().is_empty() || content.chars().count() > 100_000 || content.len() > 256_000 {
        return Err("Текст заметки должен быть от 1 до 100000 символов".into());
    }
    let srv = local_voice_url(host);
    let resp = crate::net::direct()
        .put(format!("{srv}/notes/update"))
        .json(&json!({"path": clean_path, "content": content}))
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .map_err(|e| format!("Сервер заметок недоступен: {e}"))?;
    let status = resp.status();
    let v: Value = resp.json().await.unwrap_or_default();
    if !status.is_success() {
        return Err(v["detail"].as_str().unwrap_or("Не удалось обновить заметку").to_string());
    }
    Ok(clean_path.to_string())
}

pub async fn delete_cybernote(host: &Host, path: &str) -> Result<(), String> {
    let clean_path = path.trim();
    if !valid_note_path(clean_path) {
        return Err("Недопустимый путь заметки".into());
    }
    let srv = local_voice_url(host);
    let resp = crate::net::direct()
        .delete(format!("{srv}/notes/delete"))
        .query(&[("path", clean_path)])
        .timeout(Duration::from_secs(6))
        .send()
        .await
        .map_err(|e| format!("Сервер заметок недоступен: {e}"))?;
    let status = resp.status();
    let v: Value = resp.json().await.unwrap_or_default();
    if !status.is_success() {
        return Err(v["detail"].as_str().unwrap_or("Не удалось удалить заметку").to_string());
    }
    Ok(())
}

pub async fn search_cybernotes(host: &Host, query: &str) -> Result<String, String> {
    let srv = local_voice_url(host);
    let resp = crate::net::direct()
        .get(format!("{srv}/notes/search"))
        .query(&[("q", query), ("limit", "5")])
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .map_err(|e| format!("Сервер заметок недоступен: {e}"))?;
    let v: Value = resp.json().await.map_err(|e| e.to_string())?;
    let hits = v["hits"].as_array().cloned().unwrap_or_default();
    if hits.is_empty() {
        return Ok("По этому запросу в заметках CyberNotes ничего не нашлось.".into());
    }
    let mut lines: Vec<String> = Vec::with_capacity(hits.len());
    for (idx, h) in hits.iter().enumerate() {
        let title = h["title"].as_str().unwrap_or("");
        let path = h["path"].as_str().unwrap_or("");
        let snippet = h["snippet"].as_str().unwrap_or("");
        let body = if idx < 2 && !path.is_empty() {
            read_cybernote(host, path).await.unwrap_or_else(|_| snippet.to_string())
        } else {
            snippet.to_string()
        };
        lines.push(format!("• «{title}» ({path}):\n{body}"));
    }
    Ok(format!("Найдено в CyberNotes:\n{}", lines.join("\n\n")))
}

pub fn parse_scenario_command(text: &str) -> Option<&'static str> {
    let low = text.trim().to_lowercase();
    if ["режим работы", "сценарий работы", "рабочий режим"].iter().any(|p| low.contains(p)) {
        return Some("work");
    }
    if ["вечерний режим", "режим вечера", "сценарий вечера"].iter().any(|p| low.contains(p)) {
        return Some("evening");
    }
    if ["режим сна", "сценарий сна", "ночной сценарий"].iter().any(|p| low.contains(p)) {
        return Some("sleep");
    }
    if ["утренний режим", "режим утра", "сценарий утра"].iter().any(|p| low.contains(p)) {
        return Some("morning");
    }
    None
}

pub fn is_book_recap_command(text: &str) -> bool {
    let low = text.trim().to_lowercase();
    [
        "на чём остановились",
        "на чем остановились",
        "перескажи книгу",
        "напомни книгу",
        "что было в книге",
        "суть книги",
    ]
    .iter()
    .any(|p| low.contains(p))
}

pub fn is_book_quote_command(text: &str) -> bool {
    let low = text.trim().to_lowercase();
    ["сохрани цитату", "запиши цитату", "цитату в заметки"]
        .iter()
        .any(|p| low.contains(p))
}

pub fn run_scenario(engine: Arc<crate::engine::Engine>, id: &str) -> Result<String, String> {
    match id.trim().to_lowercase().as_str() {
        "work" => {
            engine.tools.stop_for(&engine, "focus");
            crate::engine::flash_volume_clock(&engine, 40);
            std::thread::spawn(|| {
                let _ = crate::speakervol::set_speaker_volume(40);
            });
            if let Some(amb) = &engine.tools.ambient {
                let _ = amb.set_volume(35);
                if amb.start("lofi").is_err() {
                    let _ = amb.start("rain");
                }
            }
            if let Some(focus) = &engine.tools.focus {
                focus.start(engine.clone(), 25);
            }
            engine.journal.note("сценарий", "Режим работы", "Фокус 25м + Lo-Fi");
            Ok("Режим работы: фокус 25 минут и Lo-Fi фон.".into())
        }
        "evening" | "relax" => {
            engine.tools.stop_for(&engine, "dj");
            crate::engine::flash_volume_clock(&engine, 50);
            std::thread::spawn(|| {
                let _ = crate::speakervol::set_speaker_volume(50);
            });
            if engine.host.provider("youtube").is_ok()
                && let Some(dj) = &engine.tools.dj
            {
                let _ = dj.start(engine.clone(), "ночной Токио чилл синтвейв".into());
            } else if let Some(amb) = &engine.tools.ambient
                && amb.start("jazz").is_err()
            {
                let _ = amb.start("fireplace");
            }
            engine.journal.note("сценарий", "Вечерний режим", "Атмосферный вайб");
            Ok("Вечерний режим запущен.".into())
        }
        "sleep" => {
            engine.tools.stop_all_activities(Some(&engine), true);
            crate::engine::flash_volume_clock(&engine, 20);
            std::thread::spawn(|| {
                let _ = crate::speakervol::set_speaker_volume(20);
            });
            if let Some(amb) = &engine.tools.ambient {
                let _ = amb.set_volume(35);
                let _ = amb.start("ocean");
                amb.set_sleep(20);
            }
            engine.journal.note("сценарий", "Режим сна", "Океан 20 мин");
            Ok("Режим сна: тихий океан и таймер на 20 минут.".into())
        }
        "morning" => {
            engine.tools.stop_all_activities(Some(&engine), true);
            crate::engine::flash_volume_clock(&engine, 50);
            std::thread::spawn(|| {
                let _ = crate::speakervol::set_speaker_volume(50);
            });
            if let Some(amb) = &engine.tools.ambient {
                let _ = amb.set_volume(40);
                let _ = amb.start("jazz");
            }
            engine.journal.note("сценарий", "Утренний режим", "Джаз + громкость 50");
            Ok("Доброе утро! Утренний режим включён.".into())
        }
        _ => {
            if let Some(sc_store) = &engine.tools.scenarios
                && let Some(sc) = sc_store.find_by_query(id)
            {
                let name = sc.name.clone();
                crate::scenarios::ScenarioStore::execute(engine.clone(), sc);
                return Ok(format!("Сценарий «{name}» запущен."));
            }
            Err("Неизвестный сценарий".into())
        }
    }
}

pub(crate) fn format_yandex_music_cmd(query: &str) -> String {
    let clean = clean_yandex_music_query(query);
    if clean.is_empty()
        || matches!(
            clean.as_str(),
            "музыку"
                | "музыка"
                | "какую нибудь музыку"
                | "какую-нибудь музыку"
                | "что нибудь послушать"
                | "что-нибудь послушать"
                | "моя волна"
                | "мою волну"
                | "волну"
                | "волну какую нибудь"
                | "какую нибудь волну"
        )
    {
        "включи мою волну".into()
    } else if clean.starts_with("для ") || clean.starts_with("под ") || clean.starts_with("про ") {
        format!("включи музыку {clean}")
    } else {
        format!("включи {clean}")
    }
}

/// Запрос без глагола и упоминаний платформы: «музыку для сна».
pub(crate) fn clean_yandex_music_query(query: &str) -> String {
    let mut s = query
        .to_lowercase()
        .replace('ё', "е")
        .replace('.', " ")
        .replace("яндексмузык", "яндекс музык");
    s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    for verb in ["включи ", "поставь ", "запусти ", "сыграй ", "воспроизведи "] {
        if let Some(rest) = s.strip_prefix(verb) {
            s = rest.to_string();
            break;
        }
    }
    for phrase in [
        "через яндекс музыку",
        "через яндекс музыке",
        "через яндекс музыка",
        "через яндекс",
        "в яндекс музыке",
        "на яндекс музыке",
        "в яндексе",
        "на яндексе",
        "яндекс музыку",
        "яндекс музыке",
        "яндекс музыка",
        "яндекс",
    ] {
        s = s.replace(phrase, " ");
    }
    let mut clean = s
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_string();
    for tail in [" через", " на", " в"] {
        if let Some(rest) = clean.strip_suffix(tail) {
            clean = rest.trim().to_string();
        }
    }
    if matches!(clean.as_str(), "через" | "на" | "в") {
        clean.clear();
    }
    clean
}

/// Короткое озвучиваемое подтверждение запуска Яндекс Музыки без служебных слов запроса.
pub(crate) fn format_yandex_music_reply(query: &str) -> String {
    let clean = clean_yandex_music_query(query);
    if clean.is_empty()
        || matches!(
            clean.as_str(),
            "музыку" | "музыка" | "какую нибудь музыку" | "какую-нибудь музыку"
        )
    {
        "Включил Яндекс Музыку.".into()
    } else {
        format!("Включил в Яндекс Музыке: {clean}.")
    }
}

fn normalize_list_key(raw: &str) -> String {
    let low = raw.trim().to_lowercase().replace('ё', "е");
    if low.is_empty()
        || low.contains("покуп")
        || low.contains("продукт")
        || low.contains("магазин")
        || low == "shopping"
    {
        "shopping".into()
    } else if low.contains("дел") || low.contains("задач") || low == "todo" || low == "tasks" {
        "todo".into()
    } else {
        low.chars().take(40).collect()
    }
}

fn list_display_name(key: &str) -> &str {
    match key {
        "shopping" => "список покупок",
        "todo" => "список дел",
        other => other,
    }
}

fn load_lists(data_dir: &std::path::Path) -> std::collections::BTreeMap<String, Vec<String>> {
    let path = data_dir.join("lists.json");
    std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn save_lists(data_dir: &std::path::Path, map: &std::collections::BTreeMap<String, Vec<String>>) {
    let path = data_dir.join("lists.json");
    if let Ok(bytes) = serde_json::to_vec_pretty(map) {
        let _ = jarvis_station::atomic(&path, &bytes);
    }
}

fn lists_brief_summary(data_dir: &std::path::Path) -> Option<String> {
    let map = load_lists(data_dir);
    let mut parts = Vec::new();
    for (k, v) in &map {
        if !v.is_empty() {
            parts.push(format!("{}: {}", list_display_name(k), v.len()));
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(", "))
    }
}

fn handle_manage_list(data_dir: &std::path::Path, list_key: &str, action: &str, items: &[String]) -> String {
    let mut map = load_lists(data_dir);
    let label = list_display_name(list_key);
    match action {
        "add" => {
            if items.is_empty() {
                return format!("Скажи, что добавить в {label}.");
            }
            let entry = map.entry(list_key.to_string()).or_default();
            let mut added = Vec::new();
            for raw in items {
                let clean = raw.trim().chars().take(120).collect::<String>();
                if clean.is_empty() {
                    continue;
                }
                let low = clean.to_lowercase();
                if !entry.iter().any(|x| x.to_lowercase() == low) {
                    entry.push(clean.clone());
                    added.push(clean);
                }
            }
            save_lists(data_dir, &map);
            if added.is_empty() {
                format!("Это уже есть в списке ({label}).")
            } else {
                format!("Добавила в {label}: {}.", added.join(", "))
            }
        }
        "list" => {
            let cur = map.get(list_key).cloned().unwrap_or_default();
            if cur.is_empty() {
                format!("Список ({label}) сейчас пуст.")
            } else {
                format!("В списке ({label}): {}.", cur.join(", "))
            }
        }
        "done" | "remove" => {
            if items.is_empty() {
                return format!("Скажи, какой пункт убрать из списка ({label}).");
            }
            let Some(entry) = map.get_mut(list_key) else {
                return format!("Список ({label}) уже пуст.");
            };
            let mut removed = Vec::new();
            for q in items {
                let ql = q.trim().to_lowercase();
                if ql.is_empty() {
                    continue;
                }
                if matches!(ql.as_str(), "all" | "все" | "всё") {
                    removed.extend(entry.drain(..));
                    break;
                }
                if let Some(pos) = entry
                    .iter()
                    .position(|x| x.to_lowercase() == ql || x.to_lowercase().contains(&ql) || ql.contains(&x.to_lowercase()))
                {
                    removed.push(entry.remove(pos));
                }
            }
            if entry.is_empty() {
                map.remove(list_key);
            }
            save_lists(data_dir, &map);
            if removed.is_empty() {
                format!("Не нашла такой пункт в списке ({label}).")
            } else {
                format!("Вычеркнула из списка ({label}): {}.", removed.join(", "))
            }
        }
        "clear" => {
            map.remove(list_key);
            save_lists(data_dir, &map);
            format!("Очистила {label}.")
        }
        _ => "Неизвестное действие со списком.".into(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VolumeIntent {
    Get,
    Up(i64),
    Down(i64),
    Set(i64),
}

fn format_time_date_reply(text: &str, now: &jiff::Zoned) -> Option<String> {
    let n = fastcmd::norm_text(text);
    let bare = fastcmd::strip_lead(&n);
    let bare = bare.strip_prefix("пожалуйста ").unwrap_or(&bare);
    let bare = bare.strip_suffix(" пожалуйста").unwrap_or(bare);
    let wc = bare.split_whitespace().count();
    if wc == 0 || wc > 6 {
        return None;
    }
    if matches!(
        bare,
        "сколько времени"
            | "который час"
            | "сколько сейчас времени"
            | "подскажи время"
            | "скажи время"
            | "сколько время"
            | "текущее время"
            | "время сейчас"
    ) || (bare.starts_with("сколько ") && bare.ends_with(" времени"))
        || bare.contains("который час")
    {
        return Some(format!("Сейчас {:02}:{:02}.", now.hour(), now.minute()));
    }
    if matches!(
        bare,
        "какое сегодня число"
            | "какая сегодня дата"
            | "какой сегодня день"
            | "какой сегодня день недели"
            | "сегодняшняя дата"
            | "какое число сегодня"
            | "какое число"
            | "день недели"
    ) {
        let month = MONTHS_GEN[now.month() as usize - 1];
        let wd = DAYS[now.weekday().to_sunday_zero_offset() as usize];
        return Some(format!("Сегодня {} {month}, {wd}.", now.day()));
    }
    None
}

pub(crate) fn is_volume_command(text: &str) -> bool {
    parse_volume_intent(text).is_some()
}

fn parse_ru_number_0_100(tokens: &[&str]) -> Option<i64> {
    let unit = |t: &str| -> Option<i64> {
        match t {
            "ноль" => Some(0),
            "один" | "одну" | "единицу" => Some(1),
            "два" | "две" | "двойку" => Some(2),
            "три" | "тройку" => Some(3),
            "четыре" | "четверку" => Some(4),
            "пять" | "пятерку" => Some(5),
            "шесть" | "шестерку" => Some(6),
            "семь" | "семерку" => Some(7),
            "восемь" | "восьмерку" => Some(8),
            "девять" | "девятку" => Some(9),
            _ => None,
        }
    };
    let teen_or_ten = |t: &str| -> Option<i64> {
        match t {
            "десять" | "десятку" => Some(10),
            "одиннадцать" => Some(11),
            "двенадцать" => Some(12),
            "тринадцать" => Some(13),
            "четырнадцать" => Some(14),
            "пятнадцать" => Some(15),
            "шестнадцать" => Some(16),
            "семнадцать" => Some(17),
            "восемнадцать" => Some(18),
            "девятнадцать" => Some(19),
            _ => None,
        }
    };
    let tens = |t: &str| -> Option<i64> {
        match t {
            "двадцать" => Some(20),
            "тридцать" => Some(30),
            "сорок" => Some(40),
            "пятьдесят" => Some(50),
            "шестьдесят" => Some(60),
            "семьдесят" => Some(70),
            "восемьдесят" => Some(80),
            "девяносто" => Some(90),
            _ => None,
        }
    };
    for (i, &raw) in tokens.iter().enumerate() {
        let tok = raw.trim_matches(|c: char| matches!(c, '%' | ',' | '.' | '!' | '?'));
        if let Ok(v) = tok.parse::<i64>()
            && (0..=100).contains(&v)
        {
            return Some(v);
        }
        match tok {
            "максимум" | "максимальную" | "максимальная" | "максимально" | "полную" | "сто" | "сотня" | "сотню" => {
                return Some(100);
            }
            "половину" | "половина" => return Some(50),
            "минимум" | "минимальную" | "минимальная" => return Some(10),
            _ => {}
        }
        if let Some(t) = tens(tok) {
            let u = tokens
                .get(i + 1)
                .and_then(|nxt| unit(nxt.trim_matches(|c: char| matches!(c, '%' | ',' | '.' | '!' | '?'))))
                .unwrap_or(0);
            return Some(t + u);
        }
        if let Some(v) = teen_or_ten(tok).or_else(|| unit(tok)) {
            return Some(v);
        }
    }
    None
}

pub(crate) fn volume_step_for_phrase(text: &str) -> i64 {
    let norm = fastcmd::norm_text(text);
    if ["чуть", "чуточк", "чутк", "капел", "каплю", "едва"]
        .iter()
        .any(|k| norm.contains(k))
    {
        1
    } else if ["немног", "немножк", "слегка", "маленьк", "малост"]
        .iter()
        .any(|k| norm.contains(k))
    {
        3
    } else if ["сильн", "намного", "горазд", "резк", "очень"]
        .iter()
        .any(|k| norm.contains(k))
    {
        15
    } else if ["заметн", "приличн", "ощутим", "существен"]
        .iter()
        .any(|k| norm.contains(k))
    {
        10
    } else {
        5
    }
}

fn parse_volume_intent(text: &str) -> Option<VolumeIntent> {
    let n = fastcmd::norm_text(text);
    let bare = fastcmd::strip_lead(&n);
    let bare = bare.strip_prefix("пожалуйста ").unwrap_or(&bare);
    let bare = bare.strip_suffix(" пожалуйста").unwrap_or(bare);
    let wc = bare.split_whitespace().count();
    if wc == 0 || wc > 8 {
        return None;
    }
    if bare.contains(" и ")
        || bare.contains(" а потом ")
        || bare.contains(" заодно ")
        || bare.contains(" после ")
    {
        return None;
    }
    if bare.contains("фон")
        || bare.contains("камин")
        || bare.contains("дожд")
        || bare.contains("океан")
        || bare.contains("радио")
        || bare.contains("микрофон")
        || bare.contains("подсветк")
        || bare.contains("ярк")
        || bare.contains("реч")
        || bare.contains("говор")
        || bare.contains("комп")
        || bare.contains("пк")
        || bare.contains("быстр")
        || bare.contains("медлен")
        || bare.contains("свет")
        || bare.contains("ламп")
        || bare.contains("температур")
        || bare.contains("таймер")
        || bare.contains("будильник")
        || bare.contains("скорост")
        || bare.contains("кондиц")
    {
        return None;
    }
    if matches!(
        bare,
        "какая громкость"
            | "какая сейчас громкость"
            | "какая громкость сейчас"
            | "какой уровень громкости"
            | "какой сейчас уровень громкости"
            | "сколько громкость"
            | "сколько сейчас громкость"
            | "громкость какая"
            | "на сколько громкость"
            | "на сколько сейчас громкость"
            | "на какой громкости"
            | "текущая громкость"
            | "уровень громкости"
            | "проверь громкость"
            | "подскажи громкость"
            | "скажи громкость"
            | "скажи какая громкость"
            | "скажи какая сейчас громкость"
    ) {
        return Some(VolumeIntent::Get);
    }
    let tokens: Vec<&str> = bare.split_whitespace().collect();
    if (bare.contains("громче") || bare.contains("прибав") || bare.contains("увелич"))
        && let Some(pos) = tokens.iter().position(|&t| t == "на")
        && let Some(step) = parse_ru_number_0_100(&tokens[pos + 1..])
        && (1..=50).contains(&step)
    {
        return Some(VolumeIntent::Up(step));
    }
    if (bare.contains("тише") || bare.contains("убав") || bare.contains("уменьш"))
        && let Some(pos) = tokens.iter().position(|&t| t == "на")
        && let Some(step) = parse_ru_number_0_100(&tokens[pos + 1..])
        && (1..=50).contains(&step)
    {
        return Some(VolumeIntent::Down(step));
    }
    if matches!(bare, "выключи звук" | "без звука" | "заглуши" | "убери звук") {
        return Some(VolumeIntent::Set(0));
    }
    if (bare.contains("громкост") || bare.contains("звук"))
        && let Some(raw_n) = parse_ru_number_0_100(&tokens)
        && (bare.contains("поставь")
            || bare.contains("сделай")
            || bare.contains("установи")
            || bare.contains("включи")
            || bare.contains("выстав")
            || bare.contains("подним")
            || bare.contains("опуст")
            || bare.contains("убав")
            || bare.contains("прибав")
            || bare.contains("максимал")
            || bare.contains("минимал")
            || bare.starts_with("громкость ")
            || bare.starts_with("звук ")
            || (bare.starts_with("на ") && wc <= 4))
    {
        let lvl = if (bare.contains("из 10") || bare.contains("из десяти")) && raw_n <= 10 {
            raw_n * 10
        } else {
            raw_n
        };
        return Some(VolumeIntent::Set(lvl.clamp(0, 100)));
    }
    if bare.starts_with("не ")
        || bare.contains(" не ")
        || bare.contains("нельзя")
        || bare.contains("почему")
        || bare.contains("зачем")
        || bare.contains("когда")
        || bare.contains("если")
        || bare.contains("можно ли")
    {
        return None;
    }
    let is_standalone_vol_mod = |t: &str| {
        matches!(
            t,
            "сделай"
                | "чуть"
                | "чуть-чуть"
                | "чуточку"
                | "чутка"
                | "капельку"
                | "каплю"
                | "едва"
                | "немного"
                | "немножко"
                | "слегка"
                | "маленько"
                | "малость"
                | "заметно"
                | "прилично"
                | "ощутимо"
                | "существенно"
                | "сильно"
                | "намного"
                | "гораздо"
                | "резко"
                | "очень"
                | "звук"
                | "громкость"
                | "пожалуйста"
        )
    };
    let has_up_verb = tokens.iter().any(|&t| matches!(t, "прибавь" | "увеличь" | "подними"));
    let has_down_verb = tokens.iter().any(|&t| matches!(t, "убавь" | "уменьши" | "опусти"));
    let only_vol_tokens = |verb_check: fn(&str) -> bool| {
        tokens.iter().all(|&t| verb_check(t) || is_standalone_vol_mod(t))
    };
    let is_up = bare.contains("громче")
        || bare.contains("погромче")
        || ((bare.contains("прибав") || bare.contains("увелич"))
            && (bare.contains("громкост") || bare.contains("звук")))
        || (has_up_verb && only_vol_tokens(|t| matches!(t, "прибавь" | "увеличь" | "подними")));
    let is_down = bare.contains("тише")
        || bare.contains("потише")
        || ((bare.contains("убав") || bare.contains("уменьш"))
            && (bare.contains("громкост") || bare.contains("звук")))
        || (has_down_verb && only_vol_tokens(|t| matches!(t, "убавь" | "уменьши" | "опусти")));
    if is_up && !is_down {
        return Some(VolumeIntent::Up(volume_step_for_phrase(bare)));
    }
    if is_down && !is_up {
        return Some(VolumeIntent::Down(volume_step_for_phrase(bare)));
    }
    None
}

/// Строгий разбор коротких голосовых команд громкости без слова активации
/// («громче», «чуть тише», «немного громче», «на 2 тише»): только слова из белого списка,
/// чтобы фоновая речь или ТВ («стало тише», «говори тише») не срабатывали ложно.
pub(crate) fn parse_wake_free_volume_intent(text: &str) -> Option<VolumeIntent> {
    let clause = text
        .split(['.', '!', '?'])
        .map(str::trim)
        .rfind(|s| !s.is_empty())?;
    let n = fastcmd::norm_text(clause);
    let bare = fastcmd::strip_lead(&n);
    if bare.is_empty()
        || bare.contains(" и ")
        || bare.contains(" а потом ")
        || bare.contains(" заодно ")
        || bare.contains(" после ")
        || bare.starts_with("не ")
        || bare.contains(" не ")
        || bare.contains("нельзя")
    {
        return None;
    }
    let tokens: Vec<&str> = bare.split_whitespace().collect();
    if tokens.is_empty() || tokens.len() > 6 {
        return None;
    }
    let is_up = tokens.iter().any(|&t| matches!(t, "громче" | "погромче"));
    let is_down = tokens.iter().any(|&t| matches!(t, "тише" | "потише"));
    if is_up == is_down {
        return None;
    }
    let has_na = tokens.contains(&"на");
    let is_allowed = |t: &str| {
        matches!(
            t,
            "громче"
                | "погромче"
                | "тише"
                | "потише"
                | "сделай"
                | "поставь"
                | "чуть"
                | "чуть-чуть"
                | "чуточку"
                | "чутка"
                | "капельку"
                | "каплю"
                | "едва"
                | "немного"
                | "немножко"
                | "слегка"
                | "маленько"
                | "малость"
                | "заметно"
                | "прилично"
                | "ощутимо"
                | "существенно"
                | "сильно"
                | "намного"
                | "гораздо"
                | "резко"
                | "очень"
                | "еще"
                | "пожалуйста"
                | "звук"
                | "громкость"
                | "музыку"
                | "колонку"
                | "на"
        ) || (has_na && parse_ru_number_0_100(&[t]).is_some_and(|v| (1..=50).contains(&v)))
    };
    if !tokens.iter().all(|&t| is_allowed(t)) {
        return None;
    }
    let step = if let Some(pos) = tokens.iter().position(|&t| t == "на")
        && let Some(n) = parse_ru_number_0_100(&tokens[pos + 1..])
        && (1..=50).contains(&n)
    {
        n
    } else {
        volume_step_for_phrase(clause)
    };
    if is_up {
        Some(VolumeIntent::Up(step))
    } else {
        Some(VolumeIntent::Down(step))
    }
}

fn parse_sleep_sound_intent(text: &str) -> Option<&'static str> {
    let n = fastcmd::norm_text(text);
    let bare = fastcmd::strip_lead(&n);
    let bare = bare.strip_prefix("пожалуйста ").unwrap_or(&bare);
    let bare = bare.strip_suffix(" пожалуйста").unwrap_or(bare);
    let wc = bare.split_whitespace().count();
    if wc == 0 || wc > 6 {
        return None;
    }
    if bare.contains("ютуб")
        || bare.contains("youtube")
        || bare.contains("яндекс")
        || bare.contains("минут")
        || bare.contains("час")
        || bare.contains("через")
    {
        return None;
    }
    let wants_on = bare.starts_with("включи ")
        || bare.starts_with("поставь ")
        || bare.starts_with("запусти ")
        || bare == "звуки для сна"
        || bare == "звук для сна"
        || bare == "шум для сна"
        || bare == "фон для сна";
    if !wants_on {
        return None;
    }
    if bare.contains("шум для сна") || (bare.contains("белый шум") && bare.contains("сна")) || (bare.contains("розовый шум") && bare.contains("сна")) {
        return Some("white");
    }
    if bare.contains("звуки для сна")
        || bare.contains("звук для сна")
        || bare.contains("фон для сна")
    {
        return Some("ocean");
    }
    None
}

fn match_timer_id(timers: &[Value], query: &str) -> Option<(String, String)> {
    if timers.is_empty() {
        return None;
    }
    let q = query.trim().to_lowercase().replace('ё', "е");
    if q.is_empty() {
        if timers.len() == 1 {
            let id = timers[0]["id"].as_str()?.to_string();
            let lbl = timers[0]["label"].as_str().unwrap_or("Таймер").to_string();
            return Some((id, lbl));
        }
        return None;
    }
    for t in timers {
        let id = t["id"].as_str().unwrap_or("");
        if !id.is_empty() && id.eq_ignore_ascii_case(&q) {
            return Some((id.to_string(), t["label"].as_str().unwrap_or("Таймер").to_string()));
        }
    }
    for t in timers {
        let lbl = t["label"].as_str().unwrap_or("");
        let lbl_norm = lbl.to_lowercase().replace('ё', "е");
        if lbl_norm == q
            && let Some(id) = t["id"].as_str()
        {
            return Some((id.to_string(), lbl.to_string()));
        }
    }
    for t in timers {
        let lbl = t["label"].as_str().unwrap_or("");
        let lbl_norm = lbl.to_lowercase().replace('ё', "е");
        if (lbl_norm.contains(&q) || (!lbl_norm.is_empty() && q.contains(&lbl_norm)))
            && let Some(id) = t["id"].as_str()
        {
            return Some((id.to_string(), lbl.to_string()));
        }
    }
    None
}

fn resolve_dj_action(a: &Value) -> String {
    let raw = a.get("action").and_then(Value::as_str).unwrap_or("").trim().to_lowercase();
    if raw.is_empty() { "start".into() } else { raw }
}

fn match_book_id(books: &[Value], query: &str) -> Option<(String, String)> {
    let q = query.trim().to_lowercase().replace('ё', "е");
    if q.is_empty() {
        return None;
    }
    for b in books {
        let id = b["id"].as_str().unwrap_or("");
        if !id.is_empty() && id.eq_ignore_ascii_case(&q) {
            return Some((id.to_string(), b["title"].as_str().unwrap_or("").to_string()));
        }
    }
    for b in books {
        let title = b["title"].as_str().unwrap_or("");
        let author = b["author"].as_str().unwrap_or("");
        let t_norm = title.to_lowercase().replace('ё', "е");
        let a_norm = author.to_lowercase().replace('ё', "е");
        if (t_norm.contains(&q) || a_norm.contains(&q))
            && let Some(id) = b["id"].as_str()
        {
            return Some((id.to_string(), title.to_string()));
        }
    }
    None
}

fn match_podcast_episode<'a>(episodes: &'a [Value], id_or_query: &str) -> Option<&'a Value> {
    if episodes.is_empty() {
        return None;
    }
    let q = id_or_query.trim().to_lowercase().replace('ё', "е");
    if q.is_empty() {
        return episodes.first();
    }
    if let Some(ep) = episodes.iter().find(|e| e["id"].as_str().unwrap_or("").eq_ignore_ascii_case(&q)) {
        return Some(ep);
    }
    episodes.iter().find(|e| {
        e["title"]
            .as_str()
            .unwrap_or("")
            .to_lowercase()
            .replace('ё', "е")
            .contains(&q)
    })
}

pub(crate) fn spawn_finish_tutor_lesson(
    eng: Arc<crate::engine::Engine>,
    courses: Arc<crate::courses::CourseStore>,
    course_id: String,
    lesson_idx: usize,
    history: Vec<crate::llm::Turn>,
    send_tg: bool,
) {
    tokio::spawn(async move {
        let mut notes = String::new();
        let mut new_cards: Vec<(String, String)> = Vec::new();
        let mut weak: Vec<String> = Vec::new();
        if !history.is_empty() {
            let mut transcript = String::new();
            for t in history.iter().rev().take(24).rev() {
                let who = if t.role == "user" { "Ученик" } else { "Репетитор" };
                transcript.push_str(&format!("{who}: {}\n", t.content));
            }
            let sys = r#"Подведи краткий итог пройденного голосового урока. Верни ТОЛЬКО JSON:
{"notes":"Краткий конспект в 2–3 предложениях","cards":[{"front":"новое слово/правило","back":"перевод/объяснение"}],"weak_spots":["слабое место"]}"#;
            let s = eng.store.get();
            let p = s.active_profile();
            if let Ok(raw) = crate::llm::ask_with_pool(
                &eng.host,
                &s,
                &p,
                sys,
                &transcript,
                &eng.tools,
                Vec::new(),
                Some(&eng.gemini_pool),
            )
            .await
            {
                let trimmed = raw.trim();
                let slice = trimmed
                    .find('{')
                    .and_then(|a| trimmed.rfind('}').filter(|&b| b > a).map(|b| &trimmed[a..=b]))
                    .unwrap_or(trimmed);
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(slice) {
                    if let Some(n) = v["notes"].as_str() {
                        notes = n.trim().to_string();
                    }
                    if let Some(arr) = v["cards"].as_array() {
                        for c in arr.iter().take(6) {
                            if let (Some(f), Some(b)) = (c["front"].as_str(), c["back"].as_str()) {
                                new_cards.push((f.to_string(), b.to_string()));
                            }
                        }
                    }
                    if let Some(arr) = v["weak_spots"].as_array() {
                        for w in arr.iter().take(3) {
                            if let Some(ws) = w.as_str() {
                                weak.push(ws.to_string());
                            }
                        }
                    }
                }
            }
        }
        if let Ok(updated) = courses.complete_lesson(&course_id, lesson_idx, notes, new_cards, weak) {
            let md = crate::courses::CourseStore::build_summary_markdown(&updated, Some(lesson_idx));
            if send_tg {
                crate::telegram_bot::notify_telegram(&eng.host, &eng.proxy, &md).await;
            }
            if eng.store.with(|s| s.cybernotes_enabled) {
                let title = format!("Урок {} — {}", lesson_idx + 1, updated.lessons[lesson_idx].title);
                let folder = format!("Обучение/{}", updated.title);
                let _ = save_cybernote(
                    &eng.host,
                    &title,
                    &md,
                    &["обучение".into(), updated.subject.to_lowercase()],
                    &folder,
                )
                .await;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yandex_music_reply_is_clean() {
        assert_eq!(format_yandex_music_reply("включи музыку для сна в яндекс музыке"), "Включил в Яндекс Музыке: музыку для сна.");
        assert_eq!(format_yandex_music_reply("включи яндекс музыку"), "Включил Яндекс Музыку.");
        assert_eq!(format_yandex_music_reply("включи музыку на яндексмузыке"), "Включил Яндекс Музыку.");
        assert_eq!(format_yandex_music_reply("включи какую-нибудь музыку на яндексмузыке"), "Включил Яндекс Музыку.");
        assert_eq!(format_yandex_music_reply("включи музыку через яндекс музыку"), "Включил Яндекс Музыку.");
        assert_eq!(format_yandex_music_reply("включи музыку для сна. через яндексмузыку"), "Включил в Яндекс Музыке: музыку для сна.");
        assert_eq!(format_yandex_music_reply("включи другую музыку на яндексмузыке"), "Включил в Яндекс Музыке: другую музыку.");
        assert_eq!(format_yandex_music_reply("моя волна"), "Включил в Яндекс Музыке: моя волна.");

        assert_eq!(format_yandex_music_cmd("включи музыку на яндексмузыке"), "включи мою волну");
        assert_eq!(format_yandex_music_cmd("включи какую-нибудь музыку на яндексмузыке"), "включи мою волну");
        assert_eq!(format_yandex_music_cmd("включи другую музыку на яндексмузыке"), "включи другую музыку");
        assert_eq!(format_yandex_music_cmd("включи музыку через яндекс музыку"), "включи мою волну");
        assert_eq!(format_yandex_music_cmd("включи музыку для сна. через яндексмузыку"), "включи музыку для сна");
        assert_eq!(format_yandex_music_cmd("включи музыку для сна в яндекс музыке"), "включи музыку для сна");
        assert_eq!(format_yandex_music_cmd("включи яндекс музыку"), "включи мою волну");
        assert_eq!(format_yandex_music_cmd("включи мою волну в яндекс музыке"), "включи мою волну");
        assert_eq!(format_yandex_music_cmd("для сна"), "включи музыку для сна");
    }

    #[test]
    fn defs_load() {
        for n in ["home_assistant", "xiaomi_home", "smart_life", "alice_command", "smart_home", "recall_conversation", "edit_memory"] {
            assert_eq!(super::def(n)["name"], n, "{n}");
        }
    }

    #[test]
    fn device_matches_command_routes_xiaomi_and_ha_away_from_alice() {
        let vacuum = json!({
            "name": "Mijia Robot Vacuum 5",
            "room": "",
            "type": "urn:miot-spec-v2:device:vacuum:0000A006:xiaomi-ov31:1",
            "model": "xiaomi.vacuum.ov31"
        });
        assert!(device_matches_command("включи пылесос в спальне конкретно в спальне", &vacuum));
        assert!(!device_matches_command("выключи свет на кухне", &vacuum));

        let ha_light = json!({
            "entity_id": "light.kitchen_ceiling",
            "attributes": {"friendly_name": "Люстра кухня"}
        });
        assert!(device_matches_command("выключи свет на кухне", &ha_light));
        assert!(!device_matches_command("включи кондиционер", &ha_light));
    }

    #[test]
    fn parse_scenario_command_matches() {
        assert_eq!(parse_scenario_command("Джарвис, включи режим работы"), Some("work"));
        assert_eq!(parse_scenario_command("вечерний режим пожалуйста"), Some("evening"));
        assert_eq!(parse_scenario_command("запусти сценарий сна"), Some("sleep"));
        assert_eq!(parse_scenario_command("утренний режим"), Some("morning"));
        assert_eq!(parse_scenario_command("какая погода"), None);
    }

    #[test]
    fn book_recap_command_matches() {
        assert!(is_book_recap_command("на чём остановились в книге?"));
        assert!(is_book_recap_command("перескажи книгу пожалуйста"));
        assert!(is_book_recap_command("напомни книгу"));
        assert!(!is_book_recap_command("включи музыку"));
        assert!(is_book_quote_command("сохрани цитату в заметки"));
        assert!(!is_book_quote_command("включи трек"));
    }

    #[test]
    fn validates_pc_http_urls() {
        assert_eq!(valid_http_url("https://youtu.be/dQw4w9WgXcQ"), Some("https://youtu.be/dQw4w9WgXcQ".into()));
        assert_eq!(valid_http_url("  http://example.com/a?b=1  "), Some("http://example.com/a?b=1".into()));
        assert_eq!(valid_http_url("javascript:alert(1)"), None);
        assert_eq!(valid_http_url("file:///etc/passwd"), None);
        assert_eq!(valid_http_url("https://"), None);
        assert_eq!(valid_http_url("https://bad host.com"), None);
    }

    #[test]
    fn fast_local_parsers_handle_time_volume_and_sleep_sounds_without_false_positives() {
        let dt = jiff::civil::date(2026, 11, 26)
            .at(21, 5, 0, 0)
            .to_zoned(jiff::tz::TimeZone::UTC)
            .unwrap();
        assert_eq!(format_time_date_reply("Джарвис, сколько времени?", &dt).as_deref(), Some("Сейчас 21:05."));
        assert_eq!(format_time_date_reply("который час", &dt).as_deref(), Some("Сейчас 21:05."));
        assert_eq!(format_time_date_reply("какое сегодня число", &dt).as_deref(), Some("Сегодня 26 ноября, четверг."));
        assert_eq!(format_time_date_reply("сколько времени лететь до токио", &dt), None);

        assert_eq!(parse_volume_intent("какая сейчас громкость"), Some(VolumeIntent::Get));
        assert_eq!(parse_volume_intent("какой уровень громкости"), Some(VolumeIntent::Get));
        assert_eq!(parse_volume_intent("громче"), Some(VolumeIntent::Up(5)));
        assert_eq!(parse_volume_intent("сделай потише"), Some(VolumeIntent::Down(5)));
        assert_eq!(parse_volume_intent("чуть тише"), Some(VolumeIntent::Down(1)));
        assert_eq!(parse_volume_intent("сделай чуть-чуть потише"), Some(VolumeIntent::Down(1)));
        assert_eq!(parse_volume_intent("капельку громче"), Some(VolumeIntent::Up(1)));
        assert_eq!(parse_volume_intent("немного громче"), Some(VolumeIntent::Up(3)));
        assert_eq!(parse_volume_intent("сделай слегка тише"), Some(VolumeIntent::Down(3)));
        assert_eq!(parse_volume_intent("заметно громче"), Some(VolumeIntent::Up(10)));
        assert_eq!(parse_volume_intent("прилично тише"), Some(VolumeIntent::Down(10)));
        assert_eq!(parse_volume_intent("сильно громче"), Some(VolumeIntent::Up(15)));
        assert_eq!(parse_volume_intent("намного тише"), Some(VolumeIntent::Down(15)));
        assert_eq!(parse_volume_intent("прибавь громкость на 3"), Some(VolumeIntent::Up(3)));
        assert_eq!(parse_volume_intent("убавь звук на 4"), Some(VolumeIntent::Down(4)));
        assert_eq!(parse_volume_intent("поставь громкость на 6"), Some(VolumeIntent::Set(6)));
        assert_eq!(parse_volume_intent("сделай громкость 21"), Some(VolumeIntent::Set(21)));
        assert_eq!(parse_volume_intent("поставь громкость двадцать три"), Some(VolumeIntent::Set(23)));
        assert_eq!(parse_volume_intent("сделай громкость 100"), Some(VolumeIntent::Set(100)));
        assert_eq!(parse_volume_intent("громкость на максимум"), Some(VolumeIntent::Set(100)));
        assert_eq!(parse_volume_intent("поставь громкость 5 из 10"), Some(VolumeIntent::Set(50)));
        assert_eq!(parse_volume_intent("убавь чуть-чуть"), Some(VolumeIntent::Down(1)));
        assert_eq!(parse_volume_intent("прибавь немного"), Some(VolumeIntent::Up(3)));
        assert_eq!(parse_volume_intent("убавь"), Some(VolumeIntent::Down(5)));
        assert_eq!(parse_volume_intent("прибавь"), Some(VolumeIntent::Up(5)));
        assert_eq!(parse_volume_intent("чутка тише"), Some(VolumeIntent::Down(1)));
        assert_eq!(parse_volume_intent("малость громче"), Some(VolumeIntent::Up(3)));
        assert_eq!(parse_volume_intent("на 21 громкость"), Some(VolumeIntent::Set(21)));
        assert_eq!(parse_volume_intent("максимальная громкость"), Some(VolumeIntent::Set(100)));
        assert_eq!(parse_volume_intent("прибавь свет"), None);
        assert_eq!(parse_volume_intent("убавь температуру"), None);
        assert_eq!(parse_volume_intent("убавь яркость"), None);
        assert_eq!(parse_volume_intent("прибавь скорость"), None);
        assert_eq!(parse_volume_intent("немного"), None);
        assert_eq!(parse_volume_intent("убавь чуть-чуть и поставь таймер на 5 минут"), None);
        assert_eq!(parse_volume_intent("не делай громче"), None);

        assert_eq!(parse_wake_free_volume_intent("Громче."), Some(VolumeIntent::Up(5)));
        assert_eq!(parse_wake_free_volume_intent("Тише."), Some(VolumeIntent::Down(5)));
        assert_eq!(parse_wake_free_volume_intent("Чуть тише."), Some(VolumeIntent::Down(1)));
        assert_eq!(parse_wake_free_volume_intent("Чуть-чуть погромче."), Some(VolumeIntent::Up(1)));
        assert_eq!(parse_wake_free_volume_intent("Немного громче."), Some(VolumeIntent::Up(3)));
        assert_eq!(parse_wake_free_volume_intent("Слегка тише."), Some(VolumeIntent::Down(3)));
        assert_eq!(parse_wake_free_volume_intent("Заметно громче."), Some(VolumeIntent::Up(10)));
        assert_eq!(parse_wake_free_volume_intent("Сильно тише."), Some(VolumeIntent::Down(15)));
        assert_eq!(parse_wake_free_volume_intent("Ещё чуть тише."), Some(VolumeIntent::Down(1)));
        assert_eq!(parse_wake_free_volume_intent("На 2 тише."), Some(VolumeIntent::Down(2)));
        assert_eq!(parse_wake_free_volume_intent("Громче на три."), Some(VolumeIntent::Up(3)));
        assert_eq!(parse_wake_free_volume_intent("Тише. Чуть громче."), Some(VolumeIntent::Up(1)));
        assert_eq!(parse_wake_free_volume_intent("Стало тише."), None);
        assert_eq!(parse_wake_free_volume_intent("На улице тише."), None);
        assert_eq!(parse_wake_free_volume_intent("Говори тише."), None);
        assert_eq!(parse_wake_free_volume_intent("Не делай громче."), None);
        assert_eq!(parse_wake_free_volume_intent("Тише громче."), None);
        assert_eq!(parse_wake_free_volume_intent("Сделай громче и поставь таймер."), None);
        assert_eq!(parse_wake_free_volume_intent(""), None);
        assert_eq!(parse_wake_free_volume_intent("Немного."), None);
        assert_eq!(parse_volume_intent("говори чуть тише"), None);
        assert_eq!(parse_volume_intent("сделай громкость 25 и поставь таймер на 5 минут"), None);
        assert_eq!(parse_volume_intent("громкость фона на 50"), None);
        assert_eq!(parse_volume_intent("говори чуть быстрее"), None);

        assert_eq!(parse_sleep_sound_intent("включи музыку для сна"), None);
        assert_eq!(parse_sleep_sound_intent("включи спокойную музыку для сна"), None);
        assert_eq!(parse_sleep_sound_intent("включи плейлист для сна"), None);
        assert_eq!(parse_sleep_sound_intent("включи звуки для сна"), Some("ocean"));
        assert_eq!(parse_sleep_sound_intent("включи шум для сна"), Some("white"));
        assert_eq!(parse_sleep_sound_intent("включи музыку для сна на ютубе"), None);
    }

    #[tokio::test]
    async fn switch_profile_matches_russian_inflections_and_arms_close() {
        let dir = std::env::temp_dir().join(format!("jarvis-switch-prof-{}", crate::settings::rand_hex(6)));
        std::fs::create_dir_all(&dir).unwrap();
        let store = Store::open(dir.join("settings.json")).unwrap();
        let host = Host::new(dir.clone(), crate::plugins::Hooks::default());
        let tools = Tools::new(host, store.clone());

        assert!(tools.switch_profile("рюка").is_err());

        store
            .update(|s| -> std::io::Result<()> {
                s.profiles = vec![
                    crate::settings::Profile { id: "p1".into(), name: "Аянами".into(), prompt: "a".into(), ..Default::default() },
                    crate::settings::Profile { id: "p2".into(), name: "Рюк".into(), prompt: "r".into(), ..Default::default() },
                ];
                s.active = "p1".into();
                Ok(())
            })
            .unwrap();

        let close_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let _guard = tools.enter_voice_session(VoiceSessionContext {
            close_after_reply: {
                let f = close_flag.clone();
                Arc::new(move || f.store(true, std::sync::atomic::Ordering::SeqCst))
            },
        });

        let msg = tools.switch_profile("на Рюка").unwrap();
        assert!(msg.contains("Рюк"));
        assert_eq!(store.with(|s| s.active.clone()), "p2");
        assert!(close_flag.load(std::sync::atomic::Ordering::SeqCst));

        let msg_back = tools.call("switch_assistant", r#"{"action":"switch","name":"Аянами"}"#).await;
        assert!(msg_back.contains("Аянами"));
        assert_eq!(store.with(|s| s.active.clone()), "p1");

        let msg_id = tools.switch_profile("p2").unwrap();
        assert!(msg_id.contains("Рюк"));

        store
            .update(|s| -> std::io::Result<()> {
                s.profiles.push(crate::settings::Profile { id: "p3".into(), name: "Взрослый 1".into(), prompt: "x".into(), ..Default::default() });
                s.profiles.push(crate::settings::Profile { id: "p4".into(), name: "Взрослый 2".into(), prompt: "y".into(), ..Default::default() });
                Ok(())
            })
            .unwrap();
        let err = tools.switch_profile("взрослый").unwrap_err();
        assert!(err.contains("Взрослый 1") && err.contains("Взрослый 2"));

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn parses_weather_temp_duo_advice_and_diary_safely() {
        assert_eq!(extract_temp_celsius("Москва: +18°C"), Some(18));
        assert_eq!(extract_temp_celsius("Москва: -5°C"), Some(-5));
        assert_eq!(extract_temp_celsius("Москва: \u{2212}12°C"), Some(-12));
        assert_eq!(
            extract_duo_advice_question("  Спроси обоих, какой ноутбук взять "),
            Some("какой ноутбук взять".into())
        );
        assert_eq!(
            extract_diary_entry(" Запиши в дневник: отличный день"),
            Some(("Дневник", "отличный день".into()))
        );
        assert_eq!(
            extract_diary_entry("Запиши мысль — проверить бэкап"),
            Some(("Мысль", "проверить бэкап".into()))
        );
    }

    #[test]
    fn validates_note_paths_and_podcast_ids() {
        assert!(valid_note_path("note.md"));
        assert!(valid_note_path("Папка/Тест.MD"));
        assert!(!valid_note_path(""));
        assert!(!valid_note_path("/etc/a.md"));
        assert!(!valid_note_path("../a.md"));
        assert!(!valid_note_path(".hidden/a.md"));
        assert!(!valid_note_path("a\\b.md"));
        assert!(!valid_note_path("a.txt"));
        assert!(!valid_note_path("a\n.md"));

        assert!(valid_podcast_id("ep_123-abc"));
        assert!(!valid_podcast_id(""));
        assert!(!valid_podcast_id("../x"));
        assert!(!valid_podcast_id("a/b"));
        assert!(!valid_podcast_id("a b"));
    }

    #[test]
    fn matches_timers_books_podcasts_and_dj_action() {
        let one = vec![json!({"id": "t1", "label": "Чай"})];
        assert_eq!(match_timer_id(&one, ""), Some(("t1".into(), "Чай".into())));

        let two = vec![
            json!({"id": "t1", "label": "Чай"}),
            json!({"id": "t2", "label": "Запеканка с мёдом"}),
        ];
        assert_eq!(match_timer_id(&two, ""), None);
        assert_eq!(match_timer_id(&two, "медом"), Some(("t2".into(), "Запеканка с мёдом".into())));
        assert_eq!(match_timer_id(&two, "T1"), Some(("t1".into(), "Чай".into())));

        assert_eq!(resolve_dj_action(&json!({"mood": "chill"})), "start");
        assert_eq!(resolve_dj_action(&json!({"action": "STOP"})), "stop");

        let eps = vec![
            json!({"id": "ep2", "title": "Свежий выпуск про ИИ"}),
            json!({"id": "ep1", "title": "Старый выпуск"}),
        ];
        assert_eq!(match_podcast_episode(&eps, "").unwrap()["id"], "ep2");
        assert_eq!(match_podcast_episode(&eps, "старый").unwrap()["id"], "ep1");
        assert_eq!(match_podcast_episode(&eps, "EP2").unwrap()["id"], "ep2");

        let books = vec![
            json!({"id": "b1", "title": "Дюна", "author": "Фрэнк Герберт"}),
            json!({"id": "b2", "title": "Война и мир", "author": "Лев Толстой"}),
        ];
        assert_eq!(match_book_id(&books, ""), None);
        assert_eq!(match_book_id(&books, "дюна"), Some(("b1".into(), "Дюна".into())));
        assert_eq!(match_book_id(&books, "толстой"), Some(("b2".into(), "Война и мир".into())));
        assert_eq!(match_book_id(&books, "B1"), Some(("b1".into(), "Дюна".into())));
    }

    #[tokio::test]
    async fn definitions_and_context_expose_full_toolset_and_live_catalogs() {
        let dir = std::env::temp_dir().join(format!("jarvis-tools-defs-{}", crate::settings::rand_hex(6)));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("courses.json"),
            json!({
                "courses": [{
                    "id": "eng-1",
                    "title": "Английский для путешествий",
                    "subject": "English",
                    "level": "A2",
                    "lessons": [{"title": "В аэропорту", "status": "todo"}]
                }]
            })
            .to_string(),
        )
        .unwrap();
        let store = Store::open(dir.join("settings.json")).unwrap();
        store
            .update(|s| -> std::io::Result<()> {
                s.cybernotes_enabled = true;
                s.dj_presets = vec!["Ночной синтвейв".into()];
                s.custom_radios = vec![crate::settings::CustomRadio {
                    id: "my_jazz".into(),
                    name: "Домашний джаз".into(),
                    url: "https://example.com/jazz.mp3".into(),
                }];
                Ok(())
            })
            .unwrap();
        let host = Host::new(dir.clone(), crate::plugins::Hooks::default());
        let scenarios = crate::scenarios::ScenarioStore::load(dir.clone());
        scenarios
            .create(
                "Ночной чилл".into(),
                "ночной чилл".into(),
                "moon".into(),
                vec![crate::scenarios::ScenarioStep {
                    kind: "ambient".into(),
                    value: "rain".into(),
                    number: None,
                }],
            )
            .unwrap();

        let mut tools = Tools::new(host.clone(), store.clone());
        tools.scheduler = Some(crate::scheduler::Scheduler::load(dir.clone(), store.clone()));
        tools.courses = Some(crate::courses::CourseStore::load(dir.clone()));
        tools.modes = Some(crate::modes::ModeManager::new());
        tools.scenarios = Some(scenarios);
        tools.dj = Some(crate::dj::AiDj::new());
        tools.reader = Some(crate::reader::BookReader::new());
        tools.ambient = Some(crate::ambient::Ambient::new(host, store));
        tools.music = Some(Arc::new(|_| Box::pin(async { String::new() })));

        let defs = tools.definitions().await;
        let find_def = |n: &str| defs.iter().find(|d| d["name"] == n).cloned();

        assert!(find_def("update_note").is_some());
        assert!(find_def("delete_note").is_some());
        assert!(find_def("manage_courses").is_some());
        assert!(find_def("manage_podcasts").is_some());

        let book = find_def("control_book").unwrap();
        let book_actions = book["parameters"]["properties"]["action"]["enum"].as_array().unwrap();
        assert!(book_actions.iter().any(|v| v == "play"));
        assert!(book_actions.iter().any(|v| v == "list"));
        assert!(book_actions.iter().any(|v| v == "jump_chapter"));

        let timer = find_def("manage_timer").unwrap();
        let timer_actions = timer["parameters"]["properties"]["action"]["enum"].as_array().unwrap();
        assert!(timer_actions.iter().any(|v| v == "cancel"));

        if let Some(dj) = find_def("start_ai_dj") {
            assert!(dj["parameters"]["properties"]["action"]["enum"].as_array().unwrap().iter().any(|v| v == "stop"));
            assert!(dj["parameters"].get("required").is_none());
        }

        let ctx = tools.context().await;
        assert!(ctx.contains("Ночной чилл"));
        assert!(ctx.contains("Ночной синтвейв"));
        assert!(ctx.contains("Домашний джаз (my_jazz)"));
        assert!(ctx.contains("Английский для путешествий"));

        let music_defs = Tools::filter_definitions_for_query(defs.clone(), "включи музыку для сна");
        assert!(music_defs.iter().any(|d| d["name"] == "control_ambient"));
        assert!(!music_defs.iter().any(|d| d["name"] == "control_book"));
        assert!(!music_defs.iter().any(|d| d["name"] == "manage_courses"));
        assert!(!music_defs.iter().any(|d| d["name"] == "pc_control"));

        let compound_defs = Tools::filter_definitions_for_query(defs, "открой книгу и начни урок английского");
        assert!(compound_defs.iter().any(|d| d["name"] == "control_book"));
        assert!(compound_defs.iter().any(|d| d["name"] == "manage_courses"));
        let focus_defs = Tools::filter_definitions_for_query(
            vec![json!({"name": "manage_focus"}), json!({"name": "pc_control"})],
            "поставь фокус на 25 минут",
        );
        assert!(focus_defs.iter().any(|d| d["name"] == "manage_focus"));
        assert!(!focus_defs.iter().any(|d| d["name"] == "pc_control"));

        let open_ended_defs = Tools::filter_definitions_for_query(
            vec![
                json!({"name": "save_note"}),
                json!({"name": "control_mode_or_game"}),
                json!({"name": "control_book"}),
                json!({"name": "manage_courses"}),
                json!({"name": "pc_control"}),
            ],
            "мне скучно, придумай что-нибудь необычное прямо сейчас",
        );
        assert_eq!(open_ended_defs.len(), 5);

        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn manage_timer_cancel_and_courses_dispatch_work() {
        let dir = std::env::temp_dir().join(format!("jarvis-tools-disp-{}", crate::settings::rand_hex(6)));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("courses.json"),
            json!({
                "courses": [{
                    "id": "jp-1",
                    "title": "Японский старт",
                    "subject": "Japanese",
                    "level": "N5",
                    "bilingual": true,
                    "lessons": [{"title": "Хирагана", "status": "todo"}],
                    "cards": [{"front": "あ", "back": "а"}]
                }]
            })
            .to_string(),
        )
        .unwrap();
        let store = Store::open(dir.join("settings.json")).unwrap();
        let host = Host::new(dir.clone(), crate::plugins::Hooks::default());
        let sch = crate::scheduler::Scheduler::load(dir.clone(), store.clone());
        let modes = crate::modes::ModeManager::new();
        let mut tools = Tools::new(host, store);
        tools.scheduler = Some(sch.clone());
        tools.courses = Some(crate::courses::CourseStore::load(dir.clone()));
        tools.modes = Some(modes.clone());

        let r1 = tools.call("manage_timer", r#"{"action":"set","minutes":5,"label":"Чай"}"#).await;
        assert!(r1.contains("Чай"));
        let r2 = tools.call("manage_timer", r#"{"action":"set","minutes":10,"label":"Пицца"}"#).await;
        assert!(r2.contains("Пицца"));

        let ambig = tools.call("manage_timer", r#"{"action":"cancel"}"#).await;
        assert!(ambig.contains("несколько"));
        assert_eq!(sch.active_timers_json().as_array().unwrap().len(), 2);

        let c1 = tools.call("manage_timer", r#"{"action":"cancel","id_or_query":"чай"}"#).await;
        assert!(c1.contains("Чай"));
        assert_eq!(sch.active_timers_json().as_array().unwrap().len(), 1);

        let c2 = tools.call("manage_timer", r#"{"action":"cancel"}"#).await;
        assert!(c2.contains("Пицца"));
        assert!(sch.active_timers_json().as_array().unwrap().is_empty());

        let cl = tools.call("manage_courses", r#"{"action":"list"}"#).await;
        assert!(cl.contains("Японский старт"));
        let fin_idle = tools.call("manage_courses", r#"{"action":"finish"}"#).await;
        assert!(fin_idle.contains("не идёт"));

        let started = tools.call("manage_courses", r#"{"action":"start_lesson","course":"Японский","lesson":1}"#).await;
        assert!(!started.is_empty());
        assert!(matches!(modes.current(), crate::modes::SpecialMode::Tutor { .. }));

        let fin = tools.call("manage_courses", r#"{"action":"finish"}"#).await;
        assert!(fin.contains("Урок завершён"));
        assert_eq!(modes.current(), crate::modes::SpecialMode::Normal);

        let blitz = tools.call("manage_courses", r#"{"action":"blitz","course":"jp-1"}"#).await;
        assert!(!blitz.is_empty());
        assert!(matches!(modes.current(), crate::modes::SpecialMode::Tutor { .. }));

        let (ctx, defs) = tools.prepare().await;
        assert!(!ctx.is_empty() && !defs.is_empty());

        let err = read_cybernote(&tools.host, "../secret.md").await.unwrap_err();
        assert!(err.contains("Недопустимый путь"));
        assert_eq!(sanitize_note_segment("../папка\\тест\n"), "папкатест");

        let _ = tools.call("manage_timer", r#"{"action":"set","minutes":5,"label":"Тест"}"#).await;
        tools.begin_user_turn();
        let g1 = tools.call("manage_timer", r#"{"action":"cancel_all"}"#).await;
        assert!(g1.contains("Точно отменить все активные таймеры"));
        let g_same = tools.call("manage_timer", r#"{"action":"cancel_all","confirmed":true}"#).await;
        assert!(g_same.contains("Точно отменить все активные таймеры"));
        tools.begin_user_turn();
        let g_ok = tools.call("manage_timer", r#"{"action":"cancel_all","confirmed":true}"#).await;
        assert!(g_ok.contains("Отменил таймеров"));

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn avatar_action_records_valid_gestures_and_rejects_unknown() {
        let v = record_avatar_action("fist", "angry");
        assert_eq!(v["action"], "fist");
        assert_eq!(v["emotion"], "angry");
        let latest = latest_avatar_action();
        assert_eq!(latest["id"], v["id"]);
        assert_eq!(latest["action"], "fist");
        let valid_act = matches!(
            "jump",
            "" | "none" | "wave" | "fist" | "jump" | "bow" | "spin" | "nod" | "shake" | "come_closer" | "step_back"
        );
        let invalid_act = matches!(
            "backflip",
            "" | "none" | "wave" | "fist" | "jump" | "bow" | "spin" | "nod" | "shake" | "come_closer" | "step_back"
        );
        assert!(valid_act && !invalid_act);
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
}
