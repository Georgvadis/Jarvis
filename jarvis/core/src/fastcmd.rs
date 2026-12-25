//! Быстрые команды без модели: «стоп», команды Алисе (таймеры, будильники, музыка), короткие команды
//! умного дома. Распознаются по расшифровке речи и выполняются сразу.

use regex_lite::Regex;
use std::sync::LazyLock;

const LEAD: &str = r"^(?:(?:эй|слушай|так|ну)\s+)?(?:джарвис\s+)?";
const L: &str = "[а-яa-z]";

macro_rules! re {
    ($name:ident, $e:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new(&$e).unwrap());
    };
}

re!(FAST_CMD, format!(r"{LEAD}(включи|выключи|погаси|отключи|зажги|запусти сценарий|запусти|останови)\s+(.+?)(?:\s+пожалуйста)?$"));
re!(COLOR, format!(
    r"{LEAD}(?:сделай|поставь|включи|переключи|измени|смени)\s+(?:цвет\s+)?(.+?)\s+(?:на\s+)?(красн|оранжев|желт|зелен|голуб|син|фиолетов|розов|бел|тепл|холодн|нейтральн){L}*(?:\s+(?:цвет|свет){L}*)?$"
));
re!(LEAD_RE, LEAD);
// Короткая команда завершения разговора. Просьба остановить музыку распознаётся отдельно.
re!(STOP, concat!(
    r"^(?:(?:джарвис|эй|ну|так|все|спасибо|пожалуйста)\s+)*(?:стоп|stop|хватит|замолчи|заткнись|остановись|отбой|тихо|умолкни|прекрати|достаточно|пока|",
    r"(?:закрой|закончи|заверши|выключи)\s+(?:чат|разговор|диалог)|на этом все|можешь идти|свободен)(?:\s+(?:джарвис|уже|все|пожалуйста|спасибо))*$"
));
re!(STOP_ALL, r"(?:^|\s)(?:стоп|stop|остановись|прекрати)(?:\s|$)");
re!(HOME_WORDS, r"(свет|ламп|люстр|лент|торшер|пылесос|пылик|робот|кондиц|кондей|кондер|розетк|увлажнит|очистит|чайник|телевизор|яркост|сценари|штор|занавес|обогрев|вентилятор|температур)");
re!(HOME_VERBS, format!(
    r"{LEAD}(?:включи|выключи|погаси|отключи|зажги|запусти|останови|сделай|поставь|убавь|прибавь|увеличь|уменьши|открой|закрой|отправь|верни)\s"
));
// «таймер на минуту», «будильник на семь» — без глагола тоже просьба к Алисе
re!(ALICE_VERBS, r"^(?:включи|выключи|поставь|заведи|запусти|отмени|убери|удали|останови|сделай|прибавь|убавь|продолжи|напомни|разбуди|засеки|сколько осталось|какие|что (?:сейчас )?играет|громче|потише|тише|пауза|дальше|следующ|таймер|будильник)");
re!(ALICE_THINGS, r"(таймер|будильник|напомни|напоминани|разбуди|засеки|музык|песн|трек|плейлист|радио|подкаст|сказк|звуки|громкост|громче|потише|тише|на паузу|пауза|играет|блютуз|bluetooth|мо(?:я|ю|ей)\s+волн[а-я]*)");
re!(MUSIC_PLAY, r"^(?:включи|поставь|заведи|запусти)(?:\s|$)");
re!(MUSIC_WORDS, r"(музык|песн|трек|плейлист|радио|подкаст|альбом|мо(?:я|ю|ей)\s+волн[а-я]*)");
re!(NOT_MUSIC, r"(таймер|будильник|напомни|напоминани|разбуди|засеки|громкост|громче|потише|тише|пауз|блютуз|bluetooth)");
re!(YOUTUBE, r"(?:^|\s)(?:ютуб[а-я]*|ютьюб[а-я]*|ютюб[а-я]*|youtube|youtu\s+be|yt)(?:\s|$)");
re!(YANDEX_MUSIC, r"(?:^|\s)(?:яндекс[а-я]*|алис[а-я]*|мо(?:я|ю)\s+волн[а-я]*)(?:\s|$)");
re!(ALICE_SCHEDULE, r"^(?:(?:разбуди|напомни|засеки)(?:\s|$)|(?:(?:поставь|заведи|запусти|включи|установи|создай)\s+)?(?:будильник|таймер|напоминание)(?:\s|$))");
re!(DURATION_WORD, r"^(?:(?:секунд|минут|час|день|дня|дней|недел|месяц|полминут|полчас)[а-я]*|сутки|суток)$");

pub const ALICE_TIME_QUESTION: &str = "Повтори команду целиком и укажи, когда или через сколько.";
pub const YOUTUBE_QUESTION: &str = "Что включить на YouTube? Назови трек или исполнителя.";
pub const PLAYLIST_QUESTION: &str = "Какой плейлист включить? Назови его название.";

pub fn youtube_request(text: &str) -> bool {
    let bare = strip_lead(&norm_text(text));
    MUSIC_PLAY.is_match(bare.strip_prefix("пожалуйста ").unwrap_or(&bare)) && YOUTUBE.is_match(&bare)
}

pub fn yandex_music_request(text: &str) -> bool {
    let bare = strip_lead(&norm_text(text));
    YANDEX_MUSIC.is_match(&bare)
}

pub fn clarification(text: &str) -> Option<&'static str> {
    let bare = strip_lead(&norm_text(text));
    if classify_schedule(&bare) == AliceSchedule::Pending {
        return Some(ALICE_TIME_QUESTION);
    }
    let bare = bare.strip_prefix("пожалуйста ").unwrap_or(&bare);
    let bare = bare.strip_suffix(" пожалуйста").unwrap_or(bare);
    if MUSIC_PLAY.is_match(bare) && YOUTUBE.is_match(bare)
        && bare.split_whitespace().skip(1).all(|word| matches!(word,
            "на" | "в" | "с" | "из" | "ютуб" | "ютубе" | "ютуба" | "ютьюб" | "ютьюбе" | "ютьюба" | "ютюб" | "ютюбе" | "youtube" |
            "трек" | "песню" | "ролик" | "видео" | "клип" | "плейлист" | "альбом" | "подкаст"))
    {
        return Some(YOUTUBE_QUESTION);
    }
    if MUSIC_PLAY.is_match(bare) {
        let rest: Vec<&str> = bare
            .split_whitespace()
            .skip(1)
            .filter(|w| {
                !matches!(
                    *w,
                    "мой"
                        | "свой"
                        | "сохраненный"
                        | "личный"
                        | "на"
                        | "в"
                        | "с"
                        | "из"
                        | "ютуб"
                        | "ютубе"
                        | "ютуба"
                        | "youtube"
                )
            })
            .collect();
        if !rest.is_empty() && rest.iter().all(|w| matches!(*w, "плейлист" | "плейлисты")) {
            return Some(PLAYLIST_QUESTION);
        }
    }
    let mut words = bare.split_whitespace();
    let verb = words.next()?;
    if ALICE_VERBS.is_match(bare) && matches!(words.next_back(), Some("на" | "в" | "с" | "из" | "для" | "через" | "до")) {
        return Some("Договори, пожалуйста. Что нужно сделать?");
    }
    (verb == bare && MUSIC_PLAY.is_match(bare)).then_some("Что включить?")
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AliceSchedule {
    None,
    Pending,
    Ready,
}

pub fn alice_schedule(text: &str) -> AliceSchedule {
    let bare = strip_lead(&norm_text(text));
    classify_schedule(&bare)
}

fn classify_schedule(bare: &str) -> AliceSchedule {
    if !ALICE_SCHEDULE.is_match(bare) {
        return AliceSchedule::None;
    }
    let bare = bare.strip_suffix(" пожалуйста").unwrap_or(bare);
    let last = bare.split_whitespace().next_back().unwrap_or_default();
    if matches!(last, "через" | "спустя" | "на" | "в" | "к" | "до" | "после" | "перед" | "около" | "и")
        || matches!(bare, "разбуди" | "разбуди меня" | "напомни" | "напомни мне" | "поставь таймер" | "поставь будильник" | "таймер" | "будильник")
    {
        return AliceSchedule::Pending;
    }
    let timer = bare.split_whitespace().take(2).any(|word| word == "таймер");
    let mut words = bare.split_whitespace();
    let relative = words.any(|word| matches!(word, "через" | "спустя") || (timer && word == "на"));
    if relative && !words.any(|word| DURATION_WORD.is_match(word)) {
        return AliceSchedule::Pending;
    }
    AliceSchedule::Ready
}

/// Нижний регистр, ё → е, без знаков препинания, одиночные пробелы.
pub fn norm_text(s: &str) -> String {
    let s = s.to_lowercase().replace('ё', "е");
    let cleaned: String = s.chars().map(|c| if c.is_alphanumeric() || c.is_whitespace() { c } else { ' ' }).collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn is_stop(text: &str) -> bool {
    STOP.is_match(&norm_text(text))
}

/// Фразы, которые могут остановить музыку, если разговор не идёт.
pub fn is_stop_all(text: &str) -> bool {
    let n = norm_text(text);
    STOP.is_match(&n) && STOP_ALL.is_match(&n)
}

/// Чистая команда умного дома («выключи свет», «сделай лампу синей»).
pub fn home_like(n: &str) -> bool {
    FAST_CMD.is_match(n) || COLOR.is_match(n)
}

pub fn strip_lead(n: &str) -> String {
    LEAD_RE.replace(n, "").into_owned()
}

/// Короткий звук «готово» / «не вышло», 16 кГц.
pub fn earcon(ok: bool) -> Vec<i16> {
    use std::f64::consts::PI;
    let tones: &[(f64, f64)] = if ok { &[(880.0, 0.07), (1320.0, 0.09)] } else { &[(660.0, 0.09), (440.0, 0.14)] };
    let rate = 16000.0;
    let mut out = vec![];
    for &(f, d) in tones {
        let n = (d * rate) as usize;
        for i in 0..n {
            let env = (i.min(n - i) as f64 / (0.008 * rate)).min(1.0);
            out.push((9000.0 * env * (2.0 * PI * f * i as f64 / rate).sin()) as i16);
        }
        out.extend(std::iter::repeat_n(0, 16000 / 50));
    }
    out.extend(std::iter::repeat_n(0, 16000 / 10));
    out
}

/// Просьба включить музыку (её Алиса включает из Яндекс Музыки), а не таймер или громкость.
pub fn alice_music_request(bare: &str) -> bool {
    MUSIC_PLAY.is_match(bare) && MUSIC_WORDS.is_match(bare) && !NOT_MUSIC.is_match(bare)
}

/// Просьба из тех, что выполняет только Алиса: вернуть её без имени, чтобы отдать Алисе.
pub fn alice_skill(text: &str) -> Option<String> {
    let bare = strip_lead(&norm_text(text));
    let n = bare.split_whitespace().count();
    if n == 0 || n > 12 {
        return None;
    }
    match classify_schedule(&bare) {
        AliceSchedule::Pending => None,
        AliceSchedule::Ready => Some(bare),
        AliceSchedule::None => (bare == "дальше" || (ALICE_VERBS.is_match(&bare) && ALICE_THINGS.is_match(&bare))).then_some(bare),
    }
}

/// Как alice_skill, но с чётким разделением YouTube Music и Яндекс Музыки:
/// если подключён YouTube, обычные музыкальные просьбы («включи музыку», «включи трек») идут в YouTube;
/// в Яндекс Музыку (Алисе) музыка уходит только при явном упоминании Яндекса / Алисы / Моей волны
/// или если плагин YouTube отсутствует.
pub fn alice_skill_for_ex(text: &str, yandex_music: bool, has_youtube: bool) -> Option<String> {
    if youtube_request(text) || clarification(text).is_some() {
        return None;
    }
    alice_skill(text).filter(|b| {
        if !alice_music_request(b) {
            return true;
        }
        if yandex_music_request(b) {
            return true;
        }
        !has_youtube && yandex_music
    })
}

/// Как alice_skill, но если Яндекс Музыка выключена, музыку Алисе не отдаём: Джарвис включит с YouTube.
#[cfg_attr(not(test), allow(dead_code))]
pub fn alice_skill_for(text: &str, yandex_music: bool) -> Option<String> {
    alice_skill_for_ex(text, yandex_music, false)
}

re!(PROFILE_VERB, r"^(?:переключ(?:и|ись|ить)|смен(?:и|ить)|включ(?:и|ить)|постав(?:ь|ить)|выбер(?:и|ать)|активируй)\s+(.+)$");
re!(PROFILE_NOUN, r"(?:^|\s)(?:профил[ьяюе]?|ассистент[ауе]?)(?:\s|$)");
re!(PROFILE_FILLER, r"^(?:профил[ьяюе]?|ассистент[ауе]?|пожалуйста|режим[ае]?|на|в|для)$");

/// Быстрая команда переключения профиля ассистента («переключи профиль на Рюка», «включи ассистента Аянами»).
pub fn profile_switch_target(text: &str) -> Option<String> {
    let bare = strip_lead(&norm_text(text));
    if !PROFILE_NOUN.is_match(&bare) {
        return None;
    }
    let caps = PROFILE_VERB.captures(&bare)?;
    let target = caps
        .get(1)?
        .as_str()
        .split_whitespace()
        .filter(|w| !PROFILE_FILLER.is_match(w))
        .collect::<Vec<_>>()
        .join(" ");
    (!target.is_empty()).then_some(target)
}

re!(ADDR_LEAD_WORD, r"^(?:джарвис|жарвис|jarvis|эй|хей|слушай|привет|пожалуйста|окей|ок)$");

fn matches_profile_name(word: &str, name: &str) -> bool {
    if word.is_empty() || name.is_empty() {
        return false;
    }
    if word == name {
        return true;
    }
    let wlen = word.chars().count();
    let nlen = name.chars().count();
    if nlen >= 3 && word.starts_with(name) && wlen <= nlen + 2 {
        return true;
    }
    if nlen >= 4 && wlen.abs_diff(nlen) <= 1 && edit_distance(word, name) <= 1 {
        return true;
    }
    if nlen >= 5 && wlen.abs_diff(nlen) <= 1 && wake_starts_compat(word, name) && acoustic_distance(word, name) <= 10 {
        return true;
    }
    false
}

/// Обращение к персонажу по имени в начале фразы: «Рюк, расскажи про яблоки» → Some((id, "расскажи про яблоки")).
pub fn addressed_profile(text: &str, profiles: &[(String, String)]) -> Option<(String, String)> {
    let mut rest = text.trim();
    for _ in 0..3 {
        let token_end = rest
            .find(|c: char| c.is_whitespace() || matches!(c, ',' | ':' | ';' | '!' | '?' | '.'))
            .unwrap_or(rest.len());
        let raw_tok = &rest[..token_end];
        let norm_tok = norm_text(raw_tok);
        if norm_tok.is_empty() {
            let next = rest[token_end..].trim_start_matches(|c: char| {
                c.is_whitespace() || matches!(c, ',' | ':' | ';' | '!' | '?' | '.' | '-' | '—')
            });
            if next.len() == rest.len() {
                break;
            }
            rest = next;
            continue;
        }
        // Сначала проверяем совпадение с именем персонажа (даже если персонажа зовут «Джарвис»)
        for (id, name) in profiles {
            let norm_name = norm_text(name);
            let first_part = norm_name.split_whitespace().next().unwrap_or("");
            if first_part.chars().count() < 2 {
                continue;
            }
            if matches_profile_name(&norm_tok, first_part) {
                let tail = rest[token_end..]
                    .trim_start_matches(|c: char| {
                        c.is_whitespace() || matches!(c, ',' | ':' | ';' | '!' | '?' | '.' | '-' | '—')
                    })
                    .trim();
                return Some((id.clone(), tail.to_string()));
            }
        }
        if ADDR_LEAD_WORD.is_match(&norm_tok) {
            rest = rest[token_end..].trim_start_matches(|c: char| {
                c.is_whitespace() || matches!(c, ',' | ':' | ';' | '!' | '?' | '.' | '-' | '—')
            });
            continue;
        }
        break;
    }
    None
}

/// Короткая команда умного дома без обращения к каталогу устройств — её можно отдать Алисе целиком.
pub fn home_command_local(text: &str) -> Option<String> {
    if youtube_request(text) || clarification(text).is_some() {
        return None;
    }
    let n = norm_text(text);
    let bare = strip_lead(&n);
    if bare.is_empty() || bare.split_whitespace().count() > 9 || alice_music_request(&bare) {
        return None;
    }
    (home_like(&n) || (HOME_VERBS.is_match(&format!("{n} ")) && HOME_WORDS.is_match(&n))).then_some(bare)
}

fn wake_token_matches(tok: &str, phrase: &str, profile_name: &str) -> bool {
    if tok.is_empty() {
        return false;
    }
    for raw in [phrase, profile_name] {
        let norm = norm_text(raw);
        let first = norm.split_whitespace().next().unwrap_or("");
        if first.chars().count() < 2 {
            continue;
        }
        if matches_profile_name(tok, first) {
            return true;
        }
        // Хвост слова активации из preroll микрофона («Аянами» → «янами» / «нами», «Джарвис» → «жарвис» / «арвис»).
        let chars: Vec<char> = first.chars().collect();
        if chars.len() >= 5 {
            for start in 1..=(chars.len() - 4) {
                let suf: String = chars[start..].iter().collect();
                if tok == suf {
                    return true;
                }
            }
        }
    }
    false
}

/// Является ли одиночное слово (или с «эй/слушай») самим именем или его обрезанным хвостом («нами», «янами»).
pub fn is_clipped_wake_word(word: &str, phrase: &str, profile_name: &str) -> bool {
    let tok = norm_text(word);
    wake_token_matches(&tok, phrase, profile_name)
}

/// Срезает в начале реплики активное слово активации, имя профиля или его обрезанный хвост из preroll
/// (например «нами Следующий.» → «Следующий.», «янами включи трек» → «включи трек»).
pub fn strip_active_wake_prefix(text: &str, phrase: &str, profile_name: &str) -> String {
    let mut rest = text.trim();
    for _ in 0..2 {
        let token_end = rest
            .find(|c: char| c.is_whitespace() || matches!(c, ',' | ':' | ';' | '!' | '?' | '.'))
            .unwrap_or(rest.len());
        let norm_tok = norm_text(&rest[..token_end]);
        if norm_tok.is_empty() {
            let next = rest[token_end..].trim_start_matches(|c: char| {
                c.is_whitespace() || matches!(c, ',' | ':' | ';' | '!' | '?' | '.' | '-' | '—')
            });
            if next.len() == rest.len() {
                break;
            }
            rest = next;
            continue;
        }
        if wake_token_matches(&norm_tok, phrase, profile_name) {
            let tail = rest[token_end..]
                .trim_start_matches(|c: char| {
                    c.is_whitespace() || matches!(c, ',' | ':' | ';' | '!' | '?' | '.' | '-' | '—')
                })
                .trim();
            if !tail.is_empty() {
                return tail.to_string();
            }
            return text.trim().to_string();
        }
        if matches!(norm_tok.as_str(), "эй" | "хей" | "слушай" | "ну" | "так") {
            let next = rest[token_end..].trim_start_matches(|c: char| {
                c.is_whitespace() || matches!(c, ',' | ':' | ';' | '!' | '?' | '.' | '-' | '—')
            });
            if next.is_empty() {
                break;
            }
            rest = next;
            continue;
        }
        break;
    }
    text.trim().to_string()
}

// ---- имя в расшифровке ----
// Проверочная расшифровка часто слышит «Джарвис» иначе: «Джарис», «Чарлис», «Жарови», «Дарвис».

/// Куски, которые бывают только в самом имени: ищем их в любом месте фразы.
const NAME_SURE: &[&str] = &["арвис", "арвес", "джарв", "жарв", "чарв", "дарв", "ярвис", "джерв", "jarv"];

pub fn edit_distance(a: &str, b: &str) -> usize {
    let (ra, rb): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut prev: Vec<usize> = (0..=rb.len()).collect();
    for i in 1..=ra.len() {
        let mut cur = vec![i; rb.len() + 1];
        for j in 1..=rb.len() {
            let cost = usize::from(ra[i - 1] != rb[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        prev = cur;
    }
    prev[rb.len()]
}

/// Слово похоже на «Джарвис» (для первых слов фразы, где имя и должно стоять).
pub fn name_like(w: &str) -> bool {
    let w = w.to_lowercase().replace('ž', "zh").replace('š', "sh");
    if ["jarvis", "jervis", "zharvis", "charvis", "djarvis", "dzharvis", "zarvis"].contains(&w.as_str()) {
        return true;
    }
    if (w.starts_with("jar") || w.starts_with("djar") || w.starts_with("zhar")) && edit_distance(&w, "jarvis") <= 2 {
        return true;
    }
    if NAME_SURE.iter().any(|s| w.contains(s)) {
        return true;
    }
    if ["джар", "жар", "чарлис", "джер", "жерв"].iter().any(|p| w.starts_with(p)) {
        return true;
    }
    let n = w.chars().count();
    (5..=9).contains(&n) && edit_distance(&w, "джарвис") <= 2
}

/// Номер слова-имени во фразе: точные куски имени — где угодно, похожие слова — только в первых двух.
pub fn name_pos(words: &[&str]) -> Option<usize> {
    words.iter().position(|w| NAME_SURE.iter().any(|s| w.contains(s))).or_else(|| words.iter().take(2).position(|w| name_like(w)))
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn has_name(text: &str) -> bool {
    let n = norm_text(text);
    name_pos(&n.split_whitespace().collect::<Vec<_>>()).is_some()
}

/// Та же фраза, но имя записано как «джарвис»: быстрые команды знают только правильное написание.
pub fn canon_name(text: &str) -> String {
    let n = norm_text(text);
    let mut words: Vec<&str> = n.split_whitespace().collect();
    if let Some(i) = name_pos(&words) {
        words[i] = "джарвис";
    }
    words.join(" ")
}

/// Детектор уверен, а расшифровка вместо имени услышала другое слово («Сейчас отключи свет»):
/// если остаток фразы — чистая команда или «стоп», считаем, что звали.
pub fn command_for_phrase(text: &str, phrase: &str) -> String {
    let normal = norm_text(text);
    let name = norm_text(phrase);
    if name == norm_text(crate::wake_profiles::DEFAULT_PHRASE) {
        return canon_name(text);
    }
    if name.is_empty() {
        return text.into();
    }
    let lead = ["эй ", "слушай ", "так ", "ну "].iter()
        .find_map(|lead| normal.strip_prefix(lead)).unwrap_or(&normal);
    if lead == name {
        return String::new();
    }
    if let Some(rest) = lead.strip_prefix(&name).and_then(|s| s.strip_prefix(' ')) {
        return rest.into();
    }
    if let Some(rest) = normal.strip_suffix(&name).and_then(|s| s.strip_suffix(' ')) {
        if is_stop(rest) {
            return rest.into();
        }
    }
    text.into()
}
#[cfg_attr(not(test), allow(dead_code))]
pub fn command_after_lost_name(text: &str) -> Option<String> {
    let n = norm_text(text);
    let words: Vec<&str> = n.split_whitespace().collect();
    if words.len() < 2 {
        return None;
    }
    let rest = words[1..].join(" ");
    (home_like(&rest) || STOP.is_match(&rest)).then(|| format!("джарвис {rest}"))
}

fn is_ru_vowel(c: char) -> bool {
    matches!(c, 'а' | 'е' | 'и' | 'о' | 'у' | 'ы' | 'э' | 'ю' | 'я' | 'й' | 'a' | 'e' | 'i' | 'o' | 'u' | 'y')
}

fn is_similar_phoneme(a: char, b: char) -> bool {
    if a == b {
        return true;
    }
    let (x, y) = if a < b { (a, b) } else { (b, a) };
    matches!(
        (x, y),
        ('а', 'о')
            | ('а', 'э')
            | ('а', 'я')
            | ('э', 'я')
            | ('и', 'ы')
            | ('е', 'и')
            | ('е', 'э')
            | ('и', 'й')
            | ('у', 'ю')
            | ('б', 'п')
            | ('м', 'п')
            | ('б', 'м')
            | ('д', 'т')
            | ('д', 'н')
            | ('н', 'т')
            | ('г', 'к')
            | ('к', 'х')
            | ('г', 'х')
            | ('в', 'ф')
            | ('з', 'с')
            | ('ж', 'ш')
            | ('ч', 'ш')
            | ('л', 'р')
            | ('й', 'я')
    )
}

fn is_ru_stop_consonant(c: char) -> bool {
    matches!(c, 'б' | 'п' | 'д' | 'т' | 'г' | 'к' | 'х')
}

/// Взвешенное фонетическое расстояние (×10) для верификации слова активации по выводу GigaAM-v3.
fn acoustic_distance(a: &str, b: &str) -> usize {
    let ra: Vec<char> = a.chars().collect();
    let rb: Vec<char> = b.chars().collect();
    let mut prev = Vec::with_capacity(rb.len() + 1);
    prev.push(0);
    for &ch in &rb {
        let last = *prev.last().unwrap();
        prev.push(last + if is_ru_vowel(ch) { 5 } else { 8 });
    }
    for &ca in &ra {
        let mut cur = Vec::with_capacity(rb.len() + 1);
        cur.push(prev[0] + if is_ru_vowel(ca) { 5 } else { 8 });
        for (j, &cb) in rb.iter().enumerate() {
            let sub = if ca == cb {
                0
            } else if is_similar_phoneme(ca, cb) {
                4
            } else {
                10
            };
            let ins = cur[j] + if is_ru_vowel(cb) { 5 } else { 8 };
            let del = prev[j + 1] + if is_ru_vowel(ca) { 5 } else { 8 };
            cur.push((prev[j] + sub).min(ins).min(del));
        }
        prev = cur;
    }
    prev[rb.len()]
}

fn wake_starts_compat(w: &str, target: &str) -> bool {
    let mut wc = w.chars();
    let mut tc = target.chars();
    let (Some(w0), Some(t0)) = (wc.next(), tc.next()) else {
        return false;
    };
    if is_similar_phoneme(w0, t0) {
        return true;
    }
    // Допускаем выпадение первого гласного в длинном имени из двух гласных подряд («Аянами» → «Янами»),
    // но не допускаем обрезание всего первого слога («Аянами» ↛ «нами» из фразы «с нами»).
    if target.chars().count() >= 5 && is_ru_vowel(t0) {
        if let Some(t1) = tc.next()
            && is_similar_phoneme(w0, t1)
        {
            return true;
        }
    }
    false
}

fn matches_single_wake_target(norm_transcript: &str, tokens: &[&str], target: &str) -> bool {
    let t = norm_text(target);
    if norm_transcript.is_empty() || t.is_empty() {
        return false;
    }
    let t_words: Vec<&str> = t.split_whitespace().collect();
    if t_words.len() > 1 {
        if norm_transcript.contains(&t) {
            return true;
        }
        return t_words
            .iter()
            .filter(|w| w.chars().count() >= 3)
            .all(|tw| matches_single_wake_target(norm_transcript, tokens, tw));
    }
    let t = t_words[0];
    if t == "джарвис" {
        return tokens.iter().any(|w| name_like(w));
    }
    let tlen = t.chars().count();
    let mut cands: Vec<(String, bool)> = tokens.iter().map(|s| ((*s).to_string(), false)).collect();
    for k in 2..=3 {
        if tokens.len() >= k {
            for win in tokens.windows(k) {
                let joined = win.concat();
                let jlen = joined.chars().count();
                if jlen + 1 >= tlen && jlen <= tlen + 2 {
                    cands.push((joined, true));
                }
            }
        }
    }
    for (idx, (w, is_joined)) in cands.iter().enumerate() {
        let wlen = w.chars().count();
        if w == t {
            return true;
        }
        if *is_joined {
            if tlen >= 5
                && wlen == tlen
                && wake_starts_compat(w, t)
                && edit_distance(w, t) <= 1
                && acoustic_distance(w, t) <= 6
            {
                return true;
            }
            continue;
        }
        if tlen <= 3 {
            // Односложные слова (например, «Рюк»):
            // 1) точная форма / падеж / звонкость в конце («Рюк», «Рюка», «Рюг») — в любой фразе;
            // 2) частые фонетические замены русского ASR для редких коротких имён («Брюк», «Люк», «Крюк») —
            //    только в коротком обращении (≤ 4 слов, в начале фразы), т.к. OWW уже подтвердил акустику.
            if w.starts_with(t) && wlen <= tlen + 1 {
                return true;
            }
            if wlen == tlen {
                let wp: Vec<char> = w.chars().take(2).collect();
                let tp: Vec<char> = t.chars().take(2).collect();
                if wp == tp && acoustic_distance(w, t) <= 4 {
                    return true;
                }
            }
            let short_call = tokens.len() <= 4 && idx < 2;
            if short_call {
                // «Брюк» / «Крюк» / «Дрюк» (одна согласная перед «рюк»)
                if wlen == tlen + 1 && w.ends_with(t) {
                    return true;
                }
                // 3-буквенные фонетические сдвиги после акустического срабатывания OWW:
                // «Люк», «Дюк» (совпадает финал «юк» и оба начинаются на согласный), либо «Рук» (ad <= 4)
                if wlen == tlen {
                    let wc: Vec<char> = w.chars().collect();
                    let tc: Vec<char> = t.chars().collect();
                    if acoustic_distance(w, t) <= 4 {
                        return true;
                    }
                    if wc[1..] == tc[1..] && !is_ru_vowel(wc[0]) && !is_ru_vowel(tc[0]) {
                        return true;
                    }
                    // Голый 1–2-словный зов: «Люб.» ← «Рюк.» (похожий старт + похожая гласная + смычный финал)
                    if tokens.len() <= 2
                        && idx == 0
                        && wc.len() == 3
                        && tc.len() == 3
                        && is_similar_phoneme(wc[0], tc[0])
                        && is_similar_phoneme(wc[1], tc[1])
                        && is_ru_stop_consonant(wc[2])
                        && is_ru_stop_consonant(tc[2])
                    {
                        return true;
                    }
                }
                // Слитный зов «Рюк, а ты?» → «Рука ты?» (основа + «а» в начале короткой фразы)
                if tokens.len() <= 3 && idx == 0 && wlen == tlen + 1 && w.ends_with('а') {
                    let stem: String = w.chars().take(tlen).collect();
                    if wake_starts_compat(&stem, t) && acoustic_distance(&stem, t) <= 4 {
                        return true;
                    }
                }
            }
        } else if tlen == 4 {
            if w.starts_with(t) && wlen <= tlen + 1 {
                return true;
            }
            if (3..=5).contains(&wlen) && wake_starts_compat(w, t) && edit_distance(w, t) <= 1 {
                return true;
            }
        } else {
            // Многосложные имена («Аянами»): допускаем характерный фонетический дрейф русского ASR
            // («Айдами», «Энапи», «Янами», «Айнами»), но отвергаем обычные русские слова («с нами», «цунами»).
            if w.starts_with(t) && wlen <= tlen + 2 {
                return true;
            }
            if wlen + 1 >= tlen && wlen <= tlen + 2 && wake_starts_compat(w, t) {
                if edit_distance(w, t) <= 1 {
                    return true;
                }
                let max_ad = if tlen >= 6 { 14 } else { 10 };
                if acoustic_distance(w, t) <= max_ad {
                    return true;
                }
            }
            // Протетическая согласная на стыке со «стоп»/предлогом в коротком зове («Тайнами.» ← «Аянами»).
            if tokens.len() <= 3 && wlen == tlen + 1 && t.chars().next().is_some_and(is_ru_vowel) {
                let tail: String = w.chars().skip(1).collect();
                if wake_starts_compat(&tail, t) && acoustic_distance(&tail, t) <= 8 {
                    return true;
                }
            }
        }
    }
    false
}

/// Строгая фонетическая верификация полного фрагмента wake-word (~1.75 с) по расшифровке GigaAM-v3.
/// Принимает реальный зов (включая редкие аниме/иностранные имена с фонетическим дрейфом ASR),
/// но надёжно отбрасывает шум, тишину и случайную речь из телевизора.
pub fn matches_wake_verification(text: &str, phrase: &str, profile_name: &str) -> bool {
    let norm = norm_text(text);
    if norm.is_empty() {
        return false;
    }
    let tokens: Vec<&str> = norm.split_whitespace().collect();
    if tokens.is_empty() {
        return false;
    }
    for raw in [phrase, profile_name] {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Multi-WakeWord может хранить "Аянами / Рюк" — проверяем каждую фразу отдельно
        for part in trimmed.split('/') {
            let p = part.trim();
            if !p.is_empty() && matches_single_wake_target(&norm, &tokens, p) {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wake_verification_accepts_real_calls_and_rejects_tv_false_triggers() {
        for ok in [
            "Аянами.",
            "Аянами, включи музыку",
            "Эй, Аянами",
            "Янами",
            "Айнами",
            "Айдами.",
            "Энапи.",
            "Анами",
            "Оянами",
            "А я нами",
            "ну ладно аянами",
            "Тайнами.",
        ] {
            assert!(
                matches_wake_verification(ok, "Аянами", "Аянами"),
                "expected positive match for Аянами: {ok:?}"
            );
        }
        for ok in [
            "Рюк.",
            "Рюк, расскажи",
            "Рюка",
            "Рюг",
            "Эй рюк",
            "Брюк.",
            "Люк.",
            "Брюк. Брюк.",
            "Эй, люк",
            "Брюк, включи музыку",
            "Дюк.",
            "Люб.",
            "Рук.",
            "Рука ты?",
            "Дрюк, включи.",
        ] {
            assert!(
                matches_wake_verification(ok, "Рюк", "Рюк"),
                "expected positive match for Рюк: {ok:?}"
            );
        }
        for ok in [
            "Какаши.",
            "Какаша?",
            "Какаше.",
            "Какаси",
            "Кокаши",
            "Хакаши",
            "Как аши",
            "Как аше",
        ] {
            assert!(
                matches_wake_verification(ok, "Какаши", "Какаши"),
                "expected positive match for Какаши: {ok:?}"
            );
        }
        for ok in ["Джарвис", "Жарвис", "Чарвис", "Джарис", "Jarvis"] {
            assert!(
                matches_wake_verification(ok, "Джарвис", "Джарвис"),
                "expected positive match for Джарвис: {ok:?}"
            );
        }
        for bad in [
            "",
            "Иди.",
            "Очень.",
            "Саня.",
            "Я",
            "Нелень.",
            "Он",
            "Бла.",
            "Ай-ай-ай.",
            "Алло.",
            "Мам.",
            "Вау.",
            "Ну неужели?",
            "Понятнее.",
            "Сейчас.",
            "Пойдём с нами",
            "Перед нами стена",
            "Кстати, Юри.",
            "Правда, тиса?",
            "Аля уразве",
            "Руки",
            "Рюкзак",
            "Звук",
            "Цунами",
            "Динамик",
            "Ананас",
            "Я открыл люк в машине на улице",
            "Он купил себе новые брюки вчера вечером",
            "Люблю тебя",
            "Моя рука болит сегодня",
            "Каша",
            "Хорошо",
            "Покажи",
            "Конечно",
            "Бля, как же я жду.",
            "Как-как же?",
            "Как же оказывается",
            "Как ещё",
            "Как уж",
            "Как жить",
            "Какой же",
        ] {
            assert!(
                !matches_wake_verification(bad, "Аянами", "Аянами"),
                "unexpected false match for Аянами: {bad:?}"
            );
            assert!(
                !matches_wake_verification(bad, "Рюк", "Рюк"),
                "unexpected false match for Рюк: {bad:?}"
            );
            assert!(
                !matches_wake_verification(bad, "Какаши", "Какаши"),
                "unexpected false match for Какаши: {bad:?}"
            );
            assert!(
                !matches_wake_verification(bad, "Джарвис", "Джарвис"),
                "unexpected false match for Джарвис: {bad:?}"
            );
        }
    }

    #[test]
    fn stops_and_alice() {
        assert!(is_stop("Джарвис, стоп!"));
        assert!(is_stop_all("стоп"));
        assert!(is_stop("хватит") && !is_stop_all("хватит"));
        assert!(is_stop("закрой чат"));
        assert!(is_stop(&command_for_phrase("Jarvis, stop!", "Джарвис")));
        assert!(is_stop(&command_for_phrase("ГЛаДОС, заткнись уже", "ГЛаДОС")));
        assert!(is_stop("Джарвис, пожалуйста, замолчи"));
        assert!(!is_stop("стоп музыку"));
        assert!(!is_stop("не замолчи, продолжай"));
        assert!(!is_stop("стоп-кран это что"));
        assert_eq!(alice_skill("Джарвис, поставь таймер на 5 минут").as_deref(), Some("поставь таймер на 5 минут"));
        assert_eq!(alice_skill_for("включи музыку", false), None);
        assert!(alice_skill_for("включи музыку", true).is_some());
        assert!(alice_skill("расскажи анекдот").is_none());
        assert_eq!(home_command_local("Джарвис, выключи свет на кухне").as_deref(), Some("выключи свет на кухне"));
        assert!(home_command_local("сделай лампу синей").is_some());
    }

    #[test]
    fn alice_only_gets_the_complete_relative_time() {
        for partial in [
            "Джарвис, разбуди меня через", "разбуди меня через пять",
            "поставь таймер на 5", "напомни через два", "будильник на",
        ] {
            assert_eq!(alice_schedule(partial), AliceSchedule::Pending, "{partial}");
            assert!(alice_skill(partial).is_none(), "{partial}");
        }
        for complete in [
            "разбуди меня через 5 минут", "разбуди меня через полчаса",
            "напомни через пять минут проверить духовку", "поставь таймер на 5 минут",
            "будильник на семь утра", "отмени будильник",
        ] {
            assert_eq!(alice_skill(complete).as_deref(), Some(complete));
        }
    }

    #[test]
    fn incomplete_commands_and_explicit_youtube_do_not_go_to_alice() {
        assert!(clarification("Джарвис, включи на").is_some());
        for text in ["Включи на ютубе трек", "включи трек с YouTube", "поставь на ютубе видео"] {
            assert_eq!(clarification(text), Some(YOUTUBE_QUESTION), "{text}");
            assert!(home_command_local(text).is_none(), "{text}");
            assert!(alice_skill_for(text, true).is_none(), "{text}");
        }
        for text in ["включи на ютубе трек Кукушка", "поставь Queen с YouTube", "включи на ютубе что-нибудь"] {
            assert!(youtube_request(text), "{text}");
            assert!(clarification(text).is_none(), "{text}");
            assert!(home_command_local(text).is_none(), "{text}");
            assert!(alice_skill_for(text, true).is_none(), "{text}");
        }
        assert!(home_command_local("включи на кухне свет").is_some());
        assert!(alice_skill_for("включи музыку", true).is_some());
        assert!(alice_skill_for_ex("включи музыку", true, true).is_none());
        assert!(alice_skill_for_ex("включи ютуб музыку", true, true).is_none());
        assert!(alice_skill_for_ex("включи музыку на яндекс музыке", true, true).is_some());
        assert!(alice_skill_for_ex("включи мою волну", true, true).is_some());
        assert!(alice_skill_for_ex("поставь таймер на 5 минут", true, true).is_some());
        for text in ["Включи плейлист", "Джарвис, поставь мой плейлист"] {
            assert_eq!(clarification(text), Some(PLAYLIST_QUESTION), "{text}");
            assert!(alice_skill_for(text, true).is_none(), "{text}");
            assert!(home_command_local(text).is_none(), "{text}");
        }
        assert!(clarification("Включи плейлист Макробер музыка").is_none());
    }

    #[test]
    fn custom_phrase_is_stripped_only_at_command_boundary() {
        assert_eq!(command_for_phrase("Эй, Привет Орион, выключи свет", "Привет Орион"), "выключи свет");
        assert_eq!(command_for_phrase("Расскажи про Орион", "Орион"), "Расскажи про Орион");
        assert_eq!(command_for_phrase("Стоп, Орион", "Орион"), "стоп");
        assert_eq!(command_for_phrase("Ориончики с Марса", "Орион"), "Ориончики с Марса");
        assert_eq!(command_for_phrase("Чарлис, выключи свет", "Джарвис"), "джарвис выключи свет");
    }

    #[test]
    fn names() {
        assert!(has_name("Чарлис, выключи лампу"));
        assert_eq!(canon_name("Чарлис, выключи лампу"), "джарвис выключи лампу");
        assert!(!has_name("на улице сегодня жарко"));
        assert_eq!(command_after_lost_name("Сейчас отключи свет").as_deref(), Some("джарвис отключи свет"));
        assert_eq!(earcon(true).len(), 1120 + 1440 + 640 + 1600);
    }

    #[test]
    fn parses_profile_switch_without_catching_smart_home() {
        assert_eq!(profile_switch_target("переключи профиль на Рюка").as_deref(), Some("рюка"));
        assert_eq!(profile_switch_target("включи ассистента Аянами").as_deref(), Some("аянами"));
        assert_eq!(profile_switch_target("Джарвис, включи детский профиль").as_deref(), Some("детский"));
        assert_eq!(profile_switch_target("переключи профиль на взрослый").as_deref(), Some("взрослый"));
        assert_eq!(profile_switch_target("смени ассистента на Рюка, пожалуйста").as_deref(), Some("рюка"));
        assert!(profile_switch_target("включи свет").is_none());
        assert!(profile_switch_target("включи детский свет").is_none());
        assert!(profile_switch_target("включи ночной режим").is_none());
        assert!(profile_switch_target("включи музыку").is_none());
    }

    #[test]
    fn addressed_profile_routes_by_name() {
        let profiles = vec![
            ("p1".to_string(), "Аянами".to_string()),
            ("p2".to_string(), "Рюк".to_string()),
        ];
        assert_eq!(
            addressed_profile("Рюк, расскажи про яблоки", &profiles),
            Some(("p2".into(), "расскажи про яблоки".into()))
        );
        assert_eq!(
            addressed_profile("Джарвис, Аянами, поставь таймер на 5 минут", &profiles),
            Some(("p1".into(), "поставь таймер на 5 минут".into()))
        );
        assert_eq!(
            addressed_profile("Эй, Рюк!", &profiles),
            Some(("p2".into(), "".into()))
        );
        assert_eq!(
            addressed_profile("Аянаме включи музыку", &profiles),
            Some(("p1".into(), "включи музыку".into()))
        );
        assert_eq!(
            addressed_profile("Айнами, какая погода?", &profiles),
            Some(("p1".into(), "какая погода?".into()))
        );
        assert_eq!(addressed_profile("какая сегодня погода", &profiles), None);
    }

    #[test]
    fn strips_clipped_wake_tail_and_blocks_music_as_home() {
        assert_eq!(strip_active_wake_prefix("нами Следующий.", "Джарвис", "Аянами"), "Следующий.");
        assert_eq!(strip_active_wake_prefix("янами, погода", "Джарвис", "Аянами"), "погода");
        assert_eq!(strip_active_wake_prefix("Аянами, включи трек Daft Punk", "Джарвис", "Аянами"), "включи трек Daft Punk");
        assert_eq!(strip_active_wake_prefix("Слушай, нами, пауза", "Джарвис", "Аянами"), "пауза");
        assert_eq!(strip_active_wake_prefix("поговори с нами", "Джарвис", "Аянами"), "поговори с нами");
        assert_eq!(strip_active_wake_prefix("нами.", "Джарвис", "Аянами"), "нами.");
        assert!(is_clipped_wake_word("нами.", "Джарвис", "Аянами"));
        assert!(is_clipped_wake_word("янами", "Джарвис", "Аянами"));
        assert!(!is_clipped_wake_word("нами", "Джарвис", "Рюк"));
        assert!(home_command_local("включи песню Белый свет").is_none());
        assert!(home_command_local("включи музыку").is_none());
    }
}
