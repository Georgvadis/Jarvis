//! Подсветка через /sys/class/leds: светодиоды с цветом в имени («micro:red:ring1») группируются по цвету.
//! Перед своим режимом запоминаем, что горело у Алисы, и потом возвращаем как было.
//!
//! Кольцо живое: «слушаю» — белый свет загорается сразу и дышит; «думаю» — бирюзовый огонёк бежит
//! по кругу; «говорю» — фиолетовый свет вспыхивает в такт голосу.

use crate::settings::LedSettings;
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    f64::consts::PI,
    fs::OpenOptions,
    io::Write,
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Mode {
    #[default]
    Off,
    Listening,
    Thinking,
    Speaking,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Off => "",
            Mode::Listening => "listening",
            Mode::Thinking => "thinking",
            Mode::Speaking => "speaking",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum FaceEmotion {
    #[default]
    Neutral,
    Happy,
    Excited,
    Sarcastic,
    Sad,
    Angry,
    Whisper,
    Calm,
    Curious,
    Wink,
}

impl FaceEmotion {
    /// Преобразует строковый тег эмоции в состояние лица переднего дисплея.
    pub fn from_tag(tag: &str) -> Option<Self> {
        match tag.trim().to_lowercase().as_str() {
            "happy" | "laugh" | "joy" | "smile" | "радостно" | "радость" | "весело" | "улыбка" => Some(Self::Happy),
            "excited" | "surprised" | "wow" | "shocked" | "восторг" | "азарт" | "бодро" | "удивленно" | "удивлённо" | "удивление" => Some(Self::Excited),
            "sarcastic" | "smirk" | "playful" | "ironic" | "сарказм" | "ирония" => Some(Self::Sarcastic),
            "wink" | "winking" | "подмигивание" | "подмигивая" => Some(Self::Wink),
            "sad" | "sigh" | "sorry" | "upset" | "грустно" | "грусть" | "печально" | "обиженно" => Some(Self::Sad),
            "angry" | "serious" | "strict" | "frown" | "frowning" | "злость" | "сердито" | "строго" | "хмуро" | "нахмурившись" => Some(Self::Angry),
            "whisper" | "whispers" | "sleepy" | "шёпот" | "шепот" | "тихо" => Some(Self::Whisper),
            "calm" | "warm" | "soft" | "спокойно" => Some(Self::Calm),
            "curious" | "question" | "thinking" | "любопытно" | "задумчиво" => Some(Self::Curious),
            "neutral" => Some(Self::Neutral),
            _ => None,
        }
    }

    /// Определяет уместную мимику по смыслу и пунктуации фразы, если явный тег эмоции не задан.
    pub fn infer(text: &str, whisper: bool) -> Self {
        if whisper {
            return Self::Whisper;
        }
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Self::Neutral;
        }
        let low = trimmed.to_lowercase().replace('ё', "е");
        let has_bang = trimmed.ends_with('!');
        if ["подмиг", "моргну одн"].iter().any(|k| low.contains(k)) {
            return Self::Wink;
        }
        if [
            "хмур",
            "нахмур",
            "сердит",
            "сержус",
            "злюс",
            "разозл",
            "грозн",
            "суров",
            "строгий взгляд",
        ]
        .iter()
        .any(|k| low.contains(k))
        {
            return Self::Angry;
        }
        if trimmed.contains("!!")
            || trimmed.contains("?!")
            || ["удивл", "распахн", "широко открыт"].iter().any(|k| low.contains(k))
            || (has_bang
                && ["вау", "ого", "ура", "круто", "супер", "невероят", "потрясающ", "обалд", "класс"]
                    .iter()
                    .any(|k| low.contains(k)))
        {
            return Self::Excited;
        }
        if [
            "улыбаюс",
            "улыбнул",
            "вот улыбк",
            "ха-ха",
            "хе-хе",
            "ахах",
            "шутк",
            "смешн",
        ]
        .iter()
        .any(|k| low.contains(k))
        {
            return Self::Happy;
        }
        if [
            "к сожалению",
            "увы",
            "мне жаль",
            "очень жаль",
            "извини",
            "прости",
            "грустн",
            "грущ",
            "печальн",
            "расстро",
            "обидел",
            "не удалось",
            "не получилось",
        ]
        .iter()
        .any(|k| low.contains(k))
        {
            return Self::Sad;
        }
        if [
            "ну-ну",
            "конечно-конечно",
            "ага, сейчас",
            "скучно",
            "люди так интересн",
            "яблок",
            "хех",
            "иронич",
            "хитр",
            "прищур",
            "скептич",
            "усмех",
            "ехидн",
        ]
        .iter()
        .any(|k| low.contains(k))
        {
            return Self::Sarcastic;
        }
        if ["шепотом", "спокойной ночи", "сладких снов", "баю-бай"]
            .iter()
            .any(|k| low.contains(k))
        {
            return Self::Whisper;
        }
        if trimmed.ends_with('?') {
            return Self::Curious;
        }
        if has_bang
            || [
                "отлично",
                "с удовольствием",
                "рад ",
                "рада ",
                "доброе утро",
                "привет",
                "пожалуйста",
                "готово",
                "сделано",
            ]
            .iter()
            .any(|k| low.contains(k))
        {
            return Self::Happy;
        }
        if trimmed.contains('…') || trimmed.contains("...") {
            return Self::Calm;
        }
        Self::Neutral
    }
}

struct Chan {
    path: PathBuf,
    color: String, // red | green | blue | white; у часов — имя сегмента
    color_idx: usize,
    max: i64,
    group: usize,
    last: i64,
    cur: f64,
    clock_idle: i64,
    file: Option<std::fs::File>,
    trig: String, // штатный триггер ядра (Лайт 2: led_ring_fb), пока кольцом управляет Джарвис — «none»
}

impl Chan {
    fn open_sysfs(path: &Path) -> Option<std::fs::File> {
        if path.starts_with("/sys/") {
            OpenOptions::new().read(true).write(true).open(path).ok()
        } else {
            None
        }
    }

    fn read_val(&self) -> i64 {
        if let Some(ref f) = self.file {
            let mut buf = [0u8; 24];
            if let Ok(n) = f.read_at(&mut buf, 0)
                && let Ok(s) = std::str::from_utf8(&buf[..n])
                && let Ok(v) = s.trim().parse::<i64>()
            {
                return v;
            }
        }
        read_int(&self.path)
    }

    fn write_val(&mut self, v: i64) {
        let mut buf = [0u8; 24];
        let mut cur = std::io::Cursor::new(&mut buf[..]);
        if write!(cur, "{v}").is_ok() {
            let len = cur.position() as usize;
            if let Some(ref f) = self.file
                && f.write_at(&buf[..len], 0).is_ok()
            {
                return;
            }
            let _ = std::fs::write(&self.path, &buf[..len]);
        }
    }
}

type Rgbw = [f64; 4];

#[derive(Clone, Copy)]
struct Palette {
    listening: Rgbw,
    thinking: Rgbw,
    speaking: Rgbw,
}

impl Palette {
    fn get(&self, m: Mode) -> Rgbw {
        match m {
            Mode::Listening => self.listening,
            Mode::Thinking => self.thinking,
            Mode::Speaking => self.speaking,
            Mode::Off => [0.0; 4],
        }
    }

    fn set(&mut self, m: Mode, c: Rgbw) {
        match m {
            Mode::Listening => self.listening = c,
            Mode::Thinking => self.thinking = c,
            Mode::Speaking => self.speaking = c,
            Mode::Off => {}
        }
    }
}

fn color_idx(name: &str) -> usize {
    match name {
        "red" => 0,
        "green" => 1,
        "blue" => 2,
        _ => 3,
    }
}

struct St {
    palette: Palette,
    bright_pct: i64,
    clock_k: f64,
    emotion: FaceEmotion,
    cues: VecDeque<(Instant, FaceEmotion, Option<Rgbw>)>,
    clock_shielded: bool,
    off: bool,
    stopped: bool,
    chans: Vec<Chan>,
    clock: Vec<Chan>, // сегменты LED-часов (Лайт 2 / Мини 3): у них своя анимация
    saved: HashMap<PathBuf, i64>,
    mode: Mode,
    until: Option<Instant>,
    groups: usize,
    since: Instant,
    wake_at: Instant,
    level: f64,
    target: f64,
    mouth: f64,
    hear: f64,
    hear_t: f64,
    frames: u64,
    lvl_at: Instant,
    phase: Mode,
    clock_override: bool,
    own_clock_active: bool,
    clock_flash: Option<([u8; 4], bool, f64, Instant)>,
}

struct Inner {
    st: Mutex<St>,
    wake: Condvar,
    source: Box<dyn Fn() -> LedSettings + Send + Sync>,
}

pub struct Leds {
    inner: Arc<Inner>,
    clock_flash_gen: AtomicU64,
}

impl Drop for Leds {
    fn drop(&mut self) {
        let mut st = self.inner.st.lock().unwrap();
        st.stopped = true;
        st.sync_clock_shield();
        self.inner.wake.notify_all();
    }
}

fn unmount_path_quiet(path: &Path) {
    if !path.starts_with("/sys/") {
        return;
    }
    if let Ok(c_path) = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()) {
        for _ in 0..4 {
            let rc = unsafe { libc::umount2(c_path.as_ptr(), libc::MNT_DETACH) };
            if rc != 0 {
                break;
            }
        }
    }
}

#[cfg_attr(not(test), allow(dead_code))]
fn default_palette() -> Palette {
    Palette {
        listening: [0.43, 0.43, 0.43, 0.43],
        thinking: [0.0, 0.43, 0.6, 0.2],
        speaking: [0.2, 0.1, 0.55, 0.3],
    }
}

fn parse_hex(s: &str) -> (f64, f64, f64) {
    let s = s.trim().trim_start_matches('#');
    match u32::from_str_radix(s, 16) {
        Ok(v) if s.len() == 6 => ((v >> 16 & 255) as f64 / 255.0, (v >> 8 & 255) as f64 / 255.0, (v & 255) as f64 / 255.0),
        _ => (1.0, 1.0, 1.0),
    }
}

fn color_rgbw(hex: &str, bright: i64) -> Rgbw {
    let k = bright.clamp(0, 100) as f64 / 100.0;
    let (r, g, b) = parse_hex(hex);
    [r * k, g * k, b * k, r.min(g).min(b) * k]
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn color(hex: &str, bright: i64) -> HashMap<&'static str, f64> {
    let [r, g, b, w] = color_rgbw(hex, bright);
    HashMap::from([("red", r), ("green", g), ("blue", b), ("white", w)])
}

fn palette_of(s: &LedSettings) -> Palette {
    Palette {
        listening: color_rgbw(&s.listening, s.brightness),
        thinking: color_rgbw(&s.thinking, s.brightness),
        speaking: color_rgbw(&s.speaking, s.brightness),
    }
}

fn read_int(p: &Path) -> i64 {
    std::fs::read_to_string(p).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(-1)
}

fn current_trigger(raw: &str) -> &str {
    raw.split_whitespace().find(|f| f.starts_with('[') && f.ends_with(']')).map(|f| f.trim_matches(['[', ']'])).unwrap_or("")
}

impl St {
    fn available(&self) -> bool {
        !self.chans.is_empty() || !self.clock.is_empty()
    }

    /// Перекрывает sysfs-пути сегментов табло заглушкой `/tmp/jarvisd/clock_sink` через `MS_BIND`,
    /// пока передним экраном управляет Джарвис (собственные часы или лицо), сохраняя живыми уже открытые
    /// реальные fd в `Chan.file`: записи от `maind` («стоп» / `idle.scled`) уходят в RAM-заглушку без мерцания на I2C.
    fn sync_clock_shield(&mut self) {
        let want = !self.stopped && (self.own_clock_active || self.mode != Mode::Off || self.clock_override);
        if self.clock.is_empty() || !self.clock.iter().all(|c| c.path.starts_with("/sys/") && c.file.is_some()) {
            return;
        }
        if want && !self.clock_shielded {
            let dir = Path::new("/tmp/jarvisd");
            let sink = dir.join("clock_sink");
            if std::fs::create_dir_all(dir).is_ok()
                && std::fs::write(&sink, "0\n").is_ok()
                && let Ok(src_c) = std::ffi::CString::new(sink.as_os_str().as_encoded_bytes())
            {
                let mut mounted_any = false;
                for c in &self.clock {
                    unmount_path_quiet(&c.path);
                    if let Ok(dst_c) = std::ffi::CString::new(c.path.as_os_str().as_encoded_bytes()) {
                        let rc = unsafe {
                            libc::mount(
                                src_c.as_ptr(),
                                dst_c.as_ptr(),
                                std::ptr::null(),
                                libc::MS_BIND,
                                std::ptr::null(),
                            )
                        };
                        if rc == 0 {
                            mounted_any = true;
                        }
                    }
                }
                self.clock_shielded = mounted_any;
            }
        } else if !want && self.clock_shielded {
            for c in &self.clock {
                unmount_path_quiet(&c.path);
            }
            self.clock_shielded = false;
        }
    }

    fn take_triggers(&mut self) {
        for c in &mut self.chans {
            let tp = c.path.with_file_name("trigger");
            if let Ok(b) = std::fs::read_to_string(&tp) {
                let t = current_trigger(&b);
                if !t.is_empty() && t != "none" {
                    c.trig = t.into();
                    let _ = std::fs::write(&tp, "none");
                }
            }
        }
    }

    fn restore_triggers(&mut self) {
        for c in &mut self.chans {
            if !c.trig.is_empty() {
                let _ = std::fs::write(c.path.with_file_name("trigger"), &c.trig);
                c.trig.clear();
            }
        }
    }

    fn shape_at(mode: Mode, groups: usize, lvl_elapsed: Duration, level: f64, group: usize, t: f64) -> f64 {
        match mode {
            Mode::Listening => 0.75 + 0.25 * (2.0 * PI * t / 2.8).cos(),
            Mode::Thinking => {
                let n = groups.max(1) as f64;
                let c = (2.0 * PI * (t * 1.2 - group as f64 / n)).cos();
                0.15 + 0.85 * c.max(0.0).powi(2)
            }
            Mode::Speaking => {
                if lvl_elapsed > Duration::from_millis(400) {
                    0.2 + 0.8 * (2.0 * PI * t * 1.7).sin().max(0.0).powi(3)
                } else {
                    0.3 + 0.7 * level
                }
            }
            Mode::Off => 0.0,
        }
    }

    fn blink_closed(mode: Mode, t: f64) -> f64 {
        // Органичный цикл моргания: обычное моргание и двойное моргание каждые 3 цикла.
        let period = if mode == Mode::Speaking { 4.1 } else { 3.6 };
        let cycle = (t / period).floor() as u64;
        let phase = t % period;
        let single_end = period - 0.14;
        if phase > single_end {
            let p = ((phase - single_end) / 0.14).clamp(0.0, 1.0);
            (PI * p).sin()
        } else if cycle % 3 == 2 && phase > 1.25 && phase < 1.38 {
            let p = ((phase - 1.25) / 0.13).clamp(0.0, 1.0);
            (PI * p).sin()
        } else {
            0.0
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn clock_shape_at(
        mode: Mode,
        emotion: FaceEmotion,
        mouth: f64,
        hear: f64,
        seg: &str,
        t: f64,
        wake_elapsed: f64,
    ) -> f64 {
        let blink = Self::blink_closed(mode, t);
        let blinking = blink > 0.45;
        let wake_open = (wake_elapsed / 0.16).clamp(0.0, 1.0);

        if seg == "dh" || seg == "dl" || seg == "degree" {
            return 0.0;
        }
        if seg == "dm" {
            return match mode {
                Mode::Listening => {
                    let boost = (hear / 0.35).min(1.0);
                    if boost > 0.22 { ((boost - 0.22) / 0.78) * 0.65 } else { 0.0 }
                }
                Mode::Thinking => 0.20 + 0.72 * (0.5 + 0.5 * (2.0 * PI * t * 1.15).sin()),
                Mode::Speaking | Mode::Off => 0.0,
            };
        }

        let b = seg.as_bytes();
        // 4-разрядный 7-сегментный дисплей (Лайт 2 / Мини 3): чистые два глаза на крайних позициях 0 и 3;
        // средние разряды 1 и 2 остаются погашенными, чтобы не сливать силуэт глазок со случайными чёрточками.
        if b.len() != 2 || !(b'a'..=b'g').contains(&b[0]) || !(b'0'..=b'3').contains(&b[1]) {
            return 0.0;
        }
        let s = b[0];
        let pos = b[1] - b'0';
        if pos != 0 && pos != 3 {
            return 0.0;
        }

        let eye_val = |raw: f64| -> f64 {
            if matches!(s, b'a' | b'b' | b'f' | b'c' | b'd' | b'e') {
                raw * wake_open
            } else {
                raw
            }
        };

        match mode {
            Mode::Listening => {
                if emotion == FaceEmotion::Whisper {
                    return if s == b'g' { 0.65 } else { 0.0 };
                }
                let hear_lift = 0.12 * (hear / 0.35).min(1.0);
                let breath = 0.78 + 0.14 * (2.0 * PI * t * 0.45).sin() + hear_lift;
                // Едва заметный «взгляд в сторону» раз в ~7.5 с, пока пользователь молчит
                let glance_t = t % 7.5;
                let glance = if hear < 0.05 && glance_t > 5.8 && glance_t < 6.3 {
                    if glance_t < 6.05 { -0.22 } else { 0.22 }
                } else {
                    0.0
                };
                if blinking {
                    if s == b'g' { 0.86 } else { 0.0 }
                } else if matches!(s, b'a' | b'b' | b'f' | b'g') {
                    let shift = match s {
                        b'b' if glance < 0.0 => glance,
                        b'f' if glance > 0.0 => -glance,
                        _ => 0.0,
                    };
                    eye_val((breath + shift).clamp(0.45, 0.98))
                } else {
                    0.0
                }
            }
            Mode::Thinking => {
                // Взгляд слегка перекатывается между левым и правым глазом в такт центральной точке
                let sway = 0.14 * (2.0 * PI * t * 0.95).sin();
                let eye_bright = if pos == 0 { 0.76 - sway } else { 0.76 + sway };
                if blinking {
                    if s == b'g' { 0.78 } else { 0.0 }
                } else if matches!(s, b'a' | b'b' | b'f' | b'g') {
                    eye_val(eye_bright)
                } else {
                    0.0
                }
            }
            Mode::Speaking => {
                let open = (mouth * 1.75).clamp(0.0, 1.0);
                let voice = 0.86 + 0.14 * open;
                if blinking
                    && !matches!(
                        emotion,
                        FaceEmotion::Happy
                            | FaceEmotion::Angry
                            | FaceEmotion::Sad
                            | FaceEmotion::Sarcastic
                            | FaceEmotion::Whisper
                            | FaceEmotion::Wink
                    )
                {
                    return if s == b'g' { 0.85 } else { 0.0 };
                }
                let raw = match emotion {
                    FaceEmotion::Happy => {
                        // Весёлые дуги (^ ^): только верхняя арка a, b, f без нижней перекладины g
                        if matches!(s, b'a' | b'b' | b'f') { voice } else { 0.0 }
                    }
                    FaceEmotion::Excited => {
                        // Широкие удивлённо-радостные глаза (O O)
                        if matches!(s, b'a' | b'b' | b'c' | b'd' | b'e' | b'f') { voice } else { 0.0 }
                    }
                    FaceEmotion::Sarcastic => {
                        // Хитрый прищур (-  ▢): левый глаз прищурен, правый открыт
                        if pos == 0 {
                            if s == b'g' { 0.92 } else { 0.0 }
                        } else if matches!(s, b'a' | b'b' | b'f' | b'g') {
                            voice
                        } else {
                            0.0
                        }
                    }
                    FaceEmotion::Wink => {
                        // Анимированное подмигивание (▢  -) с коротким открытием правого глаза
                        let wink_closed = (t % 2.2) < 1.85;
                        if pos == 3 {
                            if wink_closed {
                                if s == b'g' { 0.92 } else { 0.0 }
                            } else if matches!(s, b'a' | b'b' | b'f' | b'g') {
                                voice
                            } else {
                                0.0
                            }
                        } else if matches!(s, b'a' | b'b' | b'f' | b'g') {
                            voice
                        } else {
                            0.0
                        }
                    }
                    FaceEmotion::Sad => {
                        // Грустно опущенные внешние уголки (|_  _|)
                        if pos == 0 {
                            if matches!(s, b'f' | b'g') { 0.86 + 0.12 * open } else { 0.0 }
                        } else if matches!(s, b'b' | b'g') {
                            0.86 + 0.12 * open
                        } else {
                            0.0
                        }
                    }
                    FaceEmotion::Angry => {
                        // Нахмуренный сердитый взгляд (_|  |_) как в штатных эмоциях Лайт 2
                        if pos == 0 {
                            if matches!(s, b'b' | b'g') { 0.90 + 0.10 * open } else { 0.0 }
                        } else if matches!(s, b'f' | b'g') {
                            0.90 + 0.10 * open
                        } else {
                            0.0
                        }
                    }
                    FaceEmotion::Curious => {
                        // Любопытный асимметричный взгляд (▢  O)
                        if pos == 0 {
                            if matches!(s, b'a' | b'b' | b'f' | b'g') { 0.84 + 0.12 * open } else { 0.0 }
                        } else if matches!(s, b'a' | b'b' | b'c' | b'd' | b'e' | b'f') {
                            voice
                        } else {
                            0.0
                        }
                    }
                    FaceEmotion::Whisper => {
                        // Прикрытые сонные веки (-  -)
                        if s == b'g' { 0.62 + 0.14 * open } else { 0.0 }
                    }
                    FaceEmotion::Calm => {
                        let breath = 0.74 + 0.10 * (2.0 * PI * t * 0.4).sin() + 0.12 * open;
                        if matches!(s, b'a' | b'b' | b'f' | b'g') {
                            breath.clamp(0.45, 0.98)
                        } else {
                            0.0
                        }
                    }
                    FaceEmotion::Neutral => {
                        if matches!(s, b'a' | b'b' | b'f' | b'g') { 0.84 + 0.14 * open } else { 0.0 }
                    }
                };
                eye_val(raw)
            }
            Mode::Off => 0.0,
        }
    }

    fn frame(&mut self) {
        if self.mode == Mode::Off {
            return;
        }
        let now = Instant::now();
        while let Some(&(at, _, _)) = self.cues.front() {
            if now < at {
                break;
            }
            if let Some((_, emo, col)) = self.cues.pop_front() {
                self.emotion = emo;
                if let Some(rgbw) = col {
                    self.palette.set(Mode::Speaking, rgbw);
                }
            }
        }
        self.level = self.level * 0.58 + self.target * 0.42;
        self.target *= 0.48;
        // Дополнительное сглаживание для рта на табло — убирает резкое мерцание
        self.mouth = self.mouth * 0.74 + self.level * 0.26;
        self.hear = self.hear * 0.72 + self.hear_t * 0.28;
        self.hear_t *= 0.58;
        let t = self.since.elapsed().as_secs_f64();
        let wake_elapsed = self.wake_at.elapsed().as_secs_f64();
        let pal = self.palette.get(self.mode);
        let (mode, emotion, level, mouth, hear, groups, lvl_elapsed) = (
            self.mode,
            self.emotion,
            self.level,
            self.mouth,
            self.hear,
            self.groups,
            self.lvl_at.elapsed(),
        );
        if !self.clock.is_empty() {
            self.frames += 1;
            let active_flash = match self.clock_flash {
                Some((masks, degree, ratio, until)) if now < until => Some((masks, degree, ratio)),
                Some(_) => {
                    self.clock_flash = None;
                    for c in self.clock.iter_mut() {
                        c.last = -1;
                    }
                    None
                }
                None => None,
            };
            if let Some((masks, degree, ratio)) = active_flash {
                let need_refresh = self.clock.iter().any(|c| c.last < 0)
                    || self
                        .clock
                        .iter()
                        .find(|c| c.last > 10)
                        .is_some_and(|c| c.read_val() != c.last);
                if need_refresh {
                    apply_clock_masks(&mut self.clock, masks, false, degree, ratio);
                }
            } else {
                // Стабильная яркость белого фронтального табло не зависит от смены оттенка верхнего RGB-кольца
                let target_k = ((self.bright_pct.clamp(5, 100) as f64 / 100.0) * 1.35).clamp(0.28, 1.0)
                    * if emotion == FaceEmotion::Whisper { 0.75 } else { 1.0 };
                if self.clock_k <= 0.01 {
                    self.clock_k = target_k;
                } else {
                    self.clock_k += (target_k - self.clock_k) * 0.25;
                }
                let k = self.clock_k;

                // Точный детектор перезаписи от maind (idle.scled / alice_*.scled / штатные часы) без слепых перезаписей:
                // когда активен bind-shield, probe почти всегда стабилен, а при снятом щите страхует от промаргивания.
                let lit_overwrote = self
                    .clock
                    .iter()
                    .find(|c| c.last > 10)
                    .is_some_and(|c| c.read_val() != c.last);
                let sym_overwrote = self
                    .clock
                    .iter()
                    .filter(|c| c.last >= 0 && (c.color == "dh" || c.color == "degree"))
                    .any(|c| c.read_val() != c.last);
                let maind_overwrote = lit_overwrote || sym_overwrote;

                for c in self.clock.iter_mut() {
                    if maind_overwrote {
                        c.last = -1;
                    }
                    let s = Self::clock_shape_at(mode, emotion, mouth, hear, &c.color, t, wake_elapsed);
                    let alpha = if s > c.cur { 0.52 } else { 0.36 };
                    c.cur += (s - c.cur) * alpha;
                    if s == 0.0 && c.cur < 0.008 {
                        c.cur = 0.0;
                    }
                    let v = (k * c.cur * c.max as f64).round() as i64;
                    if c.last < 0 || (v == 0) != (c.last == 0) || (v != c.last && ((v - c.last).abs() >= 2 || maind_overwrote)) {
                        c.write_val(v);
                        c.last = v;
                    }
                }
            }
        }
        for c in self.chans.iter_mut() {
            let s = Self::shape_at(mode, groups, lvl_elapsed, level, c.group, t);
            let v = (pal[c.color_idx] * s * c.max as f64) as i64;
            if v != c.last {
                c.write_val(v);
                c.last = v;
            }
        }
    }
}

impl Leds {
    pub fn new(source: Box<dyn Fn() -> LedSettings + Send + Sync>) -> Arc<Leds> {
        let mut chans = vec![];
        let mut clock = vec![];
        let mut groups: BTreeMap<String, usize> = BTreeMap::new();
        let mut entries: Vec<PathBuf> = std::fs::read_dir("/sys/class/leds").map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
        entries.sort();
        for e in entries {
            let name = e.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            let Some(color) = ["red", "green", "blue", "white"].iter().rev().find(|c| name.contains(*c)) else { continue };
            if name.contains("mute") {
                continue;
            }
            let mut max = read_int(&e.join("max_brightness"));
            if max <= 0 {
                max = 255;
            }
            let bp = e.join("brightness");
            if let Some(i) = name.rfind("clock") {
                // Снимаем возможную старую bind-заглушку до открытия реального inode sysfs-драйвера
                unmount_path_quiet(&bp);
                let file = Chan::open_sysfs(&bp);
                clock.push(Chan {
                    path: bp,
                    color: name[i + 5..].into(),
                    color_idx: 3,
                    max,
                    group: 0,
                    last: -1,
                    cur: 0.0,
                    clock_idle: -1,
                    file,
                    trig: String::new(),
                });
                continue;
            }
            let file = Chan::open_sysfs(&bp);
            let key = name.replacen(color, "", 1);
            let n = groups.len();
            let group = *groups.entry(key).or_insert(n);
            chans.push(Chan {
                path: bp,
                color: color.to_string(),
                color_idx: color_idx(color),
                max,
                group,
                last: -1,
                cur: 0.0,
                clock_idle: -1,
                file,
                trig: String::new(),
            });
        }
        let now = Instant::now();
        let init = (source)();
        let inner = Arc::new(Inner {
            st: Mutex::new(St {
                palette: palette_of(&init),
                bright_pct: init.brightness,
                clock_k: 0.0,
                emotion: FaceEmotion::Neutral,
                cues: VecDeque::new(),
                clock_shielded: false,
                off: !init.enabled,
                stopped: false,
                chans,
                clock,
                saved: HashMap::new(),
                mode: Mode::Off,
                until: None,
                groups: groups.len(),
                since: now,
                wake_at: now,
                level: 0.0,
                target: 0.0,
                mouth: 0.0,
                hear: 0.0,
                hear_t: 0.0,
                frames: 0,
                lvl_at: now,
                phase: Mode::Off,
                clock_override: false,
                own_clock_active: false,
                clock_flash: None,
            }),
            wake: Condvar::new(),
            source,
        });
        let l = Arc::new(Leds {
            inner: inner.clone(),
            clock_flash_gen: AtomicU64::new(0),
        });
        if inner.st.lock().unwrap().available() {
            std::thread::Builder::new()
                .name("leds".into())
                .stack_size(128 * 1024)
                .spawn(move || {
                    let mut st = inner.st.lock().unwrap();
                    loop {
                        if st.stopped {
                            break;
                        }
                        if st.mode == Mode::Off {
                            st = inner.wake.wait(st).unwrap();
                            continue;
                        }
                        st.frame();
                        if st.until.is_some_and(|u| Instant::now() > u) {
                            drop(st);
                            inner.set_inner(Mode::Off, false);
                            st = inner.st.lock().unwrap();
                            continue;
                        }
                        let (guard, _) = inner.wake.wait_timeout(st, Duration::from_millis(30)).unwrap();
                        st = guard;
                    }
                })
                .ok();
        }
        l
    }

    pub fn available(&self) -> bool {
        self.inner.st.lock().unwrap().available()
    }

    /// Громкость голоса в микрофоне (0..1), пока Джарвис слушает — линия на часах Мини 3.
    pub fn hear(&self, v: f64) {
        let mut st = self.inner.st.lock().unwrap();
        if !st.clock.is_empty() {
            st.hear_t = st.hear_t.max(v.min(1.0));
        }
    }

    /// Громкость голоса Джарвиса прямо сейчас (0..1): кольцо вспыхивает в такт.
    pub fn level(&self, v: f64) {
        let mut st = self.inner.st.lock().unwrap();
        st.target = st.target.max(v.min(1.0));
        st.lvl_at = Instant::now();
    }

    /// Текущая сглаженная огибающая речи (0..1) для синхронного липсинка 3D-аватара по SSE.
    pub fn mouth_level(&self) -> f32 {
        let st = self.inner.st.lock().unwrap();
        if st.mode == Mode::Speaking {
            (st.mouth as f32).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// Имя текущей эмоции LED-глазок для синхронизации с 3D-аватаром.
    pub fn emotion_name(&self) -> &'static str {
        let st = self.inner.st.lock().unwrap();
        match st.emotion {
            FaceEmotion::Neutral => "neutral",
            FaceEmotion::Happy => "happy",
            FaceEmotion::Wink => "wink",
            FaceEmotion::Sarcastic => "sarcastic",
            FaceEmotion::Excited => "excited",
            FaceEmotion::Curious => "curious",
            FaceEmotion::Sad => "sad",
            FaceEmotion::Angry => "angry",
            FaceEmotion::Whisper => "whisper",
            FaceEmotion::Calm => "calm",
        }
    }

    /// Задать текущую эмоцию лица на фронтальном дисплее (не сбрасывая фазу анимации).
    pub fn set_emotion(&self, emotion: FaceEmotion) {
        let mut st = self.inner.st.lock().unwrap();
        if st.emotion != emotion {
            st.emotion = emotion;
            if st.mode != Mode::Off {
                self.inner.wake.notify_one();
            }
            drop(st);
            crate::event_bus::wake();
        }
    }

    /// Запланировать смену эмоции лица и цвета кольца точно к моменту воспроизведения предложения `at`.
    pub fn cue_emotion(self: &Arc<Self>, at: Instant, emotion: FaceEmotion, hex: Option<&str>) {
        let s = (self.inner.source)();
        if !s.enabled {
            return;
        }
        let mut st = self.inner.st.lock().unwrap();
        if st.off || !st.available() {
            return;
        }
        st.bright_pct = s.brightness;
        let col = hex.map(|h| color_rgbw(h, s.brightness));
        if at <= Instant::now() + Duration::from_millis(20) {
            st.emotion = emotion;
            if let Some(rgbw) = col {
                st.palette.set(Mode::Speaking, rgbw);
            }
        } else {
            let pos = st.cues.iter().position(|(t, _, _)| *t > at).unwrap_or(st.cues.len());
            st.cues.insert(pos, (at, emotion, col));
        }
        if st.mode != Mode::Off {
            self.inner.wake.notify_one();
        }
    }

    /// Сбросить отложенные смены эмоций (при перебивании или новом ответе).
    pub fn clear_cues(&self) {
        self.inner.st.lock().unwrap().cues.clear();
    }

    /// Цвета и яркость из настроек.
    pub fn configure(&self, s: &LedSettings) {
        {
            let mut st = self.inner.st.lock().unwrap();
            st.palette = palette_of(s);
            st.bright_pct = s.brightness;
            st.off = !s.enabled;
        }
        if !s.enabled {
            self.set(Mode::Off);
        }
    }

    /// Показать цвет на dur (примерка цвета в настройках). Работает и при выключенной подсветке.
    pub fn show(self: &Arc<Self>, mode: Mode, hex: &str, bright: i64, dur: Duration) {
        let same = {
            let mut st = self.inner.st.lock().unwrap();
            st.palette.set(mode, color_rgbw(hex, bright));
            st.bright_pct = bright;
            let same = st.mode == mode;
            if same {
                st.frame();
            }
            same
        };
        if !same {
            self.inner.set_inner(mode, true);
        }
        {
            let mut st = self.inner.st.lock().unwrap();
            if st.mode == mode {
                st.until = Some(Instant::now() + dur);
                self.inner.wake.notify_one();
            }
        }
    }

    /// Временная смена оттенка текущего режима (например, для эмоций в речи): уважает выключенную подсветку
    /// и ночную яркость и не обрывает свечение коротким таймером `until` посреди длинного ответа.
    #[allow(dead_code)]
    pub fn set_temp_color(self: &Arc<Self>, mode: Mode, hex: &str) {
        let s = (self.inner.source)();
        if !s.enabled {
            return;
        }
        let mut st = self.inner.st.lock().unwrap();
        if st.off || !st.available() {
            return;
        }
        st.palette.set(mode, color_rgbw(hex, s.brightness));
        st.bright_pct = s.brightness;
        if st.mode == mode {
            self.inner.wake.notify_one();
        }
    }

    /// Что делает Джарвис (даже если подсветки нет) — для панели.
    pub fn phase(&self) -> Mode {
        self.inner.st.lock().unwrap().phase
    }

    pub fn set(&self, mode: Mode) {
        self.inner.set_inner(mode, false);
        crate::event_bus::wake();
    }

    /// Отобразить 4 цифры MM:SS на переднем 7-сегментном дисплее (например, для таймера Фокус/Помодоро).
    /// При `None` дисплей возвращается под управление штатных часов.
    pub fn set_clock_digits(&self, digits: Option<[u8; 4]>, colon: bool) {
        const MASK: [u8; 10] = [
            0b0111111, // 0: a b c d e f
            0b0000110, // 1: b c
            0b1011011, // 2: a b d e g
            0b1001111, // 3: a b c d g
            0b1100110, // 4: b c f g
            0b1101101, // 5: a c d f g
            0b1111101, // 6: a c d e f g
            0b0000111, // 7: a b c
            0b1111111, // 8: all
            0b1101111, // 9: a b c d f g
        ];
        let masks = digits.map(|d| [
            MASK[(d[0] % 10) as usize],
            MASK[(d[1] % 10) as usize],
            MASK[(d[2] % 10) as usize],
            MASK[(d[3] % 10) as usize],
        ]);
        self.write_clock_masks(masks, colon, 0.45);
    }

    /// Кратко показать уровень громкости `U 21` / `U  5` / `U100` / `U --` на LED-дисплее на 3.8 сек (включая режим разговора).
    pub fn flash_clock_volume(self: &Arc<Self>, vol: i64, night: bool) {
        const DIGIT: [u8; 10] = [
            0b0111111, 0b0000110, 0b1011011, 0b1001111, 0b1100110,
            0b1101101, 0b1111101, 0b0000111, 0b1111111, 0b1101111,
        ];
        let v = vol.clamp(0, 100) as usize;
        let masks = if v == 0 {
            [0b0111110, 0, 0b1000000, 0b1000000] // U  --
        } else if v >= 100 {
            [0b0111110, DIGIT[1], DIGIT[0], DIGIT[0]] // U100
        } else if v < 10 {
            [0b0111110, 0, 0, DIGIT[v]] // U  5
        } else {
            [0b0111110, 0, DIGIT[v / 10], DIGIT[v % 10]] // U  21
        };
        let bright = if night { 0.18 } else { 0.60 };
        let gen_id = self.clock_flash_gen.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
        let mut flashed = false;
        {
            let mut st = self.inner.st.lock().unwrap();
            if !st.clock.is_empty() {
                st.clock_flash = Some((masks, false, bright, Instant::now() + Duration::from_millis(3800)));
                st.clock_override = true;
                st.sync_clock_shield();
                apply_clock_masks(&mut st.clock, masks, false, false, bright);
                flashed = true;
            }
        }
        if flashed {
            log::info!("табло: громкость {v}/100");
        }
        let me = Arc::clone(self);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(3800));
            let mut st = me.inner.st.lock().unwrap();
            if me.clock_flash_gen.load(Ordering::SeqCst) != gen_id {
                return;
            }
            st.clock_flash = None;
            st.clock_override = false;
            if st.mode == Mode::Off {
                let restore_idle = st.own_clock_active;
                let St { clock, saved, .. } = &mut *st;
                for c in clock.iter_mut() {
                    if restore_idle && c.clock_idle >= 0 {
                        let v = c.clock_idle;
                        c.write_val(v);
                        c.last = v;
                    } else if !restore_idle
                        && let Some(&v) = saved.get(&c.path)
                        && v >= 0
                    {
                        c.write_val(v);
                        c.last = -1;
                    } else {
                        c.last = -1;
                    }
                }
            }
            st.sync_clock_shield();
        });
    }

    /// Кратко показать температуру (`-05°` / ` 18°`) на 7-сегментном табло на 4 сек (с сегментом `degree`).
    pub fn flash_clock_temp(self: &Arc<Self>, temp_c: i32, night: bool) {
        const DIGIT: [u8; 10] = [
            0b0111111, 0b0000110, 0b1011011, 0b1001111, 0b1100110,
            0b1101101, 0b1111101, 0b0000111, 0b1111111, 0b1101111,
        ];
        const MINUS: u8 = 0b1000000;
        const DEG_C: u8 = 0b0111001; // C
        let t = temp_c.clamp(-99, 99);
        let abs = t.unsigned_abs() as usize;
        let masks = if t < 0 {
            if abs >= 10 {
                [MINUS, DIGIT[abs / 10], DIGIT[abs % 10], DEG_C]
            } else {
                [0, MINUS, DIGIT[abs], DEG_C]
            }
        } else if abs >= 10 {
            [0, DIGIT[abs / 10], DIGIT[abs % 10], DEG_C]
        } else {
            [0, 0, DIGIT[abs], DEG_C]
        };
        let bright = if night { 0.16 } else { 0.50 };
        let gen_id = self.clock_flash_gen.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
        let me = Arc::clone(self);
        std::thread::spawn(move || {
            // Если колонка сейчас думает или говорит о погоде — ждём завершения реплики (до 20с),
            // иначе write_clock_masks_ext пропустит отрисовку из-за st.mode != Mode::Off.
            for _ in 0..100 {
                if me.clock_flash_gen.load(Ordering::SeqCst) != gen_id {
                    return;
                }
                if me.inner.st.lock().unwrap().mode == Mode::Off {
                    break;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            if me.clock_flash_gen.load(Ordering::SeqCst) != gen_id {
                return;
            }
            me.write_clock_masks_ext(Some(masks), false, true, bright);
            std::thread::sleep(Duration::from_secs(5));
            if me.clock_flash_gen.load(Ordering::SeqCst) == gen_id {
                me.write_clock_masks(None, false, 0.45);
            }
        });
    }

    /// Запускает фоновый отрисовщик собственных часов на 7-сегментном табло, когда включена
    /// настройка `own_clock` (позволяет отключить штатные часы Алисы и полностью убрать мерцание).
    pub fn start_own_clock(self: &Arc<Self>, store: crate::settings::Store) {
        if self.inner.st.lock().unwrap().clock.is_empty() {
            return;
        }
        let me = Arc::clone(self);
        std::thread::Builder::new()
            .name("own-clock".into())
            .stack_size(128 * 1024)
            .spawn(move || {
                let mut idle_key: Option<(i8, i8, i64)> = None;
                let mut drawn_key: Option<(i8, i8, i64)> = None;
                loop {
                    let enabled = store.with(|s| s.own_clock);
                    let now = store.now();
                    let h = now.hour();
                    let m = now.minute();
                    let ratio = if store.is_night() {
                        let nb = store.with(|s| s.night.bright);
                        (nb as f64 / 100.0).clamp(0.06, 0.35)
                    } else {
                        let lb = store.led_for().brightness;
                        (lb as f64 / 100.0 * 0.55).clamp(0.10, 0.65)
                    };
                    let key = (h, m, (ratio * 100.0).round() as i64);

                    let mut st = me.inner.st.lock().unwrap();
                    if st.stopped {
                        break;
                    }
                    st.own_clock_active = enabled;
                    st.sync_clock_shield();

                    if enabled && (idle_key != Some(key) || st.clock.iter().any(|c| c.clock_idle < 0)) {
                        const DIGIT: [u8; 10] = [
                            0b0111111, 0b0000110, 0b1011011, 0b1001111, 0b1100110,
                            0b1101101, 0b1111101, 0b0000111, 0b1111111, 0b1101111,
                        ];
                        let hu = h.clamp(0, 23) as usize;
                        let mu = m.clamp(0, 59) as usize;
                        let masks = [DIGIT[hu / 10], DIGIT[hu % 10], DIGIT[mu / 10], DIGIT[mu % 10]];
                        for c in st.clock.iter_mut() {
                            let b = c.color.as_bytes();
                            let on = if b.len() == 2 && (b'a'..=b'g').contains(&b[0]) && (b'0'..=b'3').contains(&b[1]) {
                                let pos = (b[1] - b'0') as usize;
                                let bit = (b[0] - b'a') as usize;
                                (masks[pos] >> bit) & 1 == 1
                            } else if c.color == "dh" || c.color == "dl" {
                                true
                            } else {
                                false
                            };
                            c.clock_idle = if on { ((c.max as f64 * ratio).round() as i64).max(1) } else { 0 };
                        }
                        idle_key = Some(key);
                    }

                    if !enabled || st.mode != Mode::Off || st.clock_override {
                        if st.mode == Mode::Off
                            && let Some((masks, degree, ratio, until)) = st.clock_flash
                            && Instant::now() < until
                        {
                            let need_refresh = st.clock.iter().any(|c| c.last < 0)
                                || st
                                    .clock
                                    .iter()
                                    .find(|c| c.last > 10)
                                    .is_some_and(|c| c.read_val() != c.last);
                            if need_refresh {
                                apply_clock_masks(&mut st.clock, masks, false, degree, ratio);
                            }
                        }
                        drawn_key = None;
                        drop(st);
                        std::thread::sleep(Duration::from_millis(150));
                        continue;
                    }

                    // Быстрая проверка на перезапись от maind без лишних I2C-записей на каждом тике
                    let drifted = drawn_key == Some(key) && {
                        let lit = st.clock.iter().find(|c| c.clock_idle > 0);
                        let dh = st.clock.iter().find(|c| c.color == "dh");
                        let deg = st.clock.iter().find(|c| c.color == "degree");
                        [lit, dh, deg]
                            .into_iter()
                            .flatten()
                            .any(|c| c.clock_idle >= 0 && c.read_val() != c.clock_idle)
                    };

                    if drawn_key != Some(key) || drifted {
                        let full_sync = drawn_key != Some(key);
                        for c in st.clock.iter_mut() {
                            let v = c.clock_idle;
                            if v < 0 {
                                continue;
                            }
                            let need_write = if full_sync {
                                c.last != v
                            } else {
                                c.read_val() != v
                            };
                            if need_write {
                                c.write_val(v);
                            }
                            c.last = v;
                        }
                        drawn_key = Some(key);
                    }
                    drop(st);
                    std::thread::sleep(Duration::from_millis(150));
                }
            })
            .ok();
    }

    fn write_clock_masks(&self, masks: Option<[u8; 4]>, colon: bool, brightness_ratio: f64) {
        self.write_clock_masks_ext(masks, colon, false, brightness_ratio);
    }

    fn write_clock_masks_ext(&self, masks: Option<[u8; 4]>, colon: bool, degree: bool, brightness_ratio: f64) {
        let mut st = self.inner.st.lock().unwrap();
        if st.clock.is_empty() {
            return;
        }
        if st.clock_flash.is_some_and(|(_, _, _, until)| Instant::now() < until) {
            return;
        }
        let Some(m) = masks else {
            // Всегда снимаем clock_override (даже если сейчас Mode::Speaking/Listening), чтобы штатные часы не зависали.
            st.clock_override = false;
            let restore_idle = st.mode == Mode::Off && st.own_clock_active;
            let restore_saved = st.mode == Mode::Off && !st.own_clock_active;
            let St { clock, saved, .. } = &mut *st;
            for c in clock.iter_mut() {
                if restore_idle && c.clock_idle >= 0 {
                    let v = c.clock_idle;
                    c.write_val(v);
                    c.last = v;
                } else if restore_saved
                    && let Some(&v) = saved.get(&c.path)
                    && v >= 0
                {
                    c.write_val(v);
                    c.last = -1;
                } else {
                    c.last = -1;
                }
            }
            st.sync_clock_shield();
            return;
        };
        if st.mode != Mode::Off {
            return;
        }
        st.clock_override = true;
        st.sync_clock_shield();
        apply_clock_masks(&mut st.clock, m, colon, degree, brightness_ratio);
    }
}

fn apply_clock_masks(clock: &mut [Chan], m: [u8; 4], colon: bool, degree: bool, brightness_ratio: f64) {
    let ratio = brightness_ratio.clamp(0.05, 1.0);
    for c in clock.iter_mut() {
        let b = c.color.as_bytes();
        let on = if b.len() == 2 && (b'a'..=b'g').contains(&b[0]) && (b'0'..=b'3').contains(&b[1]) {
            let pos = (b[1] - b'0') as usize;
            let bit = (b[0] - b'a') as usize;
            (m[pos] >> bit) & 1 == 1
        } else if c.color == "dh" || c.color == "dl" || c.color == "dm" {
            colon
        } else if c.color == "degree" {
            degree
        } else {
            false
        };
        let v = if on { ((c.max as f64 * ratio).round() as i64).max(1) } else { 0 };
        c.write_val(v);
        c.last = v;
    }
}

impl Inner {
    fn set_inner(&self, mode: Mode, force: bool) {
        let mut st = self.st.lock().unwrap();
        if !force {
            st.phase = mode;
        }
        if st.mode == Mode::Off && mode != Mode::Off && !force {
            let s = (self.source)();
            st.palette = palette_of(&s);
            st.bright_pct = s.brightness;
            st.off = !s.enabled;
        }
        if mode == st.mode || !st.available() || (st.off && mode != Mode::Off && !force) {
            return;
        }
        let was_off = st.mode == Mode::Off;
        if was_off {
            let paths: Vec<PathBuf> = if st.clock_override {
                st.chans.iter().map(|c| c.path.clone()).collect()
            } else {
                st.chans.iter().chain(st.clock.iter()).map(|c| c.path.clone()).collect()
            };
            for p in paths {
                let v = read_int(&p);
                st.saved.insert(p, v);
            }
            st.hear = 0.0;
            st.hear_t = 0.0;
            st.mouth = 0.0;
            st.emotion = FaceEmotion::Neutral;
            st.cues.clear();
            st.clock_k = 0.0;
            let now = Instant::now();
            st.since = now;
            st.wake_at = now;
            for c in st.clock.iter_mut() {
                c.cur = 0.0;
                c.last = -1;
            }
            st.take_triggers();
        } else if st.mode == Mode::Speaking && mode != Mode::Speaking {
            st.emotion = FaceEmotion::Neutral;
            st.cues.clear();
        }
        st.mode = mode;
        st.sync_clock_shield();
        if mode == Mode::Off {
            st.emotion = FaceEmotion::Neutral;
            st.cues.clear();
            {
                let St { chans, saved, .. } = &mut *st;
                for c in chans.iter_mut() {
                    // Для каналов со штатным триггером ядра (ledfb-logo на Мини 3, led_ring_fb на Лайт 2)
                    // чтение brightness до захвата может вернуть 255 — гасим в 0 перед возвратом триггера,
                    // иначе при возврате триггера кольцо может остаться гореть белым.
                    let val = if !c.trig.is_empty() {
                        0
                    } else {
                        saved.get(&c.path).copied().unwrap_or(0).max(0)
                    };
                    c.write_val(val);
                    c.last = -1;
                    c.cur = 0.0;
                }
            }
            let active_flash = st.clock_flash.filter(|&(_, _, _, until)| Instant::now() < until);
            if let Some((masks, degree, ratio, _)) = active_flash {
                st.clock_override = true;
                st.sync_clock_shield();
                apply_clock_masks(&mut st.clock, masks, false, degree, ratio);
            } else if !st.clock_override {
                let St { clock, saved, own_clock_active, .. } = &mut *st;
                for c in clock.iter_mut() {
                    if *own_clock_active && c.clock_idle >= 0 {
                        let v = c.clock_idle;
                        c.write_val(v);
                        c.last = v;
                    } else if !*own_clock_active
                        && let Some(&v) = saved.get(&c.path)
                        && v >= 0
                    {
                        c.write_val(v);
                        c.last = -1;
                    } else {
                        c.last = -1;
                    }
                    c.cur = 0.0;
                }
            }
            st.restore_triggers();
        } else if was_off {
            // При первом выходе из покоя сразу рисуем первый кадр; при переключении активных режимов
            // кадры плавно дорисовывает рабочий поток leds без сброса фазы `since`.
            st.frame();
        }
        st.until = match mode {
            Mode::Listening => Some(Instant::now() + Duration::from_secs(20)),
            Mode::Thinking | Mode::Speaking => Some(Instant::now() + Duration::from_secs(600)),
            Mode::Off => None,
        };
        if mode != Mode::Off {
            self.wake.notify_one();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors() {
        let c = super::color("#ff8000", 50);
        assert!((c["red"] - 0.5).abs() < 1e-9 && (c["green"] - 0.5 * 128.0 / 255.0).abs() < 1e-9 && c["blue"] == 0.0);
        assert_eq!(super::current_trigger("none [led_ring_fb] timer"), "led_ring_fb");
    }

    #[test]
    fn face_emotions_produce_distinct_geometries() {
        let shape = |emo: FaceEmotion, seg: &str| {
            St::clock_shape_at(Mode::Speaking, emo, 0.25, 0.0, seg, 1.0, 1.0)
        };
        // Middle digits (1 & 2), dm, and dh remain dark in Speaking so the 2 eyes keep high contrast
        for emo in [
            FaceEmotion::Happy,
            FaceEmotion::Angry,
            FaceEmotion::Sad,
            FaceEmotion::Excited,
            FaceEmotion::Wink,
            FaceEmotion::Neutral,
        ] {
            for seg in ["g1", "d1", "g2", "d2", "dm", "dh"] {
                assert_eq!(shape(emo, seg), 0.0, "{emo:?} lit {seg}");
            }
        }
        // Happy: ^ ^ arch eyes (a, b, f > 0, g == 0)
        assert!(shape(FaceEmotion::Happy, "a0") > 0.8 && shape(FaceEmotion::Happy, "b0") > 0.8 && shape(FaceEmotion::Happy, "g0") == 0.0);
        // Excited: tall O O eyes (c0, d0, e0 active)
        assert!(shape(FaceEmotion::Excited, "c0") > 0.8 && shape(FaceEmotion::Excited, "e0") > 0.8 && shape(FaceEmotion::Excited, "g0") == 0.0);
        // Sad: outer-drooping |_ _|
        assert!(shape(FaceEmotion::Sad, "f0") > 0.7 && shape(FaceEmotion::Sad, "b0") == 0.0 && shape(FaceEmotion::Sad, "e0") == 0.0);
        assert!(shape(FaceEmotion::Sad, "b3") > 0.7 && shape(FaceEmotion::Sad, "f3") == 0.0 && shape(FaceEmotion::Sad, "c3") == 0.0);
        // Angry: inward-slanted _| |_
        assert!(shape(FaceEmotion::Angry, "b0") > 0.7 && shape(FaceEmotion::Angry, "a0") == 0.0);
        assert!(shape(FaceEmotion::Angry, "f3") > 0.7 && shape(FaceEmotion::Angry, "a3") == 0.0);
        // Sarcastic: asymmetric squint left vs open right
        assert!(shape(FaceEmotion::Sarcastic, "g0") > 0.8 && shape(FaceEmotion::Sarcastic, "a0") == 0.0 && shape(FaceEmotion::Sarcastic, "b3") > 0.8);
        // Wink: open left vs closed right at t=1.0
        assert!(shape(FaceEmotion::Wink, "a0") > 0.8 && shape(FaceEmotion::Wink, "g3") > 0.8 && shape(FaceEmotion::Wink, "a3") == 0.0);
        // Curious: normal left vs tall right
        assert!(shape(FaceEmotion::Curious, "c0") == 0.0 && shape(FaceEmotion::Curious, "c3") > 0.8);
        // Whisper: low sleepy g eyelids without top arch or d ghosting
        assert!(shape(FaceEmotion::Whisper, "g0") > 0.5 && shape(FaceEmotion::Whisper, "a0") == 0.0 && shape(FaceEmotion::Whisper, "d0") == 0.0);
        // Thinking: center pulse lights dm
        assert!(St::clock_shape_at(Mode::Thinking, FaceEmotion::Neutral, 0.0, 0.0, "dm", 0.25, 1.0) > 0.15);
    }

    #[test]
    fn emotion_inference_from_russian_text() {
        assert_eq!(FaceEmotion::infer("Вау, это невероятно!", false), FaceEmotion::Excited);
        assert_eq!(FaceEmotion::infer("Как твои дела?", false), FaceEmotion::Curious);
        assert_eq!(FaceEmotion::infer("Отлично, всё готово!", false), FaceEmotion::Happy);
        assert_eq!(FaceEmotion::infer("Улыбаюсь.", false), FaceEmotion::Happy);
        assert_eq!(FaceEmotion::infer("Подмигиваю тебе!", false), FaceEmotion::Wink);
        assert_eq!(FaceEmotion::infer("Вот так я хмурюсь.", false), FaceEmotion::Angry);
        assert_eq!(FaceEmotion::infer("А сейчас нахмурилась?", false), FaceEmotion::Angry);
        assert_eq!(FaceEmotion::infer("К сожалению, не удалось подключиться.", false), FaceEmotion::Sad);
        assert_eq!(FaceEmotion::infer("Ну-ну, конечно-конечно.", false), FaceEmotion::Sarcastic);
        assert_eq!(FaceEmotion::infer("Спокойной ночи...", false), FaceEmotion::Whisper);
        assert_eq!(FaceEmotion::infer("Обычный текст", true), FaceEmotion::Whisper);
    }

    #[test]
    fn cue_emotion_updates_face_and_clears_on_interrupt() {
        let now = Instant::now();
        let inner = Arc::new(Inner {
            st: Mutex::new(St {
                palette: default_palette(),
                bright_pct: 55,
                clock_k: 0.0,
                emotion: FaceEmotion::Neutral,
                cues: VecDeque::new(),
                clock_shielded: false,
                off: false,
                stopped: false,
                chans: vec![],
                clock: vec![Chan {
                    path: PathBuf::from("/tmp/nonexistent-cue-test"),
                    color: "a0".into(),
                    color_idx: 3,
                    max: 255,
                    group: 0,
                    last: -1,
                    cur: 0.0,
                    clock_idle: -1,
                    file: None,
                    trig: String::new(),
                }],
                saved: HashMap::new(),
                mode: Mode::Speaking,
                until: None,
                groups: 0,
                since: now,
                wake_at: now,
                level: 0.0,
                target: 0.0,
                mouth: 0.0,
                hear: 0.0,
                hear_t: 0.0,
                frames: 0,
                lvl_at: now,
                phase: Mode::Speaking,
                clock_override: false,
                own_clock_active: false,
                clock_flash: None,
            }),
            wake: Condvar::new(),
            source: Box::new(crate::settings::default_led),
        });
        let leds = Arc::new(Leds {
            inner: inner.clone(),
            clock_flash_gen: AtomicU64::new(0),
        });
        let t_future = Instant::now() + Duration::from_secs(60);
        leds.cue_emotion(Instant::now(), FaceEmotion::Happy, Some("#22c55e"));
        assert_eq!(inner.st.lock().unwrap().emotion, FaceEmotion::Happy);
        leds.cue_emotion(t_future, FaceEmotion::Wink, None);
        assert_eq!(inner.st.lock().unwrap().cues.len(), 1);
        leds.clear_cues();
        assert!(inner.st.lock().unwrap().cues.is_empty());
        inner.st.lock().unwrap().stopped = true;
    }

    #[test]
    fn mode_transitions_preserve_animation_timeline_and_smooth_segments() {
        let dir = std::env::temp_dir().join(format!("jarvis-led-smooth-{}", crate::settings::rand_hex(6)));
        let clock_a0 = dir.join("plum_white_clockA0");
        let clock_dh = dir.join("plum_white_clockDH");
        std::fs::create_dir_all(&clock_a0).unwrap();
        std::fs::create_dir_all(&clock_dh).unwrap();
        std::fs::write(clock_a0.join("brightness"), "0").unwrap();
        std::fs::write(clock_dh.join("brightness"), "100").unwrap();

        let now = Instant::now();
        let inner = Inner {
            st: Mutex::new(St {
                palette: default_palette(),
                bright_pct: 55,
                clock_k: 0.0,
                emotion: FaceEmotion::Neutral,
                cues: VecDeque::new(),
                clock_shielded: false,
                off: false,
                stopped: false,
                chans: vec![],
                clock: vec![
                    Chan {
                        path: clock_a0.join("brightness"),
                        color: "a0".into(),
                        color_idx: 3,
                        max: 255,
                        group: 0,
                        last: -1,
                        cur: 0.0,
                        clock_idle: 77,
                        file: None,
                        trig: String::new(),
                    },
                    Chan {
                        path: clock_dh.join("brightness"),
                        color: "dh".into(),
                        color_idx: 3,
                        max: 255,
                        group: 0,
                        last: -1,
                        cur: 0.0,
                        clock_idle: 77,
                        file: None,
                        trig: String::new(),
                    },
                ],
                saved: HashMap::new(),
                mode: Mode::Off,
                until: None,
                groups: 0,
                since: now,
                wake_at: now,
                level: 0.0,
                target: 0.0,
                mouth: 0.0,
                hear: 0.0,
                hear_t: 0.0,
                frames: 0,
                lvl_at: now,
                phase: Mode::Off,
                clock_override: false,
                own_clock_active: true,
                clock_flash: None,
            }),
            wake: Condvar::new(),
            source: Box::new(crate::settings::default_led),
        };

        inner.set_inner(Mode::Listening, false);
        let since_listen = inner.st.lock().unwrap().since;
        std::thread::sleep(Duration::from_millis(25));
        inner.set_inner(Mode::Speaking, false);
        let since_speak = inner.st.lock().unwrap().since;
        assert_eq!(since_listen, since_speak);
        inner.st.lock().unwrap().frame();
        assert!(read_int(&clock_a0.join("brightness")) > 0);
        inner.set_inner(Mode::Off, false);
        assert_eq!(read_int(&clock_a0.join("brightness")), 77);
        assert_eq!(read_int(&clock_dh.join("brightness")), 77);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn triggered_channels_clear_to_zero_before_restoring_trigger() {
        let dir = std::env::temp_dir().join(format!("jarvis-led-test-{}", crate::settings::rand_hex(6)));
        let trig_led = dir.join("bergamot_red_logo0");
        let plain_led = dir.join("mini2_red_ring1");
        std::fs::create_dir_all(&trig_led).unwrap();
        std::fs::create_dir_all(&plain_led).unwrap();
        std::fs::write(trig_led.join("brightness"), "255").unwrap();
        std::fs::write(trig_led.join("trigger"), "none [ledfb-logo] timer").unwrap();
        std::fs::write(plain_led.join("brightness"), "12").unwrap();
        std::fs::write(plain_led.join("trigger"), "[none] timer").unwrap();

        let now = Instant::now();
        let inner = Inner {
            st: Mutex::new(St {
                palette: default_palette(),
                bright_pct: 55,
                clock_k: 0.0,
                emotion: FaceEmotion::Neutral,
                cues: VecDeque::new(),
                clock_shielded: false,
                off: false,
                stopped: false,
                chans: vec![
                    Chan {
                        path: trig_led.join("brightness"),
                        color: "red".into(),
                        color_idx: 0,
                        max: 255,
                        group: 0,
                        last: -1,
                        cur: 0.0,
                        clock_idle: -1,
                        file: None,
                        trig: String::new(),
                    },
                    Chan {
                        path: plain_led.join("brightness"),
                        color: "red".into(),
                        color_idx: 0,
                        max: 255,
                        group: 1,
                        last: -1,
                        cur: 0.0,
                        clock_idle: -1,
                        file: None,
                        trig: String::new(),
                    },
                ],
                clock: vec![],
                saved: HashMap::new(),
                mode: Mode::Off,
                until: None,
                groups: 2,
                since: now,
                wake_at: now,
                level: 0.0,
                target: 0.0,
                mouth: 0.0,
                hear: 0.0,
                hear_t: 0.0,
                frames: 0,
                lvl_at: now,
                phase: Mode::Off,
                clock_override: false,
                own_clock_active: false,
                clock_flash: None,
            }),
            wake: Condvar::new(),
            source: Box::new(crate::settings::default_led),
        };

        inner.set_inner(Mode::Listening, false);
        assert_eq!(std::fs::read_to_string(trig_led.join("trigger")).unwrap(), "none");
        inner.set_inner(Mode::Off, false);
        assert_eq!(std::fs::read_to_string(trig_led.join("brightness")).unwrap(), "0");
        assert_eq!(std::fs::read_to_string(trig_led.join("trigger")).unwrap(), "ledfb-logo");
        assert_eq!(std::fs::read_to_string(plain_led.join("brightness")).unwrap(), "12");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn flash_clock_volume_renders_during_speaking() {
        let dir = std::env::temp_dir().join(format!("jarvis-led-vol-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let a0_led = dir.join("a0");
        let g3_led = dir.join("g3");
        for d in [&a0_led, &g3_led] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("brightness"), "0").unwrap();
        }
        let now = Instant::now();
        let inner = Arc::new(Inner {
            st: Mutex::new(St {
                palette: default_palette(),
                bright_pct: 50,
                clock_k: 0.5,
                emotion: FaceEmotion::Neutral,
                cues: VecDeque::new(),
                clock_shielded: false,
                off: false,
                stopped: false,
                chans: vec![],
                clock: vec![
                    Chan {
                        path: a0_led.join("brightness"),
                        color: "a0".into(),
                        color_idx: 3,
                        max: 255,
                        group: 0,
                        last: -1,
                        cur: 0.0,
                        clock_idle: -1,
                        file: Some(std::fs::OpenOptions::new().read(true).write(true).open(a0_led.join("brightness")).unwrap()),
                        trig: String::new(),
                    },
                    Chan {
                        path: g3_led.join("brightness"),
                        color: "g3".into(),
                        color_idx: 3,
                        max: 255,
                        group: 0,
                        last: -1,
                        cur: 0.0,
                        clock_idle: -1,
                        file: Some(std::fs::OpenOptions::new().read(true).write(true).open(g3_led.join("brightness")).unwrap()),
                        trig: String::new(),
                    },
                ],
                saved: HashMap::new(),
                mode: Mode::Speaking,
                until: None,
                groups: 0,
                since: now,
                wake_at: now,
                level: 0.0,
                target: 0.0,
                mouth: 0.0,
                hear: 0.0,
                hear_t: 0.0,
                frames: 0,
                lvl_at: now,
                phase: Mode::Speaking,
                clock_override: false,
                own_clock_active: false,
                clock_flash: None,
            }),
            wake: Condvar::new(),
            source: Box::new(crate::settings::default_led),
        });
        let leds = Arc::new(Leds {
            inner: inner.clone(),
            clock_flash_gen: AtomicU64::new(0),
        });
        leds.flash_clock_volume(23, false);
        {
            let mut st = inner.st.lock().unwrap();
            assert!(st.clock_flash.is_some());
            assert!(st.clock_override);
            // U (0b0111110) has bit 0 (a0) = 0; digit 2/3 has bit 6 (g3) = 1
            assert_eq!(st.clock[0].last, 0);
            assert!(st.clock[1].last > 0);
            st.frame();
            assert!(st.clock[1].last > 0);
        }
        leds.flash_clock_volume(100, false);
        {
            let st = inner.st.lock().unwrap();
            let masks = st.clock_flash.unwrap().0;
            // U100 -> second digit is 1 (0b0000110)
            assert_eq!(masks[0], 0b0111110);
            assert_eq!(masks[1], 0b0000110);
            assert_eq!(masks[2], 0b0111111);
            assert_eq!(masks[3], 0b0111111);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn mode_off_preserves_active_volume_flash_over_own_clock() {
        let dir = std::env::temp_dir().join(format!("jarvis-led-vol-off-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let a0_led = dir.join("a0");
        let g3_led = dir.join("g3");
        for d in [&a0_led, &g3_led] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("brightness"), "120").unwrap();
        }
        let now = Instant::now();
        let inner = Arc::new(Inner {
            st: Mutex::new(St {
                palette: default_palette(),
                bright_pct: 50,
                clock_k: 0.5,
                emotion: FaceEmotion::Neutral,
                cues: VecDeque::new(),
                clock_shielded: false,
                off: false,
                stopped: false,
                chans: vec![],
                clock: vec![
                    Chan {
                        path: a0_led.join("brightness"),
                        color: "a0".into(),
                        color_idx: 3,
                        max: 255,
                        group: 0,
                        last: -1,
                        cur: 0.0,
                        clock_idle: 120,
                        file: Some(std::fs::OpenOptions::new().read(true).write(true).open(a0_led.join("brightness")).unwrap()),
                        trig: String::new(),
                    },
                    Chan {
                        path: g3_led.join("brightness"),
                        color: "g3".into(),
                        color_idx: 3,
                        max: 255,
                        group: 0,
                        last: -1,
                        cur: 0.0,
                        clock_idle: 120,
                        file: Some(std::fs::OpenOptions::new().read(true).write(true).open(g3_led.join("brightness")).unwrap()),
                        trig: String::new(),
                    },
                ],
                saved: HashMap::new(),
                mode: Mode::Speaking,
                until: None,
                groups: 0,
                since: now,
                wake_at: now,
                level: 0.0,
                target: 0.0,
                mouth: 0.0,
                hear: 0.0,
                hear_t: 0.0,
                frames: 0,
                lvl_at: now,
                phase: Mode::Speaking,
                clock_override: false,
                own_clock_active: true,
                clock_flash: None,
            }),
            wake: Condvar::new(),
            source: Box::new(crate::settings::default_led),
        });
        let leds = Arc::new(Leds {
            inner: inner.clone(),
            clock_flash_gen: AtomicU64::new(0),
        });
        leds.flash_clock_volume(45, false);
        leds.set(Mode::Off);
        {
            let st = inner.st.lock().unwrap();
            assert!(st.clock_override);
            assert!(st.clock_flash.is_some());
            // 'U' (0b0111110) has bit 0 (a0) = 0 — must NOT be overwritten by clock_idle = 120
            assert_eq!(st.clock[0].last, 0);
        }
        leds.flash_clock_volume(5, false);
        {
            let st = inner.st.lock().unwrap();
            let masks = st.clock_flash.unwrap().0;
            // U  5 -> pos 2 off, pos 3 is 5 (0b1101101)
            assert_eq!(masks, [0b0111110, 0, 0, 0b1101101]);
        }
        leds.flash_clock_volume(50, false);
        {
            let st = inner.st.lock().unwrap();
            let masks = st.clock_flash.unwrap().0;
            // Rapid consecutive flash keeps latest U 50
            assert_eq!(masks, [0b0111110, 0, 0b1101101, 0b0111111]);
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
