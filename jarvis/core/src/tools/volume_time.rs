//! Fast local Russian/English parsers for time/date, volume control, and sleep sounds.

use super::{DAYS, MONTHS_GEN};
use crate::fastcmd;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VolumeIntent {
    Get,
    Up(i64),
    Down(i64),
    Set(i64),
}

pub(crate) fn format_time_date_reply(text: &str, now: &jiff::Zoned) -> Option<String> {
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

pub(crate) fn parse_ru_number_0_100(tokens: &[&str]) -> Option<i64> {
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

pub(crate) fn parse_volume_intent(text: &str) -> Option<VolumeIntent> {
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

pub(crate) fn parse_sleep_sound_intent(text: &str) -> Option<&'static str> {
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

