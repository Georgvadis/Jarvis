//! Главный цикл: микрофон → слово «Джарвис» → разговор с моделью → динамик. Алиса имеет приоритет:
//! позвали её — Джарвис сразу замолкает и закрывает разговор.

use crate::{
    alice,
    audio::{Mic, Player},
    chatgpt, fastcmd,
    journal::Journal,
    led::{Leds, Mode},
    plugins::Host,
    rules,
    session::Session,
    settings::{Profile, Settings, Store},
    tools::Tools,
    wake::Listener,
};
use jarvis_dsp::Wake;
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::RecvTimeoutError,
    },
    time::{Duration, Instant},
};

const RATE: usize = 16000;
pub(crate) const INTERRUPTED: &str = "озвучку прервали";
#[path="text.rs"]
mod text;
#[path="voice_preview.rs"]
pub(crate) mod voice_preview;
#[path="wake_reply.rs"]
mod wake_reply;

#[derive(Default)]
struct St {
    live: Option<Arc<dyn Session>>,
    busy: bool,
    holding: bool,   // разговора с моделью ещё нет — звук с момента слова копится в hold
    hold: Vec<i16>,  // уйдёт модели целиком, когда разговор откроется
    aborted: bool,   // «Стоп» или «Алиса», пока разговор ещё не открыт
    ring: VecDeque<i16>,  // последние ~3 с микрофона: само слово и начало фразы
    last_wake: Option<Instant>,
    last_loud: Option<Instant>,
    pending_wake: bool,
    echo: EchoWindow,
    input_at: Option<Instant>,
    playback_started_at: Option<Instant>,
    last_vol_spot_at: Option<Instant>,
}

const ECHO_TAIL: Duration = Duration::from_millis(220);
const WAKE_INTERRUPT_AEC_GRACE: Duration = Duration::from_millis(400);
const WAKE_INTERRUPT_MIN_PROB: f32 = 0.76;

/// Перебивать ответ словом активации только когда колонка реально говорит, после окна сходимости VQE AEC
/// на начале фразы и с повышенным порогом уверенности (чтобы остаточное эхо первого слова не обрывало ответ).
fn should_wake_interrupt(
    enabled: bool,
    playing: bool,
    recent_wake: bool,
    playback_started_at: Option<Instant>,
    wake_prob: f32,
    now: Instant,
) -> bool {
    if !enabled || !playing || recent_wake {
        return false;
    }
    if playback_started_at.is_some_and(|t| now.saturating_duration_since(t) < WAKE_INTERRUPT_AEC_GRACE) {
        return false;
    }
    wake_prob >= WAKE_INTERRUPT_MIN_PROB
}

fn samples_to_ms(samples: u64) -> u64 {
    samples * 1000 / RATE as u64
}

/// Диагностические счётчики передачи начального аудиобуфера в голосовую сессию (без PCM и текста).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct InitialAudioStats {
    pub preroll_samples: usize,
    pub preroll_fed_samples: usize,
    pub hold_samples: usize,
    pub fed_samples: usize,
    pub dropped_preroll_samples: usize,
    pub dropped_hold_samples: usize,
    pub has_wake_reply: bool,
    pub heard_input: bool,
    pub aborted: bool,
}

impl InitialAudioStats {
    fn to_json(self) -> serde_json::Value {
        serde_json::json!({
            "preroll_samples": self.preroll_samples,
            "preroll_ms": samples_to_ms(self.preroll_samples as u64),
            "preroll_fed_samples": self.preroll_fed_samples,
            "preroll_fed_ms": samples_to_ms(self.preroll_fed_samples as u64),
            "hold_samples": self.hold_samples,
            "hold_ms": samples_to_ms(self.hold_samples as u64),
            "fed_samples": self.fed_samples,
            "fed_ms": samples_to_ms(self.fed_samples as u64),
            "dropped_preroll_samples": self.dropped_preroll_samples,
            "dropped_preroll_ms": samples_to_ms(self.dropped_preroll_samples as u64),
            "dropped_hold_samples": self.dropped_hold_samples,
            "dropped_hold_ms": samples_to_ms(self.dropped_hold_samples as u64),
            "has_wake_reply": self.has_wake_reply,
            "heard_input": self.heard_input,
            "aborted": self.aborted,
        })
    }
}

#[derive(Default)]
struct InitialAudioDiag {
    activations: u64,
    with_wake_reply: u64,
    without_wake_reply: u64,
    aborted: u64,
    total_hold_samples: u64,
    total_fed_samples: u64,
    total_dropped_preroll_samples: u64,
    total_dropped_hold_samples: u64,
    last: Option<InitialAudioStats>,
}

impl InitialAudioDiag {
    fn record(&mut self, stats: InitialAudioStats) {
        self.activations = self.activations.saturating_add(1);
        if stats.aborted {
            self.aborted = self.aborted.saturating_add(1);
        } else if stats.has_wake_reply {
            self.with_wake_reply = self.with_wake_reply.saturating_add(1);
        } else {
            self.without_wake_reply = self.without_wake_reply.saturating_add(1);
        }
        self.total_hold_samples = self.total_hold_samples.saturating_add(stats.hold_samples as u64);
        self.total_fed_samples = self.total_fed_samples.saturating_add(stats.fed_samples as u64);
        self.total_dropped_preroll_samples = self
            .total_dropped_preroll_samples
            .saturating_add(stats.dropped_preroll_samples as u64);
        self.total_dropped_hold_samples = self
            .total_dropped_hold_samples
            .saturating_add(stats.dropped_hold_samples as u64);
        self.last = Some(stats);
    }

    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "activations": self.activations,
            "with_wake_reply": self.with_wake_reply,
            "without_wake_reply": self.without_wake_reply,
            "aborted": self.aborted,
            "total_hold_ms": samples_to_ms(self.total_hold_samples),
            "total_fed_ms": samples_to_ms(self.total_fed_samples),
            "total_dropped_preroll_ms": samples_to_ms(self.total_dropped_preroll_samples),
            "total_dropped_hold_ms": samples_to_ms(self.total_dropped_hold_samples),
            "last": self.last.map(InitialAudioStats::to_json),
        })
    }
}

/// Атомарная передача накопленного после wake word аудио (`st.hold`) и (если нет локального отклика)
/// хвоста `preroll` в голосовую сессию строго до публикации `st.live`.
/// Гарантирует сохранение порядка кадров, отсутствие дублей и сохранность `st.hold` при наличии кеша.
#[cfg_attr(not(test), allow(dead_code))]
fn handoff_initial_audio(
    st: &mut St,
    engine: &str,
    preroll: &[i16],
    opening_at: Instant,
    mic_boost_db: i64,
    has_candidate_reply: bool,
    session: &Arc<dyn Session>,
) -> (bool, InitialAudioStats) {
    handoff_initial_audio_with_delay(
        st,
        engine,
        preroll,
        opening_at,
        Duration::ZERO,
        mic_boost_db,
        has_candidate_reply,
        session,
    )
}

#[allow(clippy::too_many_arguments)]
fn handoff_initial_audio_with_delay(
    st: &mut St,
    engine: &str,
    preroll: &[i16],
    opening_at: Instant,
    verify_delay: Duration,
    mic_boost_db: i64,
    has_candidate_reply: bool,
    session: &Arc<dyn Session>,
) -> (bool, InitialAudioStats) {
    let hold_samples = st.hold.len();
    if st.aborted {
        st.hold.clear();
        st.holding = false;
        let stats = InitialAudioStats {
            preroll_samples: preroll.len(),
            preroll_fed_samples: 0,
            hold_samples,
            fed_samples: 0,
            dropped_preroll_samples: preroll.len(),
            dropped_hold_samples: hold_samples,
            has_wake_reply: false,
            heard_input: false,
            aborted: true,
        };
        return (false, stats);
    }

    let heard_input = st.input_at.is_some_and(|at| at >= opening_at);
    let play_reply = has_candidate_reply && !heard_input;

    // Если играем локальный отклик («Да?», «Слушаю.»), не пересылаем старый preroll с самим
    // словом активации, но ВСЕ накопленные после активации кадры из st.hold обязательно отдаём модели.
    let preroll_slice: &[i16] = if play_reply {
        &[]
    } else {
        let classic_tail = if verify_delay.is_zero() {
            RATE / 12
        } else {
            (((verify_delay.as_millis() as usize + 85).clamp(83, 280) * RATE) / 1000).max(RATE / 12)
        };
        let before = match engine {
            "chatgpt" => preroll.len().saturating_sub(RATE / 4),
            "gemini" => preroll.len().saturating_sub(RATE * 4 / 5),
            "classic" => preroll.len().saturating_sub(classic_tail),
            _ => 0,
        };
        &preroll[before..]
    };

    let mut first = Vec::with_capacity(preroll_slice.len() + st.hold.len());
    first.extend_from_slice(preroll_slice);
    first.extend_from_slice(&st.hold);

    if heard_input {
        session.dialog().heard_input(Instant::now());
    }
    if !first.is_empty() {
        let boosted = boost(&first, mic_boost_db);
        for chunk in boosted.chunks(320) {
            session.feed(chunk);
        }
    }

    let stats = InitialAudioStats {
        preroll_samples: preroll.len(),
        preroll_fed_samples: preroll_slice.len(),
        hold_samples,
        fed_samples: first.len(),
        dropped_preroll_samples: preroll.len().saturating_sub(preroll_slice.len()),
        dropped_hold_samples: 0,
        has_wake_reply: play_reply,
        heard_input,
        aborted: false,
    };

    st.hold.clear();
    st.holding = false;
    st.live = Some(session.clone());
    (play_reply, stats)
}

#[derive(Default)]
struct EchoWindow {
    queued_until: Option<Instant>,
    mute_until: Option<Instant>,
}

impl EchoWindow {
    #[cfg_attr(not(test), allow(dead_code))]
    fn played(&mut self, now: Instant, pcm: &[i16], rate: usize) {
        self.played_with_tail(now, pcm, rate, ECHO_TAIL);
    }

    fn played_with_tail(&mut self, now: Instant, pcm: &[i16], rate: usize, tail: Duration) {
        let start = self.queued_until.map_or(now, |end| end.max(now));
        let end = start + Duration::from_secs_f64(pcm.len() as f64 / rate as f64);
        self.queued_until = Some(end);
        if peak(pcm) > 100.0 {
            self.mute_until = Some(end + tail);
        }
    }

    fn mute_for(&mut self, now: Instant, dur: Duration) {
        let target = now + dur;
        self.mute_until = Some(self.mute_until.map_or(target, |u| u.max(target)));
    }

    fn muted(&self, now: Instant) -> bool {
        self.mute_until.is_some_and(|until| until > now)
    }

    fn stopped(&mut self, now: Instant) {
        self.stopped_with_tail(now, ECHO_TAIL);
    }

    fn stopped_with_tail(&mut self, now: Instant, tail: Duration) {
        self.queued_until = None;
        if self.muted(now) {
            self.mute_until = Some(now + tail);
        }
    }
}

pub struct Engine {
    pub store: Store,
    pub host: Arc<Host>,
    pub proxy: Arc<crate::vpn::Proxy>,
    pub gemini_pool: Arc<crate::gemini_pool::GeminiPool>,
    pub mic: Arc<Mic>,
    pub player: Arc<Player>,
    pub leds: Arc<Leds>,
    pub journal: Arc<Journal>,
    pub tools: Arc<Tools>,
    pub music: Arc<crate::music::Music>,
    pub listener: Arc<Listener>,
    pub data: PathBuf,
    rt: tokio::runtime::Handle,
    st: Mutex<St>,
    reset_wake: AtomicBool,
    recording_word: AtomicBool,
    training_active: AtomicBool,
    training_until: Mutex<Option<Instant>>,
    speech_epoch: AtomicU64,
    speech_notify: tokio::sync::Notify,
    saying: AtomicBool,
    previews: voice_preview::Previews,
    wake_replies: wake_reply::WakeReplyManager,
    wake_reply_sequence: AtomicU64,
    cmds: std::sync::OnceLock<crate::cmdspot::CmdSpotter>,
    last_error_notice: Mutex<Option<(String, Instant)>>,
    error_speaking: AtomicBool,
    wake_verify_busy: Arc<AtomicBool>,
    wake_primary_busy: Arc<AtomicBool>,
    initial_audio: Mutex<InitialAudioDiag>,
    pub mic_peak: std::sync::atomic::AtomicU16,
}

fn same(a: &Arc<dyn Session>, b: &Arc<dyn Session>) -> bool {
    std::ptr::addr_eq(Arc::as_ptr(a), Arc::as_ptr(b))
}

pub fn peak(pcm: &[i16]) -> f64 {
    pcm.iter().map(|v| v.unsigned_abs()).max().unwrap_or(0) as f64
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn loud(pcm: &[i16]) -> bool {
    loud_at(pcm, 600)
}

pub fn loud_at(pcm: &[i16], threshold: i64) -> bool {
    let th = threshold.clamp(100, 5000) as u16;
    pcm.iter().any(|&v| v.unsigned_abs() > th)
}

struct InputActivity {
    background: f32,
    sustained: u32,
    vad: Box<earshot::Detector>,
    vad_buf: Vec<i16>,
    neural_prob: f32,
}

impl Default for InputActivity {
    fn default() -> Self {
        Self {
            background: 24.0,
            sustained: 0,
            vad: earshot::Detector::default_boxed(),
            vad_buf: Vec::with_capacity(earshot::FRAME_SIZE * 2),
            neural_prob: 0.0,
        }
    }
}

impl InputActivity {
    fn observe(&mut self, pcm: &[i16], listening: bool, boost_db: i64) -> bool {
        const SUSTAINED_NOISE_FRAMES: u32 = 200; // 4.0 с непрерывного фона без пауз (слово «Джарвис» ~0.7 с)
        self.vad_buf.extend_from_slice(pcm);
        let mut max_neural = 0.0f32;
        let mut ran_vad = false;
        while self.vad_buf.len() >= earshot::FRAME_SIZE {
            let p = self.vad.predict(&self.vad_buf[..earshot::FRAME_SIZE]).as_f32();
            max_neural = max_neural.max(p);
            ran_vad = true;
            self.vad_buf.drain(..earshot::FRAME_SIZE);
        }
        if ran_vad {
            self.neural_prob = max_neural;
        } else {
            self.neural_prob *= 0.85;
        }
        let neural = self.neural_prob;

        let scale = if boost_db > 0 {
            10f32.powf(boost_db.min(24) as f32 / 20.0)
        } else {
            1.0
        };
        let min_level = (28.0 / scale).max(8.0);
        let min_sample = (75.0 / scale).max(20.0);
        let mut active = false;
        for frame in pcm.chunks(RATE / 50).filter(|frame| frame.len() >= RATE / 250) {
            let level = frame.iter().map(|v| u32::from(v.unsigned_abs())).sum::<u32>() as f32 / frame.len() as f32;
            let (lvl_mul, min_mul) = if neural >= 0.50 {
                (1.35, 0.72) // нейросеть уверенно слышит человеческую речь — ловим даже тихий голос
            } else if neural >= 0.20 {
                (1.80, 1.00)
            } else {
                (2.35, 1.35) // шум без речевых формант отсекаем строже, сохраняя чувствительность к тихому голосу
            };
            let level_threshold = (self.background * lvl_mul).max(min_level * min_mul);
            let sample_threshold = (self.background * (lvl_mul + 0.4)).max(min_sample * min_mul) as u16;
            let speech = level > level_threshold
                && frame.iter().filter(|v| v.unsigned_abs() > sample_threshold).count() >= frame.len() / 12;
            if !speech {
                self.sustained = 0;
                let rate = if level < self.background { 0.08 } else { 0.02 };
                let step = (level - self.background).clamp(-self.background, self.background.max(12.0));
                self.background = (self.background + step * rate).max(4.0);
            } else if !listening {
                // Не даём слову активации и короткой речи в комнате задирать фоновый порог,
                // но если шум держится непрерывно >4 с (вентилятор/вытяжка), плавно подстраиваемся.
                self.sustained = self.sustained.saturating_add(1);
                if self.sustained > SUSTAINED_NOISE_FRAMES {
                    let step = (level - self.background).clamp(0.0, self.background.max(20.0));
                    self.background += step * 0.02;
                }
            } else {
                self.sustained = 0;
            }
            active |= speech;
        }
        active
    }
}

/// Копия звука с усилением db (с ограничением по краям шкалы).
pub fn boost(pcm: &[i16], db: i64) -> Vec<i16> {
    if db <= 0 {
        return pcm.to_vec();
    }
    let k = 10f64.powf(db as f64 / 20.0);
    pcm.iter().map(|&v| (v as f64 * k).clamp(-32767.0, 32767.0) as i16).collect()
}

fn wake_ack_chime(theme: &str, rate: usize) -> Vec<i16> {
    if rate == 0 {
        return Vec::new();
    }
    let total = (rate * 68 / 1000).max(1);
    let r = rate as f32;
    let mut out = Vec::with_capacity(total + rate / 50);
    for i in 0..total {
        let t = i as f32 / r;
        let p = i as f32 / total as f32;
        let env = (std::f32::consts::PI * p).sin().powf(0.85);
        let s = match theme {
            "minimal" => (std::f32::consts::TAU * 880.0 * t).sin() * env * 1400.0,
            "retro" => {
                let f = if p < 0.45 { 784.0 } else { 1046.5 };
                let sq = if (std::f32::consts::TAU * f * t).sin() >= 0.0 { 1.0 } else { -1.0 };
                sq * env * 1100.0
            }
            "soft" => {
                let f = 587.33 + 220.0 * p;
                (std::f32::consts::TAU * f * t).sin() * env * 1800.0
            }
            _ => {
                let f1 = if p < 0.42 { 587.33 } else { 880.0 };
                let f2 = if p < 0.42 { 880.0 } else { 1174.66 };
                ((std::f32::consts::TAU * f1 * t).sin() * 0.65
                    + (std::f32::consts::TAU * f2 * t).sin() * 0.35)
                    * env
                    * 1900.0
            }
        };
        out.push(s as i16);
    }
    out.resize(total + rate / 50, 0);
    out
}

fn short(e: &str) -> String {
    if e.chars().count() > 160 { format!("{}…", e.chars().take(160).collect::<String>()) } else { e.into() }
}

fn command_settled(schedule: fastcmd::AliceSchedule, is_stop: bool, since: Duration, quiet_for: Duration) -> bool {
    match schedule {
        fastcmd::AliceSchedule::None if is_stop => since >= Duration::from_millis(350),
        fastcmd::AliceSchedule::None => since >= Duration::from_millis(450)
            && (quiet_for >= Duration::from_millis(450) || since >= Duration::from_millis(1600)),
        fastcmd::AliceSchedule::Ready => since >= Duration::from_millis(750)
            && (quiet_for >= Duration::from_millis(550) || since >= Duration::from_millis(2200)),
        fastcmd::AliceSchedule::Pending => since >= Duration::from_millis(2200)
            && quiet_for >= Duration::from_millis(750),
    }
}

fn lang_name(l: &str) -> &'static str {
    match l {
        "ru" => "русском",
        "en" => "английском",
        "uk" => "украинском",
        _ => "",
    }
}

/// Чего не хватает, чтобы говорить выбранным движком ("" — всё на месте).
pub fn key_missing(host: &Host, s: &Settings, engine: &str) -> String {
    let id = match engine {
        "" => return "Выберите голосовой движок в настройках ассистента".into(),
        "live" => "openai",
        "eleven_realtime" => "elevenlabs",
        id => id,
    };
    if host.provider(id).is_err() {
        return format!("Установите и включите плагин «{id}» в «Подключениях»");
    }
    match engine {
        "chatgpt" if !chatgpt::signed_in(&s.chatgpt) => "не выполнен вход в ChatGPT — войдите в «Подключениях»".into(),
        "chatgpt" => chatgpt::voice_limit().unwrap_or_default(),
        "live" | "openai" => if s.openai_key.is_empty(){"Добавьте ключ OpenAI в «Подключениях»".into()}else{String::new()},
        "gemini" => if s.gemini_key.is_empty() && s.gemini_keys.is_empty(){"Добавьте ключ Gemini в «Подключениях»".into()}else{String::new()},
        "grok" => if s.grok_key.is_empty(){"Добавьте ключ Grok в «Подключениях»".into()}else{String::new()},
        "elevenlabs"|"eleven_realtime"=>if s.elevenlabs_key.is_empty(){"Добавьте ключ ElevenLabs в «Подключениях»".into()}else{String::new()},
        other => format!("движок «{other}» ещё не перенесён в новое ядро — выберите ассистента на ChatGPT"),
    }
}

pub fn stt_missing(host: &Host, s: &Settings, p: &Profile) -> String {
    if !p.is_classic() {
        return key_missing(host, s, &p.engine);
    }
    match p.effective_stt_engine() {
        "openai" => key_missing(host, s, "openai"),
        "elevenlabs" => key_missing(host, s, "elevenlabs"),
        id => {
            if host.supports_stt(id) {
                String::new()
            } else {
                format!("Установите и включите плагин распознавания «{id}» в «Подключениях»")
            }
        }
    }
}

pub fn tts_missing(host: &Host, s: &Settings, p: &Profile) -> String {
    if !p.is_classic() {
        return key_missing(host, s, &p.engine);
    }
    match p.effective_tts_engine() {
        "openai" => key_missing(host, s, "openai"),
        "elevenlabs" => key_missing(host, s, "elevenlabs"),
        id => {
            if host.supports_tts(id) {
                String::new()
            } else {
                format!("Установите и включите плагин озвучки «{id}» в «Подключениях»")
            }
        }
    }
}

pub fn llm_missing(host: &Host, s: &Settings, p: &Profile) -> String {
    if !p.is_classic() {
        return key_missing(host, s, &p.engine);
    }
    match p.effective_llm_engine() {
        "" => {
            let any = (host.provider("openai").is_ok() && !s.openai_key.is_empty())
                || (host.provider("gemini").is_ok() && (!s.gemini_key.is_empty() || !s.gemini_keys.is_empty()))
                || (host.provider("grok").is_ok() && !s.grok_key.is_empty())
                || (host.provider("chatgpt").is_ok() && chatgpt::signed_in(&s.chatgpt));
            if any {
                String::new()
            } else {
                "Добавьте API-ключ или войдите в ChatGPT в «Подключениях»".into()
            }
        }
        "chatgpt" => {
            if host.provider("chatgpt").is_err() {
                "Установите и включите плагин «chatgpt» в «Подключениях»".into()
            } else if !chatgpt::signed_in(&s.chatgpt) {
                "не выполнен вход в ChatGPT — войдите в «Подключениях»".into()
            } else {
                String::new()
            }
        }
        "ollama" => String::new(),
        id @ ("openai" | "live" | "gemini" | "grok") => key_missing(host, s, id),
        id => {
            if host.supports_chat(id) {
                String::new()
            } else {
                format!("Включите текстовый плагин «{id}» в «Подключениях»")
            }
        }
    }
}

pub fn profile_missing(host: &Host, s: &Settings, p: &Profile) -> String {
    if !p.is_classic() {
        return key_missing(host, s, &p.engine);
    }
    for msg in [stt_missing(host, s, p), llm_missing(host, s, p), tts_missing(host, s, p)] {
        if !msg.is_empty() {
            return msg;
        }
    }
    String::new()
}

pub struct WakeRecording(Arc<Engine>);

impl Drop for WakeRecording {
    fn drop(&mut self) {
        self.0.reset_wake.store(true, Ordering::Release);
        self.0.recording_word.store(false, Ordering::Release);
    }
}

impl Engine {
    pub fn recording_word(self: &Arc<Self>) -> WakeRecording {
        self.recording_word.store(true, Ordering::Release);
        WakeRecording(self.clone())
    }

    pub fn set_background_training(&self, minutes: Option<u32>) {
        self.training_active.store(minutes.is_some(), Ordering::Release);
        *self.training_until.lock().unwrap() = minutes.map(|mins| Instant::now() + Duration::from_secs(u64::from(mins) * 60 + 1));
    }
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        rt: tokio::runtime::Handle,
        store: Store,
        host: Arc<Host>,
        proxy: Arc<crate::vpn::Proxy>,
        mic: Arc<Mic>,
        player: Arc<Player>,
        leds: Arc<Leds>,
        journal: Arc<Journal>,
        tools: Arc<Tools>,
        listener: Arc<Listener>,
        data: PathBuf,
        music: Arc<crate::music::Music>,
    ) -> Arc<Engine> {
        let gemini_pool = crate::gemini_pool::GeminiPool::load(data.join("gemini-quota.json"));
        Arc::new(Engine {
            store, host, proxy, gemini_pool, mic, player, leds, journal, tools, music, listener, data, rt,
            st: Mutex::default(), reset_wake: AtomicBool::new(false),
            recording_word: AtomicBool::new(false), training_active: AtomicBool::new(false), training_until: Mutex::new(None),
            speech_epoch: AtomicU64::new(0), speech_notify: tokio::sync::Notify::new(), saying: AtomicBool::new(false), previews: Default::default(),
            wake_replies: Default::default(), wake_reply_sequence: AtomicU64::new(0), cmds: Default::default(),
            last_error_notice: Mutex::default(), error_speaking: AtomicBool::new(false),
            wake_verify_busy: Arc::new(AtomicBool::new(false)),
            wake_primary_busy: Arc::new(AtomicBool::new(false)),
            initial_audio: Mutex::default(),
            mic_peak: std::sync::atomic::AtomicU16::new(0),
        })
    }

    pub fn take_mic_peak(&self) -> u16 {
        self.mic_peak.swap(0, Ordering::Relaxed)
    }

    pub fn speech_epoch_now(&self) -> u64 {
        self.speech_epoch.load(Ordering::SeqCst)
    }

    /// Не содержащие речи счётчики передачи начального буфера (для диагностики issue #35).
    pub fn initial_audio_diag(&self) -> serde_json::Value {
        self.initial_audio.lock().unwrap().to_json()
    }

    /// Слушать микрофон в своём потоке: слово, звук в разговор, перебивание.
    pub fn run(self: &Arc<Self>, mut det: Box<dyn Wake>) {
        let w = Arc::downgrade(self);
        if let Some(c) = crate::cmdspot::CmdSpotter::new(
            &self.data,
            Arc::new(move |p: String| {
                if let Some(e) = w.upgrade() {
                    e.on_command(&p);
                }
            }),
        ) {
            let _ = self.cmds.set(c);
        }
        let e = self.clone();
        let training = crate::training_io::AudioBatch::channel(&self.rt, self.host.clone());
        std::thread::Builder::new()
            .name("engine".into())
            .stack_size(512 * 1024)
            .spawn(move || {
                let (_, rx) = e.mic.subscribe(256);
                let mut batch = crate::training_io::AudioBatch::default();
                let mut activity = InputActivity::default();
                let mut zero_buf: Vec<i16> = Vec::new();
                for raw in rx {
                    let training_enabled = e.host.wake_training();
                    if let Some(replacement)=e.listener.take_reload(&e.data,&e.store,training_enabled){det=replacement;}
                    let (live, busy, muted_input) = {
                        let mut st = e.st.lock().unwrap();
                        if st.ring.capacity() < 3 * RATE + RATE / 25 {
                            st.ring.reserve(3 * RATE + RATE / 25);
                        }
                        if raw.len() >= 3 * RATE {
                            st.ring.clear();
                            st.ring.extend(&raw[raw.len() - 3 * RATE..]);
                        } else {
                            let overflow = (st.ring.len() + raw.len()).saturating_sub(3 * RATE);
                            if overflow > 0 {
                                st.ring.drain(..overflow);
                            }
                            st.ring.extend(&raw[..]);
                        }
                        if st.holding && st.live.is_none() && st.hold.len() < 20 * RATE {
                            st.hold.extend_from_slice(&raw);
                        }
                        // Эхо своего голоса уже вычел Yandex VQE: его опорный сигнал — петля с выхода
                        // на динамик (hw:0,0), куда идёт и наш aplay. Микрофон приходит уже чистым.
                        (st.live.clone(), st.busy, st.echo.muted(Instant::now()))
                    };
                    let boost_db = e.store.mic_boost_db();
                    let gain = if boost_db > 0 { 10f64.powf(boost_db as f64 / 20.0) } else { 1.0 };
                    let frame_peak = (peak(&raw) * gain).min(32767.0) as u16;
                    let is_loud = frame_peak > e.store.vad_threshold().clamp(100, 5000) as u16;
                    let has_activity = !muted_input && activity.observe(&raw, busy, boost_db);
                    if is_loud || has_activity {
                        let now = Instant::now();
                        {
                            let mut st = e.st.lock().unwrap();
                            if is_loud {
                                st.last_loud = Some(now);
                            }
                            if has_activity {
                                st.input_at = Some(now);
                            }
                        }
                        if has_activity && let Some(session) = &live {
                            session.dialog().heard_input(now);
                        }
                    }
                    e.mic_peak.fetch_max(frame_peak, Ordering::Relaxed);
                    if busy || live.is_some() {
                        e.leds.hear(f64::from(frame_peak) / 9000.0);
                    }
                    if let Some(c) = e.cmds.get() {
                        if busy || live.is_some() || e.music_playing() || e.store.mute_alice_mic() {
                            c.feed(&raw);
                        } else {
                            c.idle();
                        }
                    }
                    if e.reset_wake.swap(false, Ordering::Relaxed) {
                        det.reset();
                    }
                    let enabled = e.store.wake_enabled() && !e.recording_word.load(Ordering::Acquire);
                    let ready = e.listener.ready.load(Ordering::Relaxed);
                    let hit = ready && enabled && det.feed(&raw); // поток признаков непрерывный, и во время разговора
                    let prob = det.last_prob();
                    e.listener.last_prob.store(prob.to_bits(), Ordering::Relaxed);
                    if training_enabled {
                        let collect = e.store.train_mode() && e.listener.is_default_phrase();
                        let background = if e.training_active.load(Ordering::Relaxed) {
                            let mut until = e.training_until.lock().unwrap();
                            match *until {
                                Some(t) if t > Instant::now() => true,
                                _ => {
                                    *until = None;
                                    e.training_active.store(false, Ordering::Release);
                                    false
                                }
                            }
                        } else {
                            false
                        };
                        if collect || background {
                            let limit = e.store.train_limit_mb();
                            let discard = busy || live.is_some() || e.saying.load(Ordering::Relaxed) || e.player.playing() || !ready || !enabled;
                            if let Some(frame) = batch.push(&raw, hit, discard, prob, collect, limit) {
                                let _ = training.try_send(frame);
                            }
                        } else {
                            batch.reset();
                        }
                    } else {
                        batch.reset();
                    }
                    if let Some(live) = live {
                        if muted_input {
                            // Preserve the input clock for the provider's turn detector.
                            static ZERO: [i16; 320] = [0; 320];
                            if raw.len() <= ZERO.len() {
                                live.feed(&ZERO[..raw.len()]);
                            } else {
                                zero_buf.resize(raw.len(), 0);
                                live.feed(&zero_buf[..raw.len()]);
                            }
                        } else if boost_db > 0 {
                            live.feed(&boost(&raw, boost_db));
                        } else {
                            live.feed(&raw);
                        }
                        // «Джарвис» во время разговора — перебивание или переключение персонажа по имени
                        if hit {
                            let now = Instant::now();
                            let (recent, playback_started_at) = {
                                let st = e.st.lock().unwrap();
                                (
                                    st.last_wake.is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(2500)),
                                    st.playback_started_at,
                                )
                            };
                            let wake_prob = det.wake_prob();
                            let hit_tag = det.wake_tag().map(str::to_owned);
                            let playing = e.player.playing();
                            let allow_mid_switch = !e.store.with(|s| s.wake_check)
                                || !e.host.supports_stt("local-rvc-voice")
                                || wake_prob >= 0.97;
                            if !playing && !recent && allow_mid_switch {
                                if let Some(pid) = hit_tag.as_deref()
                                    && !pid.is_empty()
                                {
                                    let cur = e.store.with(|s| s.active.clone());
                                    if cur != pid
                                        && let Some((_, prof, _)) = e.switch_active_profile_silent(pid)
                                    {
                                        det.reset();
                                        log::info!("слово активации в диалоге: переключаюсь на «{}» (вероятность {:.2})", prof.name, wake_prob);
                                        {
                                            let mut st = e.st.lock().unwrap();
                                            st.pending_wake = true;
                                            st.aborted = true;
                                            st.last_wake = None;
                                        }
                                        live.close();
                                    }
                                }
                            } else if should_wake_interrupt(
                                e.store.wake_interrupt(),
                                playing,
                                recent,
                                playback_started_at,
                                wake_prob,
                                now,
                            ) {
                                det.reset();
                                if let Some(pid) = hit_tag.as_deref()
                                    && !pid.is_empty()
                                {
                                    let cur = e.store.with(|s| s.active.clone());
                                    if cur != pid
                                        && let Some((_, prof, _)) = e.switch_active_profile_silent(pid)
                                    {
                                        log::info!("перебивание именем: переключаюсь на «{}» (вероятность {:.2})", prof.name, wake_prob);
                                        {
                                            let mut st = e.st.lock().unwrap();
                                            st.pending_wake = true;
                                            st.aborted = true;
                                            st.last_wake = None;
                                        }
                                        live.close();
                                        continue;
                                    }
                                }
                                e.interrupt(&live, wake_prob);
                            }
                        }
                        continue;
                    }
                    if busy {
                        continue;
                    }
                    if hit {
                        let p = det.wake_prob();
                        let hit_tag = det.wake_tag().map(str::to_owned);
                        det.reset(); // хвост этого же слова не должен сработать ещё раз
                        if e.store.with(|s| s.wake_check) && e.host.supports_stt("local-rvc-voice") {
                            e.try_verify_primary_wake(hit_tag, p);
                        } else {
                            if let Some(pid) = hit_tag
                                && !pid.is_empty()
                            {
                                let cur = e.store.with(|s| s.active.clone());
                                if cur != pid
                                    && let Some((_, prof, _)) = e.switch_active_profile_silent(&pid)
                                {
                                    log::info!("слово активации: вызван персонаж «{}» (вероятность {:.2})", prof.name, p);
                                }
                            }
                            e.trigger("слово", p);
                        }
                    } else if ready
                        && enabled
                        && !muted_input
                        && let Some((border_tag, border_prob)) = det.take_borderline()
                    {
                        e.try_verify_borderline_wake(border_tag, border_prob);
                    }
                }
            })
            .expect("поток движка");
        self.watch_alice();
    }

    fn collect_wake_candidates(&self) -> (String, String, Vec<(String, String, String)>) {
        let listener_phrase = self.listener.phrase();
        let (lang, candidates) = self.store.with(|s| {
            let mut cands: Vec<(String, String, String)> = Vec::new();
            for p in &s.profiles {
                let phrase = if !p.wake_profile.is_empty() {
                    crate::wake_profiles::get(&self.data, &p.wake_profile)
                        .map(|(ph, _)| ph)
                        .unwrap_or_else(|_| p.name.clone())
                } else {
                    listener_phrase.clone()
                };
                cands.push((p.id.clone(), p.name.clone(), phrase));
            }
            (s.language.clone(), cands)
        });
        (lang, listener_phrase, candidates)
    }

    fn match_wake_transcript(
        text: &str,
        candidates: &[(String, String, String)],
        listener_phrase: &str,
        preferred_tag: Option<&str>,
    ) -> (bool, Option<String>) {
        let mut matched = false;
        let mut matched_pid: Option<String> = None;
        let mut preferred_matched = false;
        for (pid, name, phrase) in candidates {
            if crate::fastcmd::matches_wake_verification(text, phrase, name) {
                matched = true;
                if preferred_tag == Some(pid.as_str()) {
                    preferred_matched = true;
                    matched_pid = Some(pid.clone());
                } else if !preferred_matched && matched_pid.is_none() {
                    matched_pid = Some(pid.clone());
                }
            }
        }
        if !matched && crate::fastcmd::matches_wake_verification(text, listener_phrase, "") {
            matched = true;
        }
        (matched, matched_pid)
    }

    fn snapshot_wake_check_pcm(st: &St) -> Option<(Vec<i16>, f64)> {
        if st.busy || st.live.is_some() || st.ring.len() < RATE / 4 {
            return None;
        }
        let take = (RATE * 165 / 100).min(st.ring.len()); // до 1.65 с (слово целиком без хвостов старого диалога)
        let skip = st.ring.len().saturating_sub(take);
        let slice_len = st.ring.len() - skip;
        let min_len = RATE * 3 / 5; // 600 мс — добиваем тишиной слева, если буфер очищен после «стоп»
        let mut pcm = Vec::with_capacity(slice_len.max(min_len));
        if slice_len < min_len {
            pcm.resize(min_len - slice_len, 0);
        }
        pcm.extend(st.ring.iter().skip(skip).copied());
        let p_lvl = peak(&pcm);
        Some((pcm, p_lvl))
    }

    /// Мягко усиливает тихий дальний зов перед отправкой в GigaAM-v3 (только копию для верификации),
    /// чтобы тихая речь (-50 dBFS после VQE) распознавалась уверенно.
    fn normalize_wake_check_pcm(pcm: &mut [i16], p_lvl: f64) {
        if !(35.0..4000.0).contains(&p_lvl) {
            return;
        }
        let gain = (6000.0 / p_lvl).min(12.0);
        for s in pcm.iter_mut() {
            *s = (f64::from(*s) * gain).round().clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
        }
    }

    /// Быстрая 2-я ступень проверки срабатывания wake-word через локальный GPU GigaAM-v3 (~20 мс в LAN):
    /// отсекает ложные активации от телевизора, речи в комнате и резких шумов до включения кольца и отклика.
    fn try_verify_primary_wake(self: &Arc<Self>, hit_tag: Option<String>, prob: f32) {
        if self.wake_primary_busy.swap(true, Ordering::SeqCst) {
            return;
        }
        let detected_at = Instant::now();
        {
            let st = self.st.lock().unwrap();
            if st.busy || st.live.is_some() {
                self.wake_primary_busy.store(false, Ordering::SeqCst);
                return;
            }
        }
        let (lang, listener_phrase, candidates) = self.collect_wake_candidates();
        let e = self.clone();
        let flag = self.wake_primary_busy.clone();
        self.rt.spawn(async move {
            struct BusyGuard(Arc<AtomicBool>);
            impl Drop for BusyGuard {
                fn drop(&mut self) {
                    self.0.store(false, Ordering::SeqCst);
                }
            }
            let _guard = BusyGuard(flag);
            // OWW пробивает порог ближе к концу слова: 95 мс хватает, чтобы финальный слог гарантированно лёг в ring.
            tokio::time::sleep(Duration::from_millis(95)).await;
            let Some((mut pcm, p_lvl)) = ({
                let st = e.st.lock().unwrap();
                Self::snapshot_wake_check_pcm(&st)
            }) else {
                return;
            };
            if p_lvl < 45.0 {
                log::info!("wake-verify: отклонил тихий всплеск (oww={prob:.2}, peak={p_lvl:.0})");
                return;
            }
            Self::normalize_wake_check_pcm(&mut pcm, p_lvl);
            let mut raw = Vec::with_capacity(pcm.len() * 2);
            for s in pcm {
                raw.extend_from_slice(&s.to_le_bytes());
            }
            let srv = crate::tools::local_voice_url(&e.host);
            let lang_q = if lang.trim().is_empty() { "ru" } else { lang.trim() };
            let url = format!("{srv}/stt/wake-check?model=gigaam-v3&lang={lang_q}");
            let fail_open = |why: &str| {
                if prob >= 0.96 && !e.talking() {
                    if let Some(pid) = hit_tag.as_deref()
                        && !pid.is_empty()
                    {
                        let cur = e.store.with(|s| s.active.clone());
                        if cur != pid
                            && let Some((_, prof, _)) = e.switch_active_profile_silent(pid)
                        {
                            log::info!("слово активации: вызван персонаж «{}» (вероятность {:.2})", prof.name, prob);
                        }
                    }
                    log::info!("wake-verify: {why} — пропускаю уверенное срабатывание (oww={prob:.2})");
                    e.trigger_verified("слово", prob, detected_at);
                } else {
                    log::info!("wake-verify: {why} — отклонил неуверенное срабатывание (oww={prob:.2})");
                }
            };
            let t_req = Instant::now();
            let resp = match crate::net::direct()
                .post(&url)
                .header("Content-Type", "application/octet-stream")
                .body(raw)
                .timeout(Duration::from_millis(1100))
                .send()
                .await
            {
                Ok(r) if r.status().is_success() => r,
                Ok(r) => {
                    fail_open(&format!("HTTP {}", r.status()));
                    return;
                }
                Err(_) => {
                    fail_open("GigaAM-v3 недоступен");
                    return;
                }
            };
            let Ok(val) = resp.json::<serde_json::Value>().await else {
                fail_open("некорректный JSON");
                return;
            };
            let stt_ms = t_req.elapsed().as_millis();
            let text = val["text"].as_str().unwrap_or("").trim();
            if text.is_empty() {
                log::info!("wake-verify: отклонил не-речевое срабатывание (oww={prob:.2}, шум/тишина, {stt_ms} мс)");
                return;
            }
            let (matched, matched_pid) =
                Self::match_wake_transcript(text, &candidates, &listener_phrase, hit_tag.as_deref());
            if !matched {
                log::info!("wake-verify: отклонил ложное срабатывание (oww={prob:.2}, услышано «{text}», {stt_ms} мс)");
                return;
            }
            if e.talking() {
                return;
            }
            let target_pid = matched_pid.or(hit_tag);
            if let Some(pid) = target_pid.as_deref()
                && !pid.is_empty()
            {
                let cur = e.store.with(|s| s.active.clone());
                if cur != pid
                    && let Some((_, prof, _)) = e.switch_active_profile_silent(pid)
                {
                    log::info!("wake-verify: вызван персонаж «{}» («{text}», oww={prob:.2}, {stt_ms} мс)", prof.name);
                }
            }
            log::info!("wake-verify: подтверждено «{text}» (oww={prob:.2}, {stt_ms} мс)");
            e.trigger_verified("слово", prob.max(0.95), detected_at);
        });
    }

    /// 2-я ступень верификации пограничных срабатываний wake-word через локальный GigaAM-v3 (~20 мс в LAN):
    /// ловит тихий или дальний зов («Аянами», «Джарвис») без увеличения ложных срабатываний.
    fn try_verify_borderline_wake(self: &Arc<Self>, border_tag: Option<String>, border_prob: f32) {
        if !self.host.supports_stt("local-rvc-voice") || self.wake_primary_busy.load(Ordering::SeqCst) {
            return;
        }
        if self.wake_verify_busy.swap(true, Ordering::SeqCst) {
            return;
        }
        let detected_at = Instant::now();
        {
            let st = self.st.lock().unwrap();
            if st.busy || st.live.is_some() {
                self.wake_verify_busy.store(false, Ordering::SeqCst);
                return;
            }
        }
        let (lang, listener_phrase, candidates) = self.collect_wake_candidates();
        let e = self.clone();
        let flag = self.wake_verify_busy.clone();
        self.rt.spawn(async move {
            struct BusyGuard(Arc<AtomicBool>);
            impl Drop for BusyGuard {
                fn drop(&mut self) {
                    self.0.store(false, Ordering::SeqCst);
                }
            }
            let _guard = BusyGuard(flag);
            // Даём 75 мс на дозвучивание хвоста слова (плюс 80 мс задержки borderline_pending = 155 мс)
            tokio::time::sleep(Duration::from_millis(75)).await;
            if e.wake_primary_busy.load(Ordering::SeqCst) {
                return;
            }
            let Some((mut pcm, p_lvl)) = ({
                let st = e.st.lock().unwrap();
                Self::snapshot_wake_check_pcm(&st)
            }) else {
                return;
            };
            if p_lvl < 80.0 {
                if border_prob >= 0.72 {
                    log::debug!("2-stage wake: отклонил тихий всплеск (oww={border_prob:.2}, peak={p_lvl:.0})");
                }
                return;
            }
            Self::normalize_wake_check_pcm(&mut pcm, p_lvl);
            let mut raw = Vec::with_capacity(pcm.len() * 2);
            for s in pcm {
                raw.extend_from_slice(&s.to_le_bytes());
            }
            let srv = crate::tools::local_voice_url(&e.host);
            let lang_q = if lang.trim().is_empty() { "ru" } else { lang.trim() };
            let url = format!("{srv}/stt/wake-check?model=gigaam-v3&lang={lang_q}");
            let resp = match crate::net::direct()
                .post(&url)
                .header("Content-Type", "application/octet-stream")
                .body(raw)
                .timeout(Duration::from_millis(1100))
                .send()
                .await
            {
                Ok(r) if r.status().is_success() => r,
                Ok(r) => {
                    if border_prob >= 0.78 {
                        log::info!("2-stage wake: GigaAM-v3 вернул HTTP {} (oww={border_prob:.2})", r.status());
                    }
                    return;
                }
                Err(err) => {
                    if border_prob >= 0.78 {
                        log::info!("2-stage wake: GigaAM-v3 таймаут/ошибка ({err}, oww={border_prob:.2})");
                    }
                    return;
                }
            };
            let Ok(val) = resp.json::<serde_json::Value>().await else {
                return;
            };
            let text = val["text"].as_str().unwrap_or("").trim();
            if text.is_empty() {
                return;
            }
            let (matched, matched_pid) =
                Self::match_wake_transcript(text, &candidates, &listener_phrase, border_tag.as_deref());
            if !matched {
                log::debug!("2-stage wake: отклонил «{text}» (oww={border_prob:.2})");
                return;
            }
            if e.talking() || e.wake_primary_busy.load(Ordering::SeqCst) {
                return;
            }
            let target_pid = matched_pid.or(border_tag);
            if let Some(pid) = target_pid.as_deref()
                && !pid.is_empty()
            {
                let cur = e.store.with(|s| s.active.clone());
                if cur != pid
                    && let Some((_, prof, _)) = e.switch_active_profile_silent(pid)
                {
                    log::info!("2-stage wake: переключил на «{}» по подтверждению «{text}»", prof.name);
                }
            }
            log::info!("2-stage wake: GigaAM-v3 подтвердил «{text}» (oww={border_prob:.2})");
            e.trigger_verified("слово", border_prob.max(0.92), detected_at);
        });
    }

    /// Системное сообщение колонки: сразу локальный сигнал (без сети и ключей — подтверждение есть всегда),
    /// затем голосом. Озвучка голосом ассистента ещё не перенесена — пока говорит штатная Алиса.
    pub fn system_notice(&self, chime: &[i16], text: &str, alice_text: &str) {
        if self.player.start(RATE).is_ok() {
            let _ = self.player.write(&vec![0; RATE / 4]); // тракт просыпается
            let _ = self.player.write(chime);
            self.player.finish(Duration::from_secs(4));
        }
        log::info!("системное сообщение: {text}");
        if !alice_text.is_empty()
            && let Err(e) = alice::text(alice_text, false)
        {
            log::info!("системное сообщение: Алиса недоступна: {e}");
        }
    }

    /// Состояние из событий музыкального модуля: без запросов на каждом кадре микрофона.
    fn music_playing(&self) -> bool {
        self.music.playing()
    }

    fn snapshot_spotcmd_volume_pcm(st: &mut St, now: Instant) -> Option<(Vec<i16>, f64)> {
        if st.busy || st.live.is_some() || st.ring.len() < RATE / 4 {
            return None;
        }
        let max_take = RATE * 22 / 10;
        let take = if let Some(prev) = st.last_vol_spot_at {
            let elapsed = now.saturating_duration_since(prev);
            if elapsed < Duration::from_millis(2200) {
                (((elapsed.as_secs_f64() + 0.15) * RATE as f64) as usize).clamp(RATE * 85 / 100, max_take)
            } else {
                max_take
            }
        } else {
            max_take
        };
        st.last_vol_spot_at = Some(now);
        let take = take.min(st.ring.len());
        let skip = st.ring.len().saturating_sub(take);
        let slice_len = st.ring.len() - skip;
        let min_len = RATE * 3 / 5;
        let mut pcm = Vec::with_capacity(slice_len.max(min_len));
        if slice_len < min_len {
            pcm.resize(min_len - slice_len, 0);
        }
        pcm.extend(st.ring.iter().skip(skip).copied());
        let p_lvl = peak(&pcm);
        Some((pcm, p_lvl))
    }

    fn resolve_spotcmd_volume_intent(
        spot_phrase: &str,
        stt_result: Option<&str>,
    ) -> Option<crate::tools::VolumeIntent> {
        match stt_result {
            Some(text) => {
                let t = text.trim();
                if t.is_empty() {
                    return None;
                }
                crate::tools::parse_wake_free_volume_intent(t)
            }
            None => {
                let w = spot_phrase.to_lowercase();
                if w.contains("тише") {
                    Some(crate::tools::VolumeIntent::Down(5))
                } else if w.contains("громче") {
                    Some(crate::tools::VolumeIntent::Up(5))
                } else {
                    None
                }
            }
        }
    }

    /// Встроенный распознаватель услышал команду, пока Джарвис занят или Алиса заглушена.
    fn on_command(self: &Arc<Self>, phrase: &str) {
        let w = phrase.to_lowercase();
        let has = |s: &str| w.contains(s);
        if !self.talking() {
            if has("громче") || has("тише") {
                let snap = {
                    let mut st = self.st.lock().unwrap();
                    Self::snapshot_spotcmd_volume_pcm(&mut st, Instant::now())
                };
                let Some((mut pcm, p_lvl)) = snap else {
                    return;
                };
                if p_lvl < 45.0 {
                    return;
                }
                let e = Arc::clone(self);
                let phrase_owned = phrase.to_owned();
                let lang = self.store.with(|s| s.language.clone());
                self.rt.spawn(async move {
                    let stt_text = if e.host.supports_stt("local-rvc-voice") {
                        Self::normalize_wake_check_pcm(&mut pcm, p_lvl);
                        let mut raw = Vec::with_capacity(pcm.len() * 2);
                        for s in pcm {
                            raw.extend_from_slice(&s.to_le_bytes());
                        }
                        let srv = crate::tools::local_voice_url(&e.host);
                        let lang_q = if lang.trim().is_empty() { "ru" } else { lang.trim() };
                        let url = format!("{srv}/stt/wake-check?model=gigaam-v3&lang={lang_q}");
                        match crate::net::direct()
                            .post(&url)
                            .header("Content-Type", "application/octet-stream")
                            .body(raw)
                            .timeout(Duration::from_millis(700))
                            .send()
                            .await
                        {
                            Ok(r) if r.status().is_success() => r
                                .json::<serde_json::Value>()
                                .await
                                .ok()
                                .and_then(|v| v["text"].as_str().map(|s| s.trim().to_string())),
                            _ => None,
                        }
                    } else {
                        None
                    };
                    if e.talking() {
                        return;
                    }
                    match Self::resolve_spotcmd_volume_intent(&phrase_owned, stt_text.as_deref()) {
                        Some(crate::tools::VolumeIntent::Up(step)) => {
                            let cur = tokio::task::spawn_blocking(crate::speakervol::speaker_volume_for_spotcmd)
                                .await
                                .ok()
                                .flatten()
                                .unwrap_or(40);
                            let target = (cur + step).clamp(5, 100);
                            flash_volume_clock(&e, target);
                            let _ = tokio::task::spawn_blocking(move || crate::speakervol::set_speaker_volume(target)).await;
                            log::info!(
                                "Джарвис: быстрая громкость «{}» → {cur} → {target}/100",
                                stt_text.as_deref().unwrap_or(&phrase_owned)
                            );
                        }
                        Some(crate::tools::VolumeIntent::Down(step)) => {
                            let cur = tokio::task::spawn_blocking(crate::speakervol::speaker_volume_for_spotcmd)
                                .await
                                .ok()
                                .flatten()
                                .unwrap_or(40);
                            let target = (cur - step).clamp(5, 100);
                            flash_volume_clock(&e, target);
                            let _ = tokio::task::spawn_blocking(move || crate::speakervol::set_speaker_volume(target)).await;
                            log::info!(
                                "Джарвис: быстрая громкость «{}» → {cur} → {target}/100",
                                stt_text.as_deref().unwrap_or(&phrase_owned)
                            );
                        }
                        _ => {
                            if let Some(ref t) = stt_text {
                                log::info!("быстрая громкость: отклонил «{t}» (spot={phrase_owned})");
                            }
                        }
                    }
                });
                return;
            }
            let music_paused = self.music.state().paused
                || self.music.alice.lock().unwrap().paused_since().is_some();
            if !self.music_playing() {
                if music_paused && has("продолж") {
                    let m = self.music.clone();
                    let h = self.host.clone();
                    self.rt.spawn(async move {
                        let _ = m.transport(&h, "resume", serde_json::Value::Null).await;
                    });
                }
                return;
            }
            if has("стоп") || has("пауза") {
                let op = if has("пауза") { "pause" } else { "stop" };
                let m = self.music.clone();
                let h = self.host.clone();
                self.rt.spawn(async move {
                    let _ = m.transport(&h, op, serde_json::Value::Null).await;
                });
                return;
            }
            if has("следующ") || has("дальше") {
                if let Some(dj) = &self.tools.dj
                    && dj.is_active()
                {
                    dj.next_with(self);
                } else {
                    let m = self.music.clone();
                    let h = self.host.clone();
                    self.rt.spawn(async move {
                        let _ = m.transport(&h, "next", serde_json::Value::Null).await;
                    });
                }
                return;
            }
            if has("предыдущ") || has("назад") {
                let m = self.music.clone();
                let h = self.host.clone();
                self.rt.spawn(async move {
                    let _ = m.transport(&h, "prev", serde_json::Value::Null).await;
                });
                return;
            }
            if has("лайк") {
                let m = self.music.clone();
                let h = self.host.clone();
                self.rt.spawn(async move {
                    let _ = m.call(&h, "like", serde_json::json!({"liked": true})).await;
                });
                return;
            }
            return;
        }
        if fastcmd::is_stop(phrase) || has("хватит") || has("стоп") {
            log::info!("Джарвис: «{phrase}» — разговор закрыт, музыка не тронута (встроенный распознаватель)");
            self.end_chat(&format!("сказали «{phrase}»"));
            self.journal.note("стоп", phrase, "");
        } else if has("пауза") {
            log::info!("Джарвис: «{phrase}» — пауза музыки и закрытие разговора (встроенный распознаватель)");
            self.end_chat(&format!("сказали «{phrase}»"));
            if self.music_playing() {
                let m = self.music.clone();
                let h = self.host.clone();
                self.rt.spawn(async move {
                    let _ = m.transport(&h, "pause", serde_json::Value::Null).await;
                });
            }
            self.journal.note("пауза", phrase, "");
        } else {
            log::info!("Джарвис: распознаватель услышал «{phrase}» — не моя команда");
        }
    }

    /// Идёт ли разговор (или он открывается).
    pub fn talking(&self) -> bool {
        let st = self.st.lock().unwrap();
        st.busy || st.live.is_some() || self.saying.load(Ordering::Relaxed)
    }

    /// Начать разговор (по слову, по кнопке в настройках).
    pub fn trigger(self: &Arc<Self>, source: &str, prob: f32) {
        self.trigger_inner(source, prob, Instant::now(), false);
    }

    fn trigger_verified(self: &Arc<Self>, source: &str, prob: f32, detected_at: Instant) {
        self.trigger_inner(source, prob, detected_at, true);
    }

    fn trigger_inner(self: &Arc<Self>, source: &str, prob: f32, detected_at: Instant, verified: bool) {
        if source == "слово" && self.recording_word.load(Ordering::Acquire) { return; }
        let (clip, wake_at) = {
            let mut st = self.st.lock().unwrap();
            if st.busy || st.last_wake.is_some_and(|t| t.elapsed() < Duration::from_millis(450)) {
                return;
            }
            let now = Instant::now();
            st.busy = true;
            st.echo = EchoWindow::default();
            st.playback_started_at = None;
            st.last_wake = Some(now);
            st.aborted = false;
            st.hold.clear();
            st.holding = true;
            (st.ring.make_contiguous().to_vec(), now)
        };
        let verify_delay = wake_at.saturating_duration_since(detected_at);
        let by_word = source == "слово";
        // как у Алисы: услышал слово (или уже подтвердил через GigaAM-v3) — сразу кольцо и отклик
        let sure = verified || !by_word || prob >= 0.9 || !self.store.with(|s| s.wake_check);
        if sure {
            self.leds.set(Mode::Listening);
        }
        self.speech_epoch.fetch_add(1, Ordering::SeqCst);
        self.cancel_wake_reply_generation();
        self.reset_wake.store(true, Ordering::Relaxed);
        if let Some(c) = self.cmds.get() {
            c.warm();
        }
        if by_word {
            log::info!("Джарвис: активация ({source}, уверенность {prob:.2})");
        } else {
            log::info!("Джарвис: активация ({source})");
        }
        let e = self.clone();
        std::thread::Builder::new()
            .name("converse".into())
            .stack_size(512 * 1024)
            .spawn(move || {
                struct ConverseGuard<'a> {
                    engine: &'a Engine,
                    completed: bool,
                }
                impl Drop for ConverseGuard<'_> {
                    fn drop(&mut self) {
                        if !self.completed {
                            self.engine.player.stop(true);
                            if let Some(l) = self.engine.st.lock().unwrap_or_else(|p| p.into_inner()).live.take() {
                                l.close();
                            }
                            let mut st = self.engine.st.lock().unwrap_or_else(|p| p.into_inner());
                            let was_aborted = st.aborted;
                            st.pending_wake = false;
                            st.busy = false;
                            st.live = None;
                            st.aborted = false;
                            st.hold.clear();
                            st.holding = false;
                            st.ring.clear();
                            if was_aborted {
                                st.last_wake = None;
                            }
                            st.echo = EchoWindow::default();
                            st.playback_started_at = None;
                            self.engine.reset_wake.store(true, Ordering::Relaxed);
                            self.engine.leds.set(Mode::Off);
                        }
                    }
                }
                let mut guard = ConverseGuard { engine: &e, completed: false };
                e.ensure_voice_audible();
                let preroll = if by_word { clip.clone() } else { vec![] };
                let failure = e.converse(by_word, sure, preroll, clip, wake_at, verify_delay);
                guard.completed = true;
                let queued = {
                    let mut st = e.st.lock().unwrap();
                    let q = st.pending_wake;
                    let was_aborted = st.aborted;
                    st.pending_wake = false;
                    st.busy = false;
                    st.live = None;
                    st.aborted = false;
                    st.hold.clear();
                    st.holding = false;
                    st.ring.clear();
                    if was_aborted {
                        st.last_wake = None;
                    }
                    st.echo = EchoWindow::default();
                    st.playback_started_at = None;
                    q
                };
                e.reset_wake.store(true, Ordering::Relaxed);
                e.leds.set(Mode::Off);
                if let Some(failure) = failure && !queued {
                    e.announce_voice_failure(failure);
                }
                if queued {
                    e.trigger("слово", 1.0);
                }
            })
            .expect("поток разговора");
    }

    pub(crate) fn switch_active_profile_silent(&self, profile_id: &str) -> Option<(Settings, Profile, String)> {
        let switched = self
            .store
            .update(|s| -> std::io::Result<()> {
                if !s.profiles.iter().any(|p| p.id == profile_id) {
                    return Err(std::io::Error::other("нет профиля"));
                }
                s.active = profile_id.into();
                Ok(())
            })
            .is_ok();
        if !switched {
            return None;
        }
        let s = self.store.get();
        self.leds.configure(&s.led_for());
        let p = s.active_profile();
        let inst = self.instructions(&s, &p);
        Some((s, p, inst))
    }

    pub(crate) fn instructions(&self, s: &Settings, p: &Profile) -> String {
        if let Some(modes) = &self.tools.modes {
            let active_mode = modes.current();
            if active_mode != crate::modes::SpecialMode::Normal {
                return crate::modes::ModeManager::build_prompt(&active_mode, "", "", "", "")
                    + rules::SPEAKER_WAIT_RULES;
            }
        }
        let phrase = self.listener.phrase();
        let mut text = s.prompt_text(&p.prompt);
        if p.prompt == "jarvis" || p.prompt == "bro" {
            text = text.replacen("Ты — Джарвис", &format!("Ты — «{phrase}»"), 1);
        }
        let persona = text.clone();
        let n = lang_name(&s.language);
        if !n.is_empty() {
            text += &format!(
                "\n\nХозяин всегда говорит на {n} языке. Понимай его речь как {n}, даже если она звучит неразборчиво или похоже на другой язык, и отвечай только на {n}."
            );
        }
        if !s.city.is_empty() {
            text += &format!("\n\nХозяин живёт в городе {} — погода, время и новости по умолчанию для него.", s.city);
        }
        text += "\n\nЕсли тебя просят замолчать или закончить разговор, не отвечай вслух и не вызывай инструменты. Останавливай музыку только по явной просьбе про музыку. Не говори шаблонных фраз ожидания вроде «Дай секунду» или «Сейчас гляну» — вызывай нужный инструмент сразу и отвечай уже с результатом.";
        if s.is_night() {
            text += "\n\nСейчас ночь, в доме могут спать: отвечай коротко и спокойно, без длинных списков.";
        }
        match p.reply_style.as_str() {
            "concise" => {
                text += "\n\nПредпочтительный стиль ответов этого персонажа — КОРОТКО: отвечай в 1–2 ёмких предложения, без вступлений и лишних подробностей, если хозяин сам не попросил рассказать подробнее.";
            }
            "detailed" => {
                text += "\n\nПредпочтительный стиль ответов этого персонажа — ПОДРОБНО: даже на обычные вопросы и просьбы «расскажи что-нибудь» давай содержательные, живые и развёрнутые ответы на 6–10 предложений с интересными деталями и примерами (кроме простых команд вроде таймера или громкости).";
            }
            "story" => {
                text += "\n\nПредпочтительный стиль ответов этого персонажа — ИСТОРИИ: когда хозяин просит что-то рассказать или задаёт открытый вопрос, отвечай как увлечённый рассказчик — полноценной, образной, атмосферной историей на 10–16 предложений с завязкой, яркими деталями и красивой концовкой.";
            }
            _ => {}
        }
        const TOPIC_SEEDS: &[&str] = &[
            "забытые изобретения и инженерия",
            "неожиданные факты из психологии и работы мозга",
            "необычная архитектура и тайны старых городов",
            "малоизвестные истории из кино и музыки",
            "загадки космоса и астрофизики",
            "удивительные курьёзы из мировой истории",
            "странные явления природы и физики",
            "история видеоигр, компьютеров и технологий",
            "секреты кулинарии и еды со всего мира",
            "тайны глубоководного океана (НЕ про осьминогов)",
            "необычные языки, слова и происхождение выражений",
            "история авиации, поездов и великих путешествий",
            "загадочные произведения искусства и художники",
            "медицинские открытия, случившиеся случайно",
        ];
        let seed_idx = (std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0) as usize)
            % TOPIC_SEEDS.len();
        text += &format!(
            "\n\nЕсли хозяин сам попросит рассказать что-нибудь случайное или новое без темы, вдохновись направлением: «{}».",
            TOPIC_SEEDS[seed_idx]
        );
        if p.engine == "gemini" {
            text += "\n\nЕсли человек только позвал тебя или пока думает и тянет «эээ», «ааа», дождись продолжения. Отвечай, когда он закончил мысль.";
            if p.web_search {
                text += " Используй Google Search, если просят поискать или нужны актуальные сведения. Если поиск ничего не нашёл, скажи об этом.";
            }
        }
        match &self.tools.memory {
            // общая память разговора: у всех ассистентов, переживает перезапуск
            Some(m) => text += &crate::memory::instructions(m, p.engine == "chatgpt"),
            None => {
                let h = self.journal.history();
                if !h.is_empty() {
                    let ctx: Vec<_> = h.iter().map(|t| serde_json::json!({"user": t.text, "jarvis": t.answer})).collect();
                    text += &format!("\n\nПредыдущие реплики разговора: {}", serde_json::Value::Array(ctx));
                }
            }
        }
        if p.engine == "chatgpt" && self.tools.memory.is_some() {
            // напоминание после истории: в длинном чате модель иначе сползает в обычный стиль ChatGPT
            let persona = persona.trim();
            let persona = if persona.chars().count() > 2500 { format!("{}…", persona.chars().take(2500).collect::<String>()) } else { persona.to_owned() };
            text += &format!(
                "\n\nГлавное, не забывай: ты — персональный голосовой компаньон и помощник хозяина «{phrase}», \
а не ChatGPT в приложении. Говоришь вслух, коротко, своим характером. Что нужно сделать (музыка, YouTube, свет, \
поиск, погода, таймеры, будильники, напоминания) — передаёшь бэкенду, он делает, так что не говори, что не умеешь. Твой характер:\n{persona}"
            );
        } else if p.is_classic() {
            let persona = persona.trim();
            let persona = if persona.chars().count() > 1200 {
                format!("{}…", persona.chars().take(1200).collect::<String>())
            } else {
                persona.to_owned()
            };
            if !persona.is_empty() {
                text += &format!(
                    "\n\nДержи живой образ «{phrase}» до конца ответа: говори естественно на слух, без шаблонов и сухих отговорок, без «дай секунду». Твой характер:\n{persona}"
                );
            }
        }
        text + rules::SPEAKER_CONTENT_RULES + rules::SPEAKER_WAIT_RULES + &rules::identity(&phrase)
    }

    /// Кто думает и управляет домом, когда голосовая модель передаёт задачу: модель подписки ChatGPT.
    fn brain(&self, p: &Profile) -> chatgpt::Brain {
        let (host, tools, p) = (self.host.clone(), self.tools.clone(), p.clone());
        Arc::new(move |task: String| {
            let (host, tools, p) = (host.clone(), tools.clone(), p.clone());
            Box::pin(async move {
                // вход и подготовка дома параллельно; инструменты зависят от загруженного каталога
                let t0 = Instant::now();
                let ((ctx, defs), auth) = tokio::join!(tools.prepare(), async {
                    host.provider("chatgpt")?.request("auth.token", serde_json::Value::Null, Duration::from_secs(20)).await
                });
                log::info!("бэкенд: контекст и инструменты за {:.2} с", t0.elapsed().as_secs_f64());
                let instr = format!("{}{ctx}", rules::BACKEND_RULES);
                chatgpt::ask_codex_with_history_detail(&host, auth?, &p, &instr, &[], &task, Some(&tools), defs).await
            })
        })
    }

    fn chat_thread(&self) -> String {
        if let Some(m) = &self.tools.memory {
            return m.thread();
        }
        std::fs::read(self.data.join("chatgpt-chat.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .and_then(|v| v.get("id").and_then(|x| x.as_str()).map(String::from))
            .unwrap_or_default()
    }

    /// Открыть разговор с моделью тем движком, который выбран у ассистента.
    fn new_session(&self, s: &Settings, p: &Profile) -> Arc<dyn Session> {
        if p.is_classic() {
            return crate::classic_voice::Classic::open_with(
                &self.rt,
                self.host.clone(),
                self.tools.clone(),
                self.journal.clone(),
                s.clone(),
                p.clone(),
                self.instructions(s, p),
                self.listener.phrase(),
                Some(self.gemini_pool.clone()),
                Some(self.proxy.clone()),
            );
        }
        if ["", "live", "openai", "gemini", "grok", "eleven_realtime"].contains(&p.engine.as_str()) {
            return crate::cloud_voice::Voice::open_with(
                &self.rt,
                self.host.clone(),
                Some(self.tools.clone()),
                self.journal.clone(),
                s.clone(),
                p.clone(),
                self.instructions(s, p),
                crate::cloud_voice::VoiceOptions {
                    gemini_pool: Some(self.gemini_pool.clone()),
                    store: Some(self.store.clone()),
                    proxy: Some(self.proxy.clone()),
                    allow_failover: true,
                },
            );
        }
        chatgpt::ChatGptSession::open(
            &self.rt,
            chatgpt::Open {
                host: self.host.clone(),
                voice: p.voice.clone(),
                thread: self.chat_thread().into(),
                instructions: self.instructions(s, p),
                brain: Some(self.brain(p)),
                journal: self.journal.clone(),
                memory: self.tools.memory.clone(),
                mic_boost_db: s.mic_boost_db,
                proxy: Some(self.proxy.clone()),
            },
        )
    }

    /// Выбранная текстовая модель памяти или очередь подключённых провайдеров в режиме автовыбора.
    pub fn summarizer(&self) -> crate::memory::Summarizer {
        let (host, store, tools, gemini_pool) = (
            self.host.clone(),
            self.store.clone(),
            self.tools.clone(),
            self.gemini_pool.clone(),
        );
        Arc::new(move |instructions: String, text: String| {
            let (host, store, tools, gemini_pool) = (
                host.clone(),
                store.clone(),
                tools.clone(),
                gemini_pool.clone(),
            );
            Box::pin(async move {
                let s = store.get();
                let mut error = crate::memory::NO_SUMMARIZER.to_string();
                for provider in crate::llm::memory_candidates(&host, &s) {
                    let profile = Profile {
                        engine: provider.into(), backend_model: crate::llm::memory_model(&s, provider).into(),
                        effort: "low".into(), web_search: false, ..Default::default()
                    };
                    match crate::llm::ask_with_pool(&host, &s, &profile, &instructions, &text, &tools, vec![], Some(&gemini_pool)).await {
                        Ok(summary) => return Ok(summary),
                        Err(why) => error = why,
                    }
                }
                Err(error)
            })
        })
    }

    fn start_voice(&self, sess: &dyn Session) -> Result<(), String> {
        self.player.start(sess.rate()).map_err(|e| e.to_string())?;
        self.player.set_boost(sess.out_boost());
        Ok(())
    }

    pub fn earcon(&self, ok: bool) {
        if self.player.start(RATE).is_ok() {
            let _ = self.player.write(&fastcmd::earcon(ok));
            self.player.finish(Duration::from_secs(2));
        }
    }

    fn should_announce_failure(&self, failure: &crate::voice_error::VoiceFailure, now: Instant) -> bool {
        if failure.expected {
            return false;
        }
        let key = failure.cooldown_key();
        let mut last = self.last_error_notice.lock().unwrap();
        if let Some((prev_key, at)) = last.as_ref()
            && *prev_key == key
            && now.saturating_duration_since(*at) < Duration::from_secs(20)
        {
            return false;
        }
        *last = Some((key, now));
        true
    }

    /// Единый обработчик финального отказа реального голосового диалога (issue #34):
    /// короткий диагноз через штатный `START_VOCALIZE` Алисы без повторного вызова сломанного AI.
    fn announce_voice_failure(self: &Arc<Self>, failure: crate::voice_error::VoiceFailure) {
        if failure.expected {
            return;
        }
        log::warn!("{}", failure.log_line());
        if !self.should_announce_failure(&failure, Instant::now()) {
            return;
        }
        if !self.store.with(|s| s.voice_error_alice) {
            return;
        }
        if self.store.is_night() {
            log::info!("диагностика голоса: ночной режим — короткий сигнал вместо речи Алисы");
            self.earcon(false);
            return;
        }
        if self
            .error_speaking
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::Relaxed)
            .is_err()
        {
            return;
        }
        let tz = self.store.timezone();
        let phrase = failure.alice_phrase(&tz);
        let epoch = self.speech_epoch.load(Ordering::SeqCst);
        let engine = self.clone();
        let _ = std::thread::Builder::new()
            .name("alice-diag".into())
            .stack_size(256 * 1024)
            .spawn(move || {
                struct SpeakingGuard<'a>(&'a Engine);
                impl Drop for SpeakingGuard<'_> {
                    fn drop(&mut self) {
                        self.0.error_speaking.store(false, Ordering::SeqCst);
                    }
                }
                let _guard = SpeakingGuard(&engine);
                if engine.speech_epoch.load(Ordering::SeqCst) != epoch || engine.talking() {
                    return;
                }
                log::info!("диагностика Алисой: «{phrase}»");
                if let Err(err) = alice::vocalize(&phrase, Duration::from_secs(15), || {
                    engine.speech_epoch.load(Ordering::SeqCst) != epoch || engine.talking()
                }) {
                    log::info!("диагностика Алисой недоступна ({err}) — локальный сигнал");
                    if engine.speech_epoch.load(Ordering::SeqCst) == epoch && !engine.talking() {
                        engine.earcon(false);
                    }
                }
            });
    }

    /// Один разговор от слова (или кнопки) до тишины.
    /// Возвращает `Some(VoiceFailure)` только при реальном сбое после всех автопереключений.
    fn converse(
        self: &Arc<Self>,
        by_word: bool,
        sure: bool,
        preroll: Vec<i16>,
        clip: Vec<i16>,
        wake_at: Instant,
        verify_delay: Duration,
    ) -> Option<crate::voice_error::VoiceFailure> {
        let s = self.store.get();
        let p = s.active_profile();
        let provider_id = if p.is_classic() {
            "classic"
        } else {
            match p.engine.as_str() {
                "" | "live" => "openai",
                "eleven_realtime" => "elevenlabs",
                id => id,
            }
        };
        let missing = profile_missing(&self.host, &s, &p);
        if !missing.is_empty() {
            self.journal.fail(&missing);
            return Some(crate::voice_error::classify(
                provider_id,
                crate::voice_error::Stage::Config,
                &missing,
                None,
                false,
            ));
        }
        if !p.is_classic() && p.engine == "gemini" {
            let all_keys = crate::gemini_pool::effective_keys(&s.gemini_keys, &s.gemini_key);
            let models = crate::gemini_pool::selected_live_models(&p);
            let now = crate::gemini_pool::now_unix();
            if self.gemini_pool.candidates(&all_keys, &s.gemini_key, &models, now).is_empty() {
                let tz = self.store.timezone();
                let failure = self.gemini_pool.all_exhausted_failure(&all_keys, &models, now, &tz);
                log::warn!("Gemini: {} | Что делать: {}", failure.detail, failure.action);
                self.journal.fail(&failure.detail);
                return Some(failure);
            }
        }
        {
            let t = self.tools.clone();
            self.rt.spawn(async move { t.prewarm().await });
        }
        let idle = if p.idle_s < 2.0 { 8.0 } else { p.idle_s };
        let mut sess: Option<Arc<dyn Session>> = None;
        let mut out = None;
        let mut speaking = false;
        let mut answered = false;
        let mut user_spoke = !by_word;
        let mut checked = 0i64;
        let mut checked_text = String::new();
        let opening_at = wake_at;
        let mut ready_at = Instant::now();
        let mut last_voice: Option<Instant> = None;
        let mut close_armed_at: Option<Instant> = None;
        let close_after_flag = Arc::new(AtomicBool::new(false));
        let _session_guard = self.tools.enter_voice_session(crate::tools::VoiceSessionContext {
            close_after_reply: {
                let flag = close_after_flag.clone();
                Arc::new(move || flag.store(true, Ordering::SeqCst))
            },
        });
        let _ = (sure, &clip);

        // открыть разговор с моделью и отдать ему весь звук с момента слова
        let open = |sess: &mut Option<Arc<dyn Session>>, out: &mut Option<std::sync::mpsc::Receiver<Vec<i16>>>, ready_at: &mut Instant| -> Result<bool, Option<crate::voice_error::VoiceFailure>> {
            if by_word && !p.is_classic() {
                self.leds.set(Mode::Thinking); // соединяюсь с облачной моделью — бегущий огонёк
            }
            let x = self.new_session(&s, &p);
            let reply = if by_word && sure && s.wake_reply_enabled { self.cached_wake_reply(&p) } else { None };
            if reply.is_some() {
                // Network setup is already in progress while giving a joined phrase a head start.
                // Вычитаем время 2-й ступени верификации (~20 мс), чтобы итоговая задержка отклика не росла.
                let remaining_gap = wake_reply::FOLLOW_ON_GAP.saturating_sub(verify_delay);
                if !remaining_gap.is_zero() {
                    std::thread::sleep(remaining_gap);
                }
            }
            let handoff_engine = if p.is_classic() { "classic" } else { p.engine.as_str() };
            let (play_reply, init_stats) = {
                let mut st = self.st.lock().unwrap();
                handoff_initial_audio_with_delay(
                    &mut st,
                    handoff_engine,
                    &preroll,
                    opening_at,
                    verify_delay,
                    s.mic_boost_db,
                    reply.is_some(),
                    &x,
                )
            };
            self.initial_audio.lock().unwrap().record(init_stats);
            log::debug!(
                "начальный буфер: preroll={}ms (в feed {}ms), hold={}ms, передано={}ms, отброшено preroll={}ms hold={}ms, отклик={}, речь={}",
                samples_to_ms(init_stats.preroll_samples as u64),
                samples_to_ms(init_stats.preroll_fed_samples as u64),
                samples_to_ms(init_stats.hold_samples as u64),
                samples_to_ms(init_stats.fed_samples as u64),
                samples_to_ms(init_stats.dropped_preroll_samples as u64),
                samples_to_ms(init_stats.dropped_hold_samples as u64),
                init_stats.has_wake_reply,
                init_stats.heard_input,
            );
            *sess = Some(x.clone());
            if init_stats.aborted {
                return Err(None);
            }
            if play_reply && let Some(sample) = reply {
                self.play_wake_reply(&sample, &p.engine, opening_at);
            }
            if self.st.lock().unwrap().aborted {
                return Err(None);
            }
            let ready_timeout = Duration::from_secs(if p.engine == "gemini" { 22 } else { 12 });
            if let Err(e) = x.ready(ready_timeout) {
                if self.st.lock().unwrap().aborted {
                    return Err(None);
                }
                log::info!("разговор не открылся: {e}");
                x.dialog().finish_turn(&format!("разговор не открылся: {}", short(&e)));
                let vpn_blocked = matches!(self.proxy.route(provider_id), crate::vpn::Route::Blocked(_));
                let failure = x.last_failure().unwrap_or_else(|| {
                    crate::voice_error::classify(provider_id, crate::voice_error::Stage::Connect, &e, None, vpn_blocked)
                });
                return Err(Some(failure));
            }
            // Не открываем aplay заранее до первой фразы — иначе пустой пайп голодает 5–10 с и ловит ALSA underrun.
            // Для короткого сигнала активации открываем плеер точечно и сразу закрываем после доигрывания.
            if by_word && sure && !init_stats.heard_input && !play_reply {
                let mut chime = wake_ack_chime(&s.sound_theme, x.rate());
                if s.is_night() {
                    for sample in &mut chime {
                        *sample = (*sample as f32 * 0.4) as i16;
                    }
                }
                if !chime.is_empty() && self.start_voice(&*x).is_ok() {
                    if self.player.write(&chime).is_ok() {
                        self.st.lock().unwrap().echo.played_with_tail(
                            Instant::now(),
                            &chime,
                            x.rate(),
                            Duration::from_millis(260),
                        );
                    }
                    self.player.finish(Duration::from_secs(2));
                }
            }
            *out = x.take_audio();
            *ready_at = Instant::now();
            if p.engine == "gemini" {
                log::info!("Gemini: разговор готов за {:.2} с", opening_at.elapsed().as_secs_f64());
            }
            x.dialog().touch();
            self.leds.set(Mode::Listening);
            Ok(play_reply)
        };
        let close = |sess: &Option<Arc<dyn Session>>| {
            if let Some(x) = sess {
                x.close();
            }
        };
        let played_wake_reply = match open(&mut sess, &mut out, &mut ready_at) {
            Ok(played) => played,
            Err(failure) => {
                self.player.stop(true);
                close(&sess);
                return failure;
            }
        };
        let x = sess.clone().unwrap();
        let out = out.unwrap();
        let mut tick = Instant::now();
        let mut led_speaking = false;
        let mut last_led_voice: Option<Instant> = None;
        loop {
            match out.recv_timeout(Duration::from_millis(20)) {
                Err(RecvTimeoutError::Disconnected) => {
                    self.player.stop(true);
                    let aborted = self.st.lock().unwrap().aborted || x.dialog().close_requested();
                    if aborted {
                        x.dialog().finish_turn("");
                        close(&sess);
                        return None;
                    }
                    if let Some(failure) = x.last_failure() {
                        x.dialog().finish_turn(&failure.detail);
                        close(&sess);
                        return Some(failure);
                    }
                    if !answered && (user_spoke || x.dialog().heard_input_since(opening_at) || x.dialog().user_turns() > 0) {
                        let failure = crate::voice_error::classify(
                            provider_id,
                            crate::voice_error::Stage::Stream,
                            "Голосовое соединение неожиданно закрылось",
                            None,
                            false,
                        );
                        x.dialog().finish_turn(&failure.detail);
                        close(&sess);
                        return Some(failure);
                    }
                    x.dialog().finish_turn("");
                    close(&sess);
                    return None;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Ok(pcm) => {
                    if !x.dialog().muted() {
                        let is_loud = loud_at(&pcm, 180);
                        if !self.player.playing() && is_loud {
                            let _ = self.start_voice(&*x); // после перебивания плеер был остановлен
                        }
                        let wrote = self.player.write_wait(&pcm, || x.dialog().muted()).is_ok();
                        if wrote {
                            let now = Instant::now();
                            let mut st = self.st.lock().unwrap();
                            let onset = is_loud && (!speaking || st.playback_started_at.is_none());
                            if onset {
                                st.playback_started_at = Some(now);
                            }
                            if p.engine == "gemini" {
                                st.echo.played_with_tail(now, &pcm, x.rate(), ECHO_TAIL);
                            } else if p.is_classic() && onset {
                                // На старте TTS даём аппаратному VQE AEC 320 мс на сходимость,
                                // далее микрофон остаётся открытым для живого перебивания (barge-in).
                                st.echo.mute_for(now, Duration::from_millis(320));
                            }
                        }
                        if is_loud {
                            answered = true;
                            if p.engine == "gemini" && last_voice.is_none() {
                                log::info!("Gemini: первый голос через {:.2} с от открытия разговора", opening_at.elapsed().as_secs_f64());
                            }
                            last_voice = Some(Instant::now());
                        }
                        let live_lvl = self.player.live_level() as f64;
                        self.leds.level(if self.player.playing() { live_lvl } else { peak(&pcm) / 9000.0 });
                        if is_loud != speaking {
                            speaking = !speaking;
                            if !speaking {
                                self.st.lock().unwrap().playback_started_at = None;
                            }
                        }
                        // Удерживаем режим Speaking, пока в очереди/буфере ALSA реально есть речь,
                        // и не мигаем экраном от 160-мс thinking_chime, пока модель ещё думает.
                        let player_busy = self.player.has_queued() || self.player.speaking_now();
                        let is_thinking_chime = !led_speaking
                            && self.leds.phase() == Mode::Thinking
                            && pcm.len() == 3840
                            && x.dialog().is_working();
                        if is_loud && !is_thinking_chime {
                            last_led_voice = Some(Instant::now());
                            if !led_speaking {
                                led_speaking = true;
                                self.leds.set(Mode::Speaking);
                            }
                        } else if led_speaking
                            && !player_busy
                            && last_led_voice.is_none_or(|t| t.elapsed() >= Duration::from_millis(320))
                        {
                            led_speaking = false;
                            self.leds.set(if x.dialog().is_working() { Mode::Thinking } else { Mode::Listening });
                        }
                    }
                }
            }
            if x.interrupted() {
                while out.try_recv().is_ok(){}
                self.player.stop(true);
                let mut st = self.st.lock().unwrap();
                st.echo.stopped(Instant::now());
                st.playback_started_at = None;
                drop(st);
                speaking = false;
                led_speaking = false;
                last_led_voice = None;
                self.leds.set(Mode::Listening);
            }
            if x.dialog().close_requested() {
                log::info!("разговор: закрыт по команде сессии");
                if x.dialog().muted() {
                    self.player.stop(true);
                } else {
                    while let Ok(pcm) = out.try_recv() {
                        if !self.player.playing() && loud_at(&pcm, 180) {
                            let _ = self.start_voice(&*x);
                        }
                        if self.player.playing() {
                            let _ = self.player.write_wait(&pcm, || x.dialog().muted());
                        }
                    }
                    self.player.finish(Duration::from_secs(6));
                }
                x.dialog().finish_turn("");
                close(&sess);
                return None;
            }
            if close_after_flag.load(Ordering::SeqCst) || x.dialog().close_after_reply_requested() {
                let armed = *close_armed_at.get_or_insert_with(Instant::now);
                let wait = if x.dialog().is_turn_complete() {
                    Duration::from_millis(300)
                } else {
                    Duration::from_millis(800)
                };
                let done_speaking = last_voice.is_some_and(|t| t >= armed && t.elapsed() >= wait);
                if done_speaking || armed.elapsed() >= Duration::from_secs(8) {
                    log::info!("разговор: завершён после переключения профиля");
                    self.player.finish(Duration::from_secs(3));
                    x.dialog().finish_turn("");
                    close(&sess);
                    return None;
                }
            }
            if tick.elapsed() < Duration::from_millis(100) {
                continue;
            }
            tick = Instant::now();
            let player_busy = self.player.has_queued() || self.player.speaking_now();
            if led_speaking && player_busy {
                self.leds.level(self.player.live_level() as f64);
            }
            if led_speaking && !player_busy && last_led_voice.is_none_or(|t| t.elapsed() >= Duration::from_millis(320)) {
                led_speaking = false;
                self.leds.set(if x.dialog().is_working() { Mode::Thinking } else { Mode::Listening });
            } else if !led_speaking {
                let want = if x.dialog().is_working() { Mode::Thinking } else { Mode::Listening };
                if self.leds.phase() != want {
                    self.leds.set(want);
                }
            }
            // Аккуратно закрываем aplay после фактического доигрывания реплики (после EchoWindow),
            // чтобы не блокировать обработку перебивания во время речи и не держать aplay открытым в простое.
            let drain_wait = if p.is_classic() {
                Duration::from_millis(450)
            } else {
                Duration::from_millis(900)
            };
            let echo_done = !self.st.lock().unwrap().echo.muted(Instant::now());
            if self.player.playing()
                && !self.player.has_queued()
                && !x.dialog().is_working()
                && echo_done
                && last_voice.is_some_and(|t| t.elapsed() >= drain_wait)
            {
                self.player.finish_cancelable(Duration::from_secs(3), || {
                    x.dialog().muted() || self.st.lock().unwrap().aborted
                });
                speaking = false;
                led_speaking = false;
                last_led_voice = None;
                self.st.lock().unwrap().playback_started_at = None;
                self.leds.set(Mode::Listening);
            }
            if x.dialog().heard_input_since(opening_at) || x.dialog().user_turns() > 0 {
                user_spoke = true;
            }
            let stopped = {
                let st = self.st.lock().unwrap();
                st.aborted || !st.live.as_ref().is_some_and(|l| same(l, &x))
            };
            if stopped {
                self.player.stop(true);
                x.dialog().finish_turn("");
                close(&sess);
                return None;
            }
            // разговор открыт сразу по слову, а человек так ничего и не сказал — слово сработало зря
            let first_wait = Duration::from_secs(if played_wake_reply { 8 } else { 5 });
            if by_word && checked == 0 && x.dialog().user_turns() == 0
                && ready_at.elapsed() > first_wait
                && !last_voice.is_some_and(|t| t > ready_at)
                && !x.dialog().heard_input_since(opening_at)
            {
                log::info!("Джарвис: ложное срабатывание (никто ничего не сказал) — молчу");
                self.player.stop(true);
                x.dialog().annotate("ложное срабатывание", "");
                x.dialog().finish_turn("");
                close(&sess);
                return None;
            }
            let (id, text, since) = x.dialog().utterance();
            if id != 0 && (id != checked || text != checked_text) && !x.handles_commands() {
                let command = fastcmd::command_for_phrase(&text, &self.listener.phrase());
                let is_stop = fastcmd::is_stop(&command);
                let question = fastcmd::clarification(&command);
                let schedule = if question.is_some() { fastcmd::AliceSchedule::Pending } else { fastcmd::alice_schedule(&command) };
                let quiet_for = self.st.lock().unwrap().last_loud.map(|time| time.elapsed()).unwrap_or(Duration::MAX);
                if command_settled(schedule, is_stop, since, quiet_for) {
                    checked = id;
                    checked_text.clone_from(&text);
                    if let Some(question) = question {
                        x.dialog().annotate("уточнение", question);
                        x.dialog().finish_turn("");
                        x.dialog().unmute();
                        if let Err(error) = x.say(question) {
                            log::info!("уточнение команды: {error}");
                        }
                    } else if self.handle(&x, &text, "модель") {
                        close(&sess);
                        return None;
                    }
                }
            }
            let effective_idle = if self
                .tools
                .modes
                .as_ref()
                .is_some_and(|m| m.current() == crate::modes::SpecialMode::Chat)
            {
                idle.max(35.0)
            } else {
                idle
            };
            if self.player.has_queued() {
                // Пока динамик физически доигрывает озвучку, отсчёт тишины ещё не начался:
                // иначе длинный ответ (15+ сек) закрывал бы разговор сразу после последнего слова.
                x.dialog().touch();
            } else if x.dialog().idle(effective_idle) {
                log::info!("разговор: тишина {effective_idle:.0} с — окончен");
                self.player.finish(Duration::from_secs(12));
                x.dialog().finish_turn("");
                close(&sess);
                return None;
            }
        }
    }

    /// Законченная фраза человека: «стоп», команды плагинов, Алисе и умному дому — сами, без модели.
    /// true — разговор закончен.
    fn handle(&self, x: &Arc<dyn Session>, text: &str, from: &str) -> bool {
        let cmd = fastcmd::command_for_phrase(text, &self.listener.phrase());
        let quiet = || {
            x.dialog().mute();
            self.player.stop(true);
        };
        let note = |route: &str, answer: &str| {
            x.dialog().annotate(route, answer);
            if x.dialog().turn_text().is_empty() {
                x.dialog().set_text(text);
            }
            x.dialog().finish_turn("");
        };
        if fastcmd::is_stop(&cmd) {
            quiet();
            log::info!("Джарвис: «{text}» — разговор закрыт, музыка не тронута ({from})");
            note("стоп", "");
            return true;
        }
        if self.store.with(|s| s.profiles.len() > 1)
            && let Some(target) = fastcmd::profile_switch_target(&cmd)
        {
            let answer = match self.tools.switch_profile(&target) {
                Ok(answer) | Err(answer) => answer,
            };
            quiet();
            note("профиль", &answer);
            (self.say_hook())(answer);
            return true;
        }
        if fastcmd::youtube_request(&cmd)
            || (crate::music::parse_play_intent(&cmd).is_some()
                && self.host.provider("youtube").is_ok())
        {
            return false;
        }
        let rt = &self.rt;
        if let Some(answer) = rt.block_on(self.music.control(&self.host, &cmd)) {
            quiet();
            note("музыка", &answer);
            (self.say_hook())(answer);
            return true;
        }
        if let Some(answer) = rt.block_on(async { tokio::time::timeout(Duration::from_secs(20), self.host.command(&cmd)).await.ok().flatten() }) {
            quiet();
            log::info!("Джарвис: «{text}» → плагин ({from})");
            note("плагин", &answer);
            if !answer.trim().is_empty() {
                (self.say_hook())(answer);
            } else {
                self.earcon(true);
            }
            return true;
        }
        if let Some(answer) = rt.block_on(self.tools.ha_vacuum(&cmd)) {
            quiet();
            note("Home Assistant", &answer);
            (self.say_hook())(answer);
            return true;
        }
        let t0 = Instant::now();
        if let Some(answer) = rt.block_on(self.tools.smartlife_fast(&cmd)) {
            quiet();
            log::info!("Джарвис: «{text}» → Smart Life ({:.2} с, {from})", t0.elapsed().as_secs_f64());
            note("Smart Life", &answer);
            self.earcon(answer == "Готово.");
            return true;
        }
        // таймеры, будильники, напоминания, музыка — умеет только штатная Алиса; команды умного дома
        // отдаём ей, если так выбрано в настройках
        let schedule = fastcmd::alice_schedule(&cmd);
        let has_youtube = self.host.provider("youtube").is_ok();
        let mut to_alice = if self.store.with(|s| s.use_home("alice")) {
            fastcmd::alice_skill_for_ex(&cmd, self.store.with(|s| s.use_home("yandexmusic")), has_youtube)
        } else {
            None
        };
        if to_alice.is_none() && self.store.with(|s| s.use_home("alice")) {
            to_alice = rt.block_on(self.tools.home_command(&cmd));
        }
        if let Some(a) = to_alice {
            quiet();
            match alice::text(&a, false) {
                Ok(()) => {
                    log::info!("Джарвис: «{a}» → Алисе ({from}, {:.2} с)", t0.elapsed().as_secs_f64());
                    note("умный дом → Алиса", &format!("передал Алисе: «{a}»"));
                    return true;
                }
                Err(e) if schedule == fastcmd::AliceSchedule::Ready => {
                    note("уточнение", &format!("Не удалось передать Алисе: {e}"));
                    x.dialog().unmute();
                    let _ = x.say("Не удалось передать команду Алисе.");
                    return false;
                }
                Err(e) => log::info!("Алиса: {e} — выполняю сам"),
            }
        }
        if self.store.with(|s| s.use_home("yandex"))
            && let Some(answer) = rt.block_on(self.tools.fast(&cmd))
        {
            quiet();
            log::info!("Джарвис: быстрая команда «{text}» → {answer} (Яндекс {:.2} с, {from})", t0.elapsed().as_secs_f64());
            note("умный дом (быстро)", &answer);
            self.earcon(answer == "Готово.");
            return true;
        }
        false
    }

    /// Сказать вслух просьбу плагина. Пока идёт разговор — не перебиваем его.
    pub fn say_text(&self, text: &str) {
        self.say_text_whisper(text, false);
    }

    pub fn say_text_whisper(&self, text: &str, whisper: bool) {
        if self.talking() {
            log::info!("плагин просит сказать «{}» — идёт разговор, пропускаю", crate::plugins::clip(text, 120));
            return;
        }
        log::info!("Джарвис: ответ «{}»", crate::plugins::clip(text, 200));
        if let Err(e) = self.say_aloud_opts(text, Duration::from_secs(600), None, whisper) {
            log::info!("озвучка: {e}");
            if e != INTERRUPTED {
                self.earcon(true);
            }
        }
    }

    /// Проиграть готовый поток 24 кГц PCM16 (например, голосовое сообщение из Telegram).
    pub fn play_pcm_24k(&self, pcm: &[i16]) -> Result<(), String> {
        if pcm.is_empty() {
            return Ok(());
        }
        {
            let st = self.st.lock().unwrap();
            if st.busy || st.live.is_some() {
                return Err("Идёт разговор".into());
            }
        }
        if self.saying.compare_exchange(false, true, Ordering::SeqCst, Ordering::Relaxed).is_err() {
            return Err(INTERRUPTED.into());
        }
        struct Speaking<'a>(&'a AtomicBool);
        impl Drop for Speaking<'_> { fn drop(&mut self) { self.0.store(false, Ordering::SeqCst); } }
        let _speaking = Speaking(&self.saying);

        struct SayLedGuard<'a> {
            engine: &'a Engine,
            active: bool,
        }
        impl Drop for SayLedGuard<'_> {
            fn drop(&mut self) {
                self.engine.clear_say_leds(self.active);
            }
        }
        let mut led_guard = SayLedGuard { engine: self, active: false };
        let epoch = self.speech_epoch.load(Ordering::SeqCst);
        self.player.start(24000).map_err(|e| e.to_string())?;
        self.player.set_boost(1.0);
        self.leds.set(Mode::Speaking);
        led_guard.active = true;
        for chunk in pcm.chunks(1200) {
            loop {
                if self.speech_epoch.load(Ordering::SeqCst) != epoch {
                    self.player.stop(true);
                    return Err(INTERRUPTED.into());
                }
                match self.player.write(chunk) {
                    Ok(()) => break,
                    Err("плеер не успевает") => std::thread::sleep(Duration::from_millis(20)),
                    Err(_) => return Err(INTERRUPTED.into()),
                }
            }
            self.leds.level(peak(chunk) / 9000.0);
            std::thread::sleep(Duration::from_millis(45));
        }
        self.player.finish(Duration::from_secs(15));
        Ok(())
    }

    pub async fn offer_next(self: Arc<Self>, id: String) {
        if self.talking() || self.music.playing() { return; }
        let epoch = self.speech_epoch.load(Ordering::SeqCst);
        let result = self.music.call(&self.host, "related", serde_json::json!({"expected":id})).await;
        let Ok(serde_json::Value::String(answer)) = result else { return };
        if answer.is_empty() || self.talking() || self.music.playing()
            || self.speech_epoch.load(Ordering::SeqCst) != epoch { return; }
        self.journal.note("следующий ролик", "ролик закончился", &answer);
        let _ = tokio::task::spawn_blocking(move || self.say_text(&answer)).await;
    }

    /// Озвучка короткого ответа (плагины, команды, музыка); не вышло — звуком «готово».
    fn say_hook(&self) -> impl Fn(String) + '_ {
        move |answer: String| {
            log::info!("Джарвис: ответ «{}»", crate::plugins::clip(&answer, 200));
            if let Err(e) = self.say_aloud(&answer, Duration::from_secs(600)) {
                log::info!("озвучка: {e}");
                if e != INTERRUPTED {
                    self.earcon(true);
                }
            }
        }
    }

    pub fn say_aloud(&self, text: &str, limit: Duration) -> Result<(), String> {
        self.say_aloud_opts(text, limit, None, false)
    }

    /// Произнести готовый текст голосом активного или указанного ассистента (опционально шёпотом).
    pub fn say_aloud_opts(&self, text: &str, limit: Duration, profile_override: Option<&Profile>, whisper: bool) -> Result<(), String> {
        if self.saying.compare_exchange(false, true, Ordering::SeqCst, Ordering::Relaxed).is_err() {
            return Err(INTERRUPTED.into());
        }
        struct Speaking<'a>(&'a AtomicBool);
        impl Drop for Speaking<'_> { fn drop(&mut self) { self.0.store(false, Ordering::SeqCst); } }
        let _speaking = Speaking(&self.saying);
        let epoch = self.speech_epoch.load(Ordering::SeqCst);
        let s = self.store.get();
        let p = profile_override.cloned().unwrap_or_else(|| s.active_profile());
        let missing = tts_missing(&self.host, &s, &p);
        if !missing.is_empty() {
            return Err(missing);
        }

        struct LedRestore<'a> {
            engine: &'a Engine,
            restore: bool,
        }
        impl Drop for LedRestore<'_> {
            fn drop(&mut self) {
                if self.restore {
                    self.engine.leds.configure(&self.engine.store.led_for());
                }
            }
        }
        let _led_restore = LedRestore { engine: self, restore: profile_override.is_some() };
        if profile_override.is_some() {
            let mut l = s.led.clone();
            if let Some(pl) = &p.led {
                l.brightness = pl.brightness;
                l.listening = pl.listening.clone();
                l.thinking = pl.thinking.clone();
                l.speaking = pl.speaking.clone();
            }
            if self.store.is_night() {
                l.brightness = l.brightness.min(s.night.bright);
            }
            self.leds.configure(&l);
        }

        let base_vol = self.store.voice_volume().max(1);
        let mut target_vol = if p.volume > 0 { p.volume } else { s.volume };
        if self.store.is_night() {
            target_vol = target_vol.min(s.night.voice);
        }
        let mut boost_mul = if profile_override.is_some() {
            (target_vol as f64) / (base_vol as f64)
        } else {
            1.0
        };
        if whisper {
            boost_mul *= 0.35;
        }

        let t0 = Instant::now();
        const READ_ALOUD: &str = "Ты озвучиваешь готовый текст. Произнеси ровно то, что тебе дали, ничего не добавляя, и замолчи.";
        let sess: Arc<dyn Session> = if p.is_classic() {
            crate::classic_voice::Classic::open_with(
                &self.rt,
                self.host.clone(),
                self.tools.clone(),
                Arc::new(Journal::default()),
                s.clone(),
                p.clone(),
                READ_ALOUD.into(),
                self.listener.phrase(),
                Some(self.gemini_pool.clone()),
                Some(self.proxy.clone()),
            )
        } else if ["", "live", "openai", "gemini", "grok", "eleven_realtime"].contains(&p.engine.as_str()) {
            crate::cloud_voice::Voice::open_with(
                &self.rt,
                self.host.clone(),
                None,
                Arc::new(Journal::default()),
                s.clone(),
                p.clone(),
                READ_ALOUD.into(),
                crate::cloud_voice::VoiceOptions {
                    gemini_pool: Some(self.gemini_pool.clone()),
                    store: Some(self.store.clone()),
                    proxy: Some(self.proxy.clone()),
                    allow_failover: true,
                },
            )
        } else {
            chatgpt::ChatGptSession::open(
                &self.rt,
                chatgpt::Open {
                    host: self.host.clone(),
                    voice: p.voice.clone(),
                    thread: self.chat_thread().into(),
                    instructions: READ_ALOUD.into(),
                    brain: None,
                    journal: Arc::new(Journal::default()),
                    memory: None,
                    mic_boost_db: 0,
                    proxy: Some(self.proxy.clone()),
                },
            )
        };
        let res = self.play_said_opts(&*sess, text, limit, t0, epoch, boost_mul);
        sess.close();
        res
    }

    pub fn ensure_voice_audible(&self) {
        if crate::speakervol::speaker_volume() != Some(0) {
            return;
        }
        if self.music_playing() {
            let m = self.music.clone();
            let h = self.host.clone();
            let pause_fut = async move {
                let _ = tokio::time::timeout(Duration::from_millis(450), m.transport(&h, "pause", serde_json::Value::Null)).await;
            };
            if tokio::runtime::Handle::try_current().is_ok() {
                tokio::task::block_in_place(|| self.rt.block_on(pause_fut));
            } else {
                self.rt.block_on(pause_fut);
            }
        }
        if let Some(floor) = crate::speakervol::ensure_audible_for_voice(self.store.is_night()) {
            log::info!("громкость колонки была 0 — поднял до {floor}/10, чтобы ассистента было слышно");
            flash_volume_clock(self, floor);
        }
    }

    fn clear_say_leds(&self, active: bool) {
        if active && !self.st.lock().unwrap_or_else(|p| p.into_inner()).busy {
            self.leds.set(Mode::Off);
        }
    }

    fn play_said_opts(&self, sess: &dyn Session, text: &str, limit: Duration, t0: Instant, epoch: u64, boost_mul: f64) -> Result<(), String> {
        struct SayLedGuard<'a> {
            engine: &'a Engine,
            active: bool,
        }
        impl Drop for SayLedGuard<'_> {
            fn drop(&mut self) {
                self.engine.clear_say_leds(self.active);
            }
        }
        let mut led_guard = SayLedGuard { engine: self, active: false };
        self.ensure_voice_audible();
        sess.ready(Duration::from_secs(10).min(limit))?;
        if self.speech_epoch.load(Ordering::SeqCst) != epoch { return Err(INTERRUPTED.into()); }
        sess.say(text)?;
        let out = sess.take_audio().ok_or("нет звука")?;
        let (mut started, mut heard) = (false, false);
        let mut quiet_since = Instant::now();
        while sess.dialog().is_working() || quiet_since.elapsed() < Duration::from_millis(1200) || !heard {
            if self.speech_epoch.load(Ordering::SeqCst) != epoch {
                // «Стоп» из настроек или позвали Алису
                if started {
                    self.player.stop(true);
                }
                return Err(INTERRUPTED.into());
            }
            if t0.elapsed() > limit {
                if started {
                    self.player.stop(true);
                }
                return Err("голос не успел прозвучать".into());
            }
            match out.recv_timeout(Duration::from_millis(100)) {
                Err(RecvTimeoutError::Timeout) => {
                    // Пока TTS ещё синтезирует следующие предложения — не начинаем отсчёт тишины
                    if sess.dialog().is_working() {
                        quiet_since = Instant::now();
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => {
                    if started {
                        self.player.finish_cancelable(Duration::from_secs(120), || self.speech_epoch.load(Ordering::SeqCst) != epoch);
                    }
                    return if heard { Ok(()) } else { Err("голос не прозвучал".into()) };
                }
                Ok(pcm) => {
                    if !started {
                        // плеер — только с первым звуком, а не пока модель думает
                        self.start_voice(sess)?;
                        self.player.set_boost(sess.out_boost() * boost_mul);
                        self.leds.set(Mode::Speaking);
                        led_guard.active = true;
                        let _ = self.player.write(&vec![0; sess.rate() / 4]);
                        started = true;
                    }
                    if self.player.write_wait(&pcm, || self.speech_epoch.load(Ordering::SeqCst) != epoch).is_err() {
                        if !self.player.playing() || self.speech_epoch.load(Ordering::SeqCst) != epoch {
                            return Err(INTERRUPTED.into()); // плеер забрали — нас перебили
                        }
                    }
                    self.leds.level(peak(&pcm) / 9000.0);
                    if loud_at(&pcm, 180) {
                        heard = true;
                        quiet_since = Instant::now();
                    }
                }
            }
        }
        self.player.finish_cancelable(Duration::from_secs(120), || self.speech_epoch.load(Ordering::SeqCst) != epoch);
        Ok(())
    }

    /// «Джарвис» посреди ответа: замолчать сразу, слушать новую фразу.
    fn interrupt(&self, sess: &Arc<dyn Session>, prob: f32) {
        log::info!("Джарвис: перебили словом (уверенность {prob:.2}) — замолкаю");
        sess.dialog().mute();
        sess.interrupt_speech();
        self.player.stop(true);
        let mut st = self.st.lock().unwrap();
        st.echo.stopped(Instant::now());
        st.playback_started_at = None;
        drop(st);
        self.leds.set(Mode::Listening);
    }

    /// Прервать разговор и музыку (Алиса, кнопка «Стоп» в настройках).
    pub fn stop(&self, reason: &str) {
        self.end_chat(reason);
        self.rt.block_on(self.music.stop_all(&self.host));
    }

    /// Закончить только разговор: музыка, если играет, играет дальше. Блокирует до 3 с.
    pub fn end_chat(&self, reason: &str) {
        crate::speakervol::clear_dialog_baseline();
        self.speech_epoch.fetch_add(1, Ordering::SeqCst);
        self.speech_notify.notify_waiters();
        if self.error_speaking.load(Ordering::Relaxed) {
            std::thread::spawn(alice::cancel_vocalize);
        }
        let sess = {
            let mut st = self.st.lock().unwrap();
            let sess = st.live.take();
            if st.busy || sess.is_some() {
                st.aborted = true;
            }
            st.ring.clear();
            st.last_wake = None;
            st.echo = EchoWindow::default();
            if sess.is_none() && st.busy {
                log::info!("Джарвис: остановлен до начала разговора ({reason})");
            }
            sess
        };
        if let Some(sess) = sess {
            log::info!("Джарвис: разговор прерван ({reason})");
            self.player.stop(true);
            sess.close();
        }
    }

    /// Журнал maind: штатный споттер «Алиса» — Джарвис уступает.
    fn watch_alice(self: &Arc<Self>) {
        let maind_tail = read_log_tail(alice::MAIND_LOG, 256 * 1024);
        let mediad_tail = read_log_tail("/data/quasar/daemons_logs/mediad.log", 256 * 1024);
        let now_unix = jiff::Timestamp::now().as_second();
        if let Some(id) = self.music.alice.lock().unwrap().recover_from_logs(&maind_tail, &mediad_tail, now_unix) {
            log::info!("яндекс музыка: восстановлен трек {id}");
            let e = Arc::clone(self);
            self.rt.spawn(async move {
                if let Some(track) = crate::alice_music::lookup(&id).await {
                    e.music.alice.lock().unwrap().set_track(&id, track);
                }
            });
        }
        let w1 = Arc::downgrade(self);
        let w2 = Arc::downgrade(self);
        alice::follow_logs(vec![
            (alice::MAIND_LOG, Box::new(move |line| {
                let Some(e) = w1.upgrade() else { return };
                if line.contains("onPhraseSpotted") && line.contains("alice_capability") && e.talking() {
                    e.end_chat("позвали Алису");
                    let _ = e.rt.block_on(e.music.call(&e.host, "stop", serde_json::Value::Null));
                }
                if line.contains("Toggle play/pause") {
                    e.rt.block_on(e.music.pause_button(&e.host));
                }
                let (started, id) = e.music.alice.lock().unwrap().main_log(line);
                if started || id.is_some() {
                    e.rt.clone().spawn(async move {
                        if started { e.music.alice_started(&e.host).await; }
                        if let Some(id) = id && let Some(track) = crate::alice_music::lookup(&id).await {
                            e.music.alice.lock().unwrap().set_track(&id, track);
                        }
                    });
                }
            })),
            ("/data/quasar/daemons_logs/mediad.log", Box::new(move |line| {
                let Some(e) = w2.upgrade() else { return };
                let started = e.music.alice.lock().unwrap().media_log(line);
                if started { e.rt.block_on(e.music.alice_started(&e.host)); }
            })),
        ]);
    }
}

fn read_log_tail(path: &str, max_bytes: usize) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else {
        return String::new();
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    if len > max_bytes as u64 {
        let _ = f.seek(SeekFrom::End(-(max_bytes as i64)));
    }
    let mut buf = Vec::with_capacity(len.min(max_bytes as u64) as usize);
    let _ = f.read_to_end(&mut buf);
    String::from_utf8_lossy(&buf).into_owned()
}

pub fn flash_volume_clock(engine: &Engine, lvl: i64) {
    engine.leds.flash_clock_volume(lvl, engine.store.is_night());
}

#[cfg(test)]
mod tests {
    #[test]
    fn waits_for_the_duration_after_a_transcript_pause() {
        use super::{Duration, command_settled, fastcmd::AliceSchedule::{None as SchedNone, Pending, Ready}};
        let pause = Duration::from_millis;
        assert!(command_settled(SchedNone, true, pause(350), pause(0)));
        assert!(!command_settled(SchedNone, false, pause(400), pause(400)));
        assert!(!command_settled(SchedNone, false, pause(500), pause(100)));
        assert!(command_settled(SchedNone, false, pause(500), pause(500)));
        assert!(command_settled(SchedNone, false, pause(1650), pause(100)));
        assert!(!command_settled(Pending, false, pause(400), pause(400)));
        assert!(!command_settled(Pending, false, pause(1800), pause(1100)));
        assert!(!command_settled(Ready, false, pause(750), pause(100)));
        assert!(command_settled(Ready, false, pause(800), pause(650)));
        assert!(command_settled(Pending, false, pause(2300), pause(800)));
    }

    #[test]
    fn helpers() {
        assert!(super::loud(&[0, 700]) && !super::loud(&[600, -600]));
        assert_eq!(super::boost(&[1000], 6)[0], 1995);
        assert_eq!(super::peak(&[-32768, 5]), 32768.0);
    }

    #[test]
    fn input_activity_detects_quiet_speech_and_ignores_ambient_noise_and_spikes() {
        let mut detector = super::InputActivity::default();
        let background: Vec<i16> = (0..320).map(|i| if i % 2 == 0 { 36 } else { -36 }).collect();
        for _ in 0..100 {
            assert!(!detector.observe(&background, false, 0));
        }
        let mut spike = background.clone();
        spike[80] = i16::MAX;
        assert!(!detector.observe(&spike, true, 0));
        let quiet_speech: Vec<i16> = (0..320).map(|i| {
            ((i as f32 * std::f32::consts::TAU * 180.0 / 16_000.0).sin() * 180.0) as i16
        }).collect();
        assert!(!super::loud(&quiet_speech));
        for _ in 0..500 {
            assert!(detector.observe(&quiet_speech, true, 0));
        }
        assert!(!detector.observe(&background, true, 0));
    }

    #[test]
    fn input_activity_hears_quiet_speech_right_after_loud_wake_word_and_respects_boost() {
        let mut detector = super::InputActivity::default();
        let quiet_room: Vec<i16> = (0..320).map(|i| if i % 2 == 0 { 15 } else { -15 }).collect();
        for _ in 0..120 {
            assert!(!detector.observe(&quiet_room, false, 0));
        }
        // Громкое слово «Джарвис» (~0.8 с) пока listening == false не должно задирать фоновый порог.
        let wake_word: Vec<i16> = (0..320).map(|i| {
            ((i as f32 * std::f32::consts::TAU * 220.0 / 16_000.0).sin() * 2500.0) as i16
        }).collect();
        for _ in 0..40 {
            assert!(detector.observe(&wake_word, false, 0));
        }
        let distant_speech: Vec<i16> = (0..320).map(|i| {
            ((i as f32 * std::f32::consts::TAU * 180.0 / 16_000.0).sin() * 100.0) as i16
        }).collect();
        assert!(detector.observe(&distant_speech, true, 0));
        assert!(!detector.observe(&quiet_room, true, 0));

        // С усилением mic_boost_db = 12 ещё более тихая речь слышна, а ровный фон комнаты по-прежнему тихий.
        let whisper: Vec<i16> = (0..320).map(|i| {
            ((i as f32 * std::f32::consts::TAU * 180.0 / 16_000.0).sin() * 55.0) as i16
        }).collect();
        let very_quiet_room: Vec<i16> = (0..320).map(|i| if i % 2 == 0 { 10 } else { -10 }).collect();
        for _ in 0..80 {
            assert!(!detector.observe(&very_quiet_room, false, 12));
        }
        assert!(detector.observe(&whisper, true, 12));
        assert!(!detector.observe(&very_quiet_room, true, 12));

        // Постоянный фоновый шум (>4 с без пауз в простое) постепенно адаптирует фон.
        let steady_fan: Vec<i16> = (0..320).map(|i| if i % 2 == 0 { 120 } else { -120 }).collect();
        for _ in 0..350 {
            detector.observe(&steady_fan, false, 0);
        }
        assert!(!detector.observe(&steady_fan, true, 0));
    }

    #[test]
    fn echo_guard_covers_queued_audio_and_reopens_after_explicit_interrupt() {
        let now = std::time::Instant::now();
        let ms = std::time::Duration::from_millis;
        let mut echo = super::EchoWindow::default();
        assert!(!echo.muted(now));
        let half_second = vec![1500; 12_000];
        echo.played(now, &half_second, 24_000);
        echo.played(now + ms(10), &half_second, 24_000);
        assert!(echo.muted(now + ms(1150)));
        assert!(!echo.muted(now + ms(1221)));
        echo.stopped(now + ms(300));
        assert!(echo.muted(now + ms(519)));
        assert!(!echo.muted(now + ms(521)));
    }

    #[cfg(feature = "lua")]
    #[tokio::test]
    async fn profile_missing_checks_classic_stages_independently() {
        let dir = std::env::temp_dir().join(format!("jarvis-pm-{}", crate::settings::rand_hex(6)));
        for (id, provides, src) in [
            ("stt-p", "stt", "return {transcribe=function() return {text=''} end}"),
            ("llm-p", "llm", "return {chat=function() return 'ok' end}"),
            ("tts-p", "tts", "return {speak=function() return {audio='',rate=24000} end}"),
        ] {
            let p = dir.join("plugins").join(id);
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("plugin.json"), serde_json::json!({"id":id,"name":id,"version":"1","kind":"lua","category":"assistant","main":"main.lua","provides":[provides]}).to_string()).unwrap();
            std::fs::write(p.join("main.lua"), src).unwrap();
        }
        let host = super::Host::new(dir.clone(), crate::plugins::Hooks::default());
        host.load().await;
        let s = super::Settings::default();
        let mut p = super::Profile {
            mode: "classic".into(),
            engine: "classic".into(),
            stt_engine: "stt-p".into(),
            llm_engine: "llm-p".into(),
            tts_engine: "tts-p".into(),
            ..Default::default()
        };
        assert_eq!(super::profile_missing(&host, &s, &p), "");
        p.tts_engine = "missing-tts".into();
        assert!(super::profile_missing(&host, &s, &p).contains("missing-tts"));
        p.tts_engine = "tts-p".into();
        p.llm_engine = "missing-llm".into();
        assert!(super::profile_missing(&host, &s, &p).contains("missing-llm"));
        p.llm_engine = "llm-p".into();
        p.stt_engine = "missing-stt".into();
        assert!(super::profile_missing(&host, &s, &p).contains("missing-stt"));
        host.stop_all().await;
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn voice_failure_cooldown_deduplicates_and_skips_expected_stops() {
        let dir = std::env::temp_dir().join(format!("jarvis-vf-{}", crate::settings::rand_hex(6)));
        std::fs::create_dir_all(&dir).unwrap();
        let store = super::Store::open(dir.join("settings.json")).unwrap();
        let host = super::Host::new(dir.clone(), crate::plugins::Hooks::default());
        let proxy = crate::vpn::Proxy::new(store.clone());
        let mic = super::Mic::new(dir.join("mic.sock"), Box::new(|| 0));
        let player = super::Player::new(Box::new(|| 40), Box::new(|| 1.0));
        let leds = super::Leds::new(Box::new(crate::settings::default_led));
        let journal = std::sync::Arc::new(super::Journal::default());
        let tools = std::sync::Arc::new(super::Tools::new(host.clone(), store.clone()));
        let (listener, _) = super::Listener::new(&dir, &store, false);
        let music = std::sync::Arc::new(crate::music::Music::default());
        let engine = super::Engine::new(
            tokio::runtime::Handle::current(),
            store,
            host,
            proxy,
            mic,
            player,
            leds,
            journal,
            tools,
            listener,
            dir.clone(),
            music,
        );
        let t0 = std::time::Instant::now();
        let mut f = crate::voice_error::classify(
            "gemini",
            crate::voice_error::Stage::Connect,
            "gemini ответил 429 [retry=45s, quota=PerMinute]",
            None,
            false,
        );
        assert!(engine.should_announce_failure(&f, t0));
        assert!(!engine.should_announce_failure(&f, t0 + std::time::Duration::from_secs(5)));
        assert!(engine.should_announce_failure(&f, t0 + std::time::Duration::from_secs(21)));
        f.expected = true;
        assert!(!engine.should_announce_failure(&f, t0 + std::time::Duration::from_secs(50)));
        let _ = std::fs::remove_dir_all(dir);
    }

    struct SpySession {
        dialog: crate::session::Dialog,
        fed: std::sync::Mutex<Vec<Vec<i16>>>,
        heard_before_first_feed: std::sync::Mutex<Option<bool>>,
        opened_at: std::time::Instant,
    }

    impl SpySession {
        fn new(opened_at: std::time::Instant) -> std::sync::Arc<Self> {
            let journal = std::sync::Arc::new(super::Journal::default());
            std::sync::Arc::new(Self {
                dialog: crate::session::Dialog::new(journal, "chatgpt", "gpt-live"),
                fed: std::sync::Mutex::default(),
                heard_before_first_feed: std::sync::Mutex::new(None),
                opened_at,
            })
        }

        fn all_samples(&self) -> Vec<i16> {
            self.fed.lock().unwrap().iter().flatten().copied().collect()
        }
    }

    impl crate::session::Session for SpySession {
        fn feed(&self, pcm: &[i16]) {
            let mut flag = self.heard_before_first_feed.lock().unwrap();
            if flag.is_none() {
                *flag = Some(self.dialog.heard_input_since(self.opened_at));
            }
            self.fed.lock().unwrap().push(pcm.to_vec());
        }
        fn take_audio(&self) -> Option<std::sync::mpsc::Receiver<Vec<i16>>> { None }
        fn rate(&self) -> usize { super::RATE }
        fn ready(&self, _timeout: std::time::Duration) -> Result<(), String> { Ok(()) }
        fn say(&self, _text: &str) -> Result<(), String> { Ok(()) }
        fn close(&self) {}
        fn dialog(&self) -> &crate::session::Dialog { &self.dialog }
    }

    #[test]
    fn cached_wake_reply_preserves_hold_without_resending_wake_preroll() {
        let opening_at = std::time::Instant::now();
        let preroll: Vec<i16> = (0..super::RATE * 3).map(|i| (i % 97) as i16 + 1000).collect();
        let quiet_hold: Vec<i16> = (0..1280).map(|i| (i % 50) as i16 + 20).collect();

        let mut st = super::St {
            holding: true,
            hold: quiet_hold.clone(),
            input_at: Some(opening_at - std::time::Duration::from_millis(20)),
            ..Default::default()
        };
        let spy = SpySession::new(opening_at);
        let sess: std::sync::Arc<dyn crate::session::Session> = spy.clone();

        let (play_reply, stats) = super::handoff_initial_audio(
            &mut st,
            "chatgpt",
            &preroll,
            opening_at,
            6,
            true,
            &sess,
        );

        assert!(play_reply);
        assert!(!stats.aborted);
        assert!(!stats.heard_input);
        assert!(stats.has_wake_reply);
        assert_eq!(stats.preroll_samples, preroll.len());
        assert_eq!(stats.preroll_fed_samples, 0);
        assert_eq!(stats.hold_samples, quiet_hold.len());
        assert_eq!(stats.fed_samples, quiet_hold.len());
        assert_eq!(stats.dropped_preroll_samples, preroll.len());
        assert_eq!(stats.dropped_hold_samples, 0);
        assert_eq!(spy.all_samples(), super::boost(&quiet_hold, 6));
        assert!(st.hold.is_empty());
        assert!(!st.holding);
        assert!(st.live.is_some());
        // Ложное wake / тихий буфер без срабатывания детектора не подменяет heard_input_since.
        assert!(!spy.dialog.heard_input_since(opening_at));
    }

    #[test]
    fn no_wake_reply_feeds_engine_preroll_tail_and_full_hold_in_order() {
        let opening_at = std::time::Instant::now();
        let preroll: Vec<i16> = (0..super::RATE * 2).map(|i| (i % 1000) as i16).collect();
        let hold: Vec<i16> = (0..960).map(|i| 5000 + (i as i16)).collect();

        for (engine, expected_preroll) in [
            ("chatgpt", super::RATE / 4),
            ("gemini", super::RATE * 4 / 5),
            ("classic", super::RATE / 12),
            ("openai", preroll.len()),
        ] {
            let mut st = super::St {
                holding: true,
                hold: hold.clone(),
                ..Default::default()
            };
            let spy = SpySession::new(opening_at);
            let sess: std::sync::Arc<dyn crate::session::Session> = spy.clone();

            let (play_reply, stats) = super::handoff_initial_audio(
                &mut st,
                engine,
                &preroll,
                opening_at,
                0,
                false,
                &sess,
            );

            assert!(!play_reply);
            assert_eq!(stats.preroll_fed_samples, expected_preroll);
            assert_eq!(stats.hold_samples, hold.len());
            assert_eq!(stats.fed_samples, expected_preroll + hold.len());
            assert_eq!(stats.dropped_hold_samples, 0);
            let mut expected = preroll[preroll.len() - expected_preroll..].to_vec();
            expected.extend_from_slice(&hold);
            assert_eq!(spy.all_samples(), expected);
        }
    }

    #[test]
    fn joined_phrase_during_gap_cancels_wake_reply_and_marks_input_before_feed() {
        let opening_at = std::time::Instant::now();
        let preroll: Vec<i16> = (0..super::RATE).map(|i| (i % 500) as i16).collect();
        let hold: Vec<i16> = (0..1120).map(|i| 3000 + i as i16).collect();

        let mut st = super::St {
            holding: true,
            hold: hold.clone(),
            input_at: Some(opening_at + std::time::Duration::from_millis(15)),
            ..Default::default()
        };
        let spy = SpySession::new(opening_at);
        let sess: std::sync::Arc<dyn crate::session::Session> = spy.clone();

        let (play_reply, stats) = super::handoff_initial_audio(
            &mut st,
            "chatgpt",
            &preroll,
            opening_at,
            0,
            true,
            &sess,
        );

        assert!(!play_reply, "слитная фраза сразу после слова должна отменять кешированный отклик");
        assert!(stats.heard_input);
        assert!(!stats.has_wake_reply);
        assert_eq!(*spy.heard_before_first_feed.lock().unwrap(), Some(true));
        assert_eq!(stats.preroll_fed_samples, super::RATE / 4);
        assert_eq!(stats.dropped_hold_samples, 0);
        let mut expected = preroll[preroll.len() - super::RATE / 4..].to_vec();
        expected.extend_from_slice(&hold);
        assert_eq!(spy.all_samples(), expected);
    }

    #[test]
    fn speech_over_wake_reply_and_slow_connect_keeps_exact_stream_without_gaps_or_duplicates() {
        let opening_at = std::time::Instant::now();
        let frames: Vec<Vec<i16>> = (0..5)
            .map(|f| (0..320).map(|i| (f * 1000 + i) as i16).collect())
            .collect();
        let preroll = vec![77i16; super::RATE];

        let mut st = super::St {
            holding: true,
            ..Default::default()
        };
        // Первые 2 кадра пришли до handoff (во время FOLLOW_ON_GAP) -> копятся в st.hold.
        for frame in &frames[..2] {
            if st.holding && st.live.is_none() {
                st.hold.extend_from_slice(frame);
            }
        }

        let spy = SpySession::new(opening_at);
        let sess: std::sync::Arc<dyn crate::session::Session> = spy.clone();
        let (play_reply, stats) = super::handoff_initial_audio(
            &mut st,
            "chatgpt",
            &preroll,
            opening_at,
            0,
            true,
            &sess,
        );
        assert!(play_reply);
        assert_eq!(stats.hold_samples, 640);
        assert_eq!(stats.fed_samples, 640);
        assert_eq!(stats.dropped_hold_samples, 0);

        // Оставшиеся 3 кадра пришли поверх кешированного отклика и медленного подключения -> сразу в st.live.
        for frame in &frames[2..] {
            assert!(!st.holding);
            st.live.as_ref().unwrap().feed(frame);
        }

        let expected: Vec<i16> = frames.into_iter().flatten().collect();
        assert_eq!(spy.all_samples(), expected);
    }

    #[test]
    fn aborted_handoff_drops_cleanly_without_feeding_or_publishing_live_session() {
        let opening_at = std::time::Instant::now();
        let preroll = vec![10i16; 8000];
        let hold = vec![20i16; 960];

        let mut st = super::St {
            holding: true,
            hold: hold.clone(),
            aborted: true,
            ..Default::default()
        };
        let spy = SpySession::new(opening_at);
        let sess: std::sync::Arc<dyn crate::session::Session> = spy.clone();

        let (play_reply, stats) = super::handoff_initial_audio(
            &mut st,
            "chatgpt",
            &preroll,
            opening_at,
            0,
            true,
            &sess,
        );

        assert!(!play_reply);
        assert!(stats.aborted);
        assert_eq!(stats.fed_samples, 0);
        assert_eq!(stats.dropped_hold_samples, hold.len());
        assert_eq!(stats.dropped_preroll_samples, preroll.len());
        assert!(spy.all_samples().is_empty());
        assert!(st.live.is_none());
        assert!(st.hold.is_empty());
        assert!(!st.holding);

        let mut diag = super::InitialAudioDiag::default();
        diag.record(stats);
        let j = diag.to_json();
        assert_eq!(j["activations"], 1);
        assert_eq!(j["aborted"], 1);
        assert_eq!(j["total_dropped_hold_ms"], 60);
        assert_eq!(j["last"]["aborted"], true);
    }

    #[test]
    fn wake_interrupt_blocks_silent_onset_and_low_confidence_echo() {
        let now = std::time::Instant::now();
        let ms = std::time::Duration::from_millis;
        // Выключено настройкой — никогда не перебиваем.
        assert!(!super::should_wake_interrupt(false, true, false, Some(now - ms(1000)), 0.99, now));
        // Плеер молчит (например, LLM ещё думает) — не глушим будущий ответ.
        assert!(!super::should_wake_interrupt(true, false, false, None, 0.99, now));
        // Недавнее пробуждение (<2.5 с) — игнорируем.
        assert!(!super::should_wake_interrupt(true, true, true, Some(now - ms(1000)), 0.99, now));
        // Первые 400 мс воспроизведения (сходимость VQE AEC на первом слове TTS) — игнорируем.
        assert!(!super::should_wake_interrupt(true, true, false, Some(now - ms(250)), 0.99, now));
        // Пограничная уверенность на фоне речи колонки (эхо) — игнорируем.
        assert!(!super::should_wake_interrupt(true, true, false, Some(now - ms(800)), 0.72, now));
        // Реальный уверенный оклик кастомной модели (например, Аянами ~0.80) после окна сходимости — перебиваем.
        assert!(super::should_wake_interrupt(true, true, false, Some(now - ms(450)), 0.80, now));
        assert!(super::should_wake_interrupt(true, true, false, Some(now - ms(800)), 0.92, now));
    }

    #[tokio::test]
    async fn play_said_clears_leds_after_finishing_when_idle() {
        let dir = std::env::temp_dir().join(format!("jarvis-say-led-{}", crate::settings::rand_hex(6)));
        std::fs::create_dir_all(&dir).unwrap();
        let store = super::Store::open(dir.join("settings.json")).unwrap();
        let host = super::Host::new(dir.clone(), crate::plugins::Hooks::default());
        let proxy = crate::vpn::Proxy::new(store.clone());
        let mic = super::Mic::new(dir.join("mic.sock"), Box::new(|| 0));
        let player = super::Player::new(Box::new(|| 40), Box::new(|| 1.0));
        let leds = super::Leds::new(Box::new(crate::settings::default_led));
        let journal = std::sync::Arc::new(super::Journal::default());
        let tools = std::sync::Arc::new(super::Tools::new(host.clone(), store.clone()));
        let (listener, _) = super::Listener::new(&dir, &store, false);
        let music = std::sync::Arc::new(crate::music::Music::default());
        let engine = super::Engine::new(
            tokio::runtime::Handle::current(),
            store,
            host,
            proxy,
            mic,
            player,
            leds.clone(),
            journal,
            tools,
            listener,
            dir.clone(),
            music,
        );

        // После озвучки из панели (st.busy == false) подсветка должна вернуться в Mode::Off.
        leds.set(super::Mode::Speaking);
        assert_eq!(leds.phase(), super::Mode::Speaking);
        engine.clear_say_leds(true);
        assert_eq!(leds.phase(), super::Mode::Off);

        // Если озвучку перебила новая активация разговора (st.busy == true), чужой Mode::Listening не сбрасываем.
        engine.st.lock().unwrap().busy = true;
        leds.set(super::Mode::Listening);
        engine.clear_say_leds(true);
        assert_eq!(leds.phase(), super::Mode::Listening);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn normalize_wake_check_pcm_boosts_quiet_voice_without_clipping_or_boosting_silence() {
        let mut silence = vec![20i16, -20];
        super::Engine::normalize_wake_check_pcm(&mut silence, 20.0);
        assert_eq!(silence, vec![20, -20]);

        let mut quiet = vec![100i16, -100];
        super::Engine::normalize_wake_check_pcm(&mut quiet, 100.0);
        assert_eq!(quiet, vec![1200, -1200]);

        let mut mid = vec![1000i16, -1000];
        super::Engine::normalize_wake_check_pcm(&mut mid, 1000.0);
        assert_eq!(mid, vec![6000, -6000]);

        let mut loud = vec![5000i16, -5000];
        super::Engine::normalize_wake_check_pcm(&mut loud, 5000.0);
        assert_eq!(loud, vec![5000, -5000]);
    }

    #[test]
    fn resolve_spotcmd_volume_intent_handles_stt_steps_rejections_and_offline_fallback() {
        use crate::tools::VolumeIntent;
        assert_eq!(
            super::Engine::resolve_spotcmd_volume_intent("тише", Some("Чуть тише.")),
            Some(VolumeIntent::Down(1))
        );
        assert_eq!(
            super::Engine::resolve_spotcmd_volume_intent("громче", Some("Немного громче.")),
            Some(VolumeIntent::Up(3))
        );
        assert_eq!(
            super::Engine::resolve_spotcmd_volume_intent("тише", Some("Стало тише.")),
            None
        );
        assert_eq!(
            super::Engine::resolve_spotcmd_volume_intent("тише", Some("")),
            None
        );
        assert_eq!(
            super::Engine::resolve_spotcmd_volume_intent("громче", None),
            Some(VolumeIntent::Up(5))
        );
        assert_eq!(
            super::Engine::resolve_spotcmd_volume_intent("тише", None),
            Some(VolumeIntent::Down(5))
        );
    }

    #[test]
    fn llm_missing_accepts_builtin_local_ollama_provider() {
        let dir = std::env::temp_dir().join("jarvis-llm-missing-test");
        let _ = std::fs::create_dir_all(&dir);
        let host = super::Host::new(dir, crate::plugins::Hooks::default());
        let s = crate::settings::Settings::default();
        let p = crate::settings::Profile {
            mode: "classic".into(),
            engine: "classic".into(),
            llm_engine: "ollama".into(),
            llm_plugin: "ollama".into(),
            ..crate::settings::Profile::default()
        };
        assert_eq!(super::llm_missing(&host, &s, &p), "");
    }
}
