//! Громкость самой колонки (0..100%): прямое и плавное управление аппаратным микшером ALSA `Master`
//! (0..255, −60..0 дБ) через постоянный процесс `alsasink` без fork `amixer` и без вмешательства Алисы.
//! Плюс ночной режим: пока ночь, громкость колонки не выше заданной.

use crate::{led::Leds, settings::Store};
use std::{
    process::Command,
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Default)]
struct Vol {
    set: Option<i64>, // целевой уровень 0..100 — пока шагаем к нему, панель показывает его
    set_at: Option<Instant>,
    busy: bool, // фоновый плавный шагатель идёт к set
    last_known: Option<i64>,
    dialog_anchor: Option<i64>, // опорная громкость на время активного диалога (защита от maind fast_command_volume)
    pre_external: Option<(i64, Instant)>, // громкость до внешнего скачка ALSA (защита от двойного сдвига в spotcmd)
    // последний прочитанный уровень 0..10 для voice_trim (не чаще раза в 3 с)
    pct: Option<f64>,
    pct_at: Option<Instant>,
    pct_busy: bool,
}

static VOL: LazyLock<Mutex<Vol>> = LazyLock::new(Mutex::default);
static VOL_GEN: AtomicU64 = AtomicU64::new(0);

pub fn volume_generation() -> u64 {
    VOL_GEN.load(Ordering::Relaxed)
}

fn recent(t: Option<Instant>, d: Duration) -> bool {
    t.is_some_and(|t| t.elapsed() < d)
}

pub fn pct_to_raw(pct: i64) -> i64 {
    ((pct.clamp(0, 100) * 255) + 50) / 100
}

pub fn raw_to_pct(raw: i64) -> i64 {
    ((raw.clamp(0, 255) * 100) + 127) / 255
}

/// Плавная косинусная кривая (ease-in-out) от `from_raw` до `to_raw` в шкале 0..255.
pub fn ramp_steps(from_raw: i64, to_raw: i64) -> Vec<i64> {
    let from = from_raw.clamp(0, 255);
    let to = to_raw.clamp(0, 255);
    if from == to {
        return Vec::new();
    }
    let delta = (to - from).abs();
    let n_steps = if delta <= 3 { delta } else { (delta / 2).clamp(6, 28) };
    let mut out = Vec::with_capacity(n_steps as usize);
    let mut prev = from;
    for i in 1..=n_steps {
        let t = i as f64 / n_steps as f64;
        let eased = 0.5 - 0.5 * (std::f64::consts::PI * t).cos();
        let val = (from as f64 + (to - from) as f64 * eased).round() as i64;
        let val = val.clamp(0, 255);
        if val != prev {
            out.push(val);
            prev = val;
        }
    }
    if out.last().copied() != Some(to) {
        out.push(to);
    }
    out
}

/// Громкость колонки 0..100 (None — неизвестна).
pub fn speaker_volume() -> Option<i64> {
    {
        let v = VOL.lock().unwrap();
        if let Some(set) = v.set
            && (v.busy || recent(v.set_at, Duration::from_secs(2)))
        {
            return Some(set);
        }
    }
    if let Some(pct) = master_percent().map(|p| p.clamp(0, 100)) {
        let mut v = VOL.lock().unwrap();
        v.last_known = Some(pct);
        v.pct = Some(pct as f64 / 10.0);
        v.pct_at = Some(Instant::now());
        return Some(pct);
    }
    VOL.lock().unwrap().last_known
}

pub fn capture_dialog_baseline() {
    if VOL.lock().unwrap().dialog_anchor.is_some() {
        return;
    }
    let cur = speaker_volume();
    let mut v = VOL.lock().unwrap();
    if v.dialog_anchor.is_none() {
        v.dialog_anchor = cur;
    }
}

pub fn clear_dialog_baseline() {
    VOL.lock().unwrap().dialog_anchor = None;
}

pub fn on_hardware_volume_key() {
    {
        let mut v = VOL.lock().unwrap();
        v.dialog_anchor = None;
        v.pre_external = None;
        v.set = None;
    }
    if let Some(pct) = master_percent().map(|p| p.clamp(0, 100)) {
        let mut v = VOL.lock().unwrap();
        v.last_known = Some(pct);
        v.pct = Some(pct as f64 / 10.0);
        v.pct_at = Some(Instant::now());
    }
}

pub fn speaker_volume_for_command() -> Option<i64> {
    if let Some(anchor) = VOL.lock().unwrap().dialog_anchor {
        return Some(anchor);
    }
    speaker_volume()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExternalVolumeAction {
    Init,
    Ignore,
    UpdatedInDialog { prev: i64, cur: i64 },
    Flash { prev: i64, cur: i64 },
}

fn decide_external_volume(
    prev: Option<i64>,
    cur: i64,
    suppressed: bool,
    in_dialog: bool,
) -> ExternalVolumeAction {
    if suppressed {
        return ExternalVolumeAction::Ignore;
    }
    let Some(prev) = prev else {
        return ExternalVolumeAction::Init;
    };
    if cur == prev {
        return ExternalVolumeAction::Ignore;
    }
    if in_dialog {
        ExternalVolumeAction::UpdatedInDialog { prev, cur }
    } else {
        ExternalVolumeAction::Flash { prev, cur }
    }
}

fn resolve_spotcmd_baseline(
    pre_external: Option<(i64, Instant)>,
    current: Option<i64>,
    now: Instant,
) -> Option<i64> {
    if let Some((prev, at)) = pre_external
        && now.saturating_duration_since(at) < Duration::from_millis(1500)
    {
        return Some(prev);
    }
    current
}

pub fn speaker_volume_for_spotcmd() -> Option<i64> {
    let pre = {
        let mut v = VOL.lock().unwrap();
        if let Some(anchor) = v.dialog_anchor {
            return Some(anchor);
        }
        v.pre_external.take()
    };
    let now = Instant::now();
    if let Some(prev) = resolve_spotcmd_baseline(pre, None, now) {
        return Some(prev);
    }
    speaker_volume()
}

#[cfg_attr(not(test), allow(dead_code))]
const MARKER: &str = "Changed volume to ";

/// Последняя строка «Changed volume to X» (ищем с конца, без регулярки): уровень 0..10 с половинками и время строки.
#[cfg_attr(not(test), allow(dead_code))]
pub fn parse_volume_line(b: &str) -> (Option<f64>, String) {
    let Some(i) = b.rfind(MARKER) else { return (None, String::new()) };
    let num = &b[i + MARKER.len()..];
    let num = &num[..num.find(['\r', '\n', ' ']).unwrap_or(num.len())];
    let Ok(v) = num.parse::<f64>() else { return (None, String::new()) };
    if !(0.0..=1.001).contains(&v) {
        return (None, String::new());
    }
    let line = &b[b[..i].rfind('\n').map_or(0, |j| j + 1)..i];
    // метка вида [2026-11-17 03:14:57.123]
    let stamp = line
        .split('[')
        .filter_map(|s| s.split(']').next())
        .find(|s| s.len() >= 19 && s.as_bytes()[4] == b'-' && s.as_bytes()[10] == b' ' && s[..4].bytes().all(|c| c.is_ascii_digit()))
        .unwrap_or("")
        .to_string();
    (Some((v * 20.0).round() / 2.0), stamp) // 0.55 → 5.5
}

struct MixerProc {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    stdout: std::io::BufReader<std::process::ChildStdout>,
}

impl Drop for MixerProc {
    fn drop(&mut self) {
        use std::io::Write;
        let _ = self.stdin.write_all(&[b'Q', 0, 0, 0, 0]);
        let _ = self.stdin.flush();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

static MIXER_HELPER: LazyLock<Mutex<Option<MixerProc>>> = LazyLock::new(Mutex::default);

fn alsasink_cmd(op: u8, arg: u8, prefix: &str) -> Option<String> {
    use std::io::{BufRead, Write};
    use std::process::Stdio;
    let mut guard = MIXER_HELPER.lock().ok()?;
    for _ in 0..2 {
        if guard.is_none() {
            let path = crate::audio::alsasink_path()?;
            let mut child = Command::new(path)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .ok()?;
            let stdin = child.stdin.take()?;
            let stdout = std::io::BufReader::new(child.stdout.take()?);
            *guard = Some(MixerProc { child, stdin, stdout });
        }
        if let Some(m) = guard.as_mut() {
            let mut line = String::new();
            let ok = m.stdin.write_all(&[op, arg, 0, 0, 0]).is_ok()
                && m.stdin.flush().is_ok()
                && m.stdout.read_line(&mut line).ok().is_some_and(|n| n > 0);
            if ok {
                let trimmed = line.trim();
                if prefix.is_empty() {
                    return Some(trimmed.to_string());
                }
                return trimmed.strip_prefix(prefix).map(|rest| rest.trim().to_string());
            }
            *guard = None;
        }
    }
    None
}

fn master_percent_alsasink() -> Option<i64> {
    let val = alsasink_cmd(b'V', 0, "VOL ")?.parse::<i64>().ok()?;
    (val >= 0).then_some(val)
}

fn master_raw_alsasink() -> Option<i64> {
    let val = alsasink_cmd(b'R', 0, "RAW ")?.parse::<i64>().ok()?;
    (val >= 0).then_some(val)
}

fn set_master_raw_alsasink(raw: i64) -> bool {
    let arg = raw.clamp(0, 255) as u8;
    alsasink_cmd(b'S', arg, "").is_some_and(|s| s == "OK")
}

/// Регулятор Master в процентах (через постоянный `alsasink` без fork `amixer`, с откатом на `amixer`).
fn master_percent() -> Option<i64> {
    if let Some(p) = master_percent_alsasink() {
        return Some(p);
    }
    // -c 0 — сразу карта колонки: без него amixer разбирает весь конфиг ALSA и во время музыки думает 2+ с
    let out = Command::new("amixer").args(["-c", "0", "sget", "Master"]).output().ok().filter(|o| o.status.success());
    let out = out.or_else(|| Command::new("amixer").args(["sget", "Master"]).output().ok())?;
    let s = String::from_utf8_lossy(&out.stdout);
    let i = s.find('[')?;
    let rest = &s[i + 1..];
    let j = rest.find("%]")?;
    rest[..j].parse().ok()
}

fn master_raw() -> Option<i64> {
    master_raw_alsasink().or_else(|| master_percent().map(pct_to_raw))
}

fn set_master_raw(raw: i64) -> Result<(), String> {
    let raw = raw.clamp(0, 255);
    if set_master_raw_alsasink(raw) {
        return Ok(());
    }
    let pct_arg = format!("{}%", raw_to_pct(raw));
    let out = Command::new("amixer")
        .args(["-c", "0", "sset", "Master", &pct_arg])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .or_else(|| Command::new("amixer").args(["sset", "Master", &pct_arg]).output().ok().filter(|o| o.status.success()));
    if out.is_some() {
        Ok(())
    } else {
        Err("Не удалось выставить громкость через ALSA".into())
    }
}

/// Плавно выставить громкость колонки (0..100%). Сразу возвращается: фоновый поток
/// шагает по косинусной кривой в ALSA Master; частые сдвиги в панели плавно перенацеливаются.
pub fn set_speaker_volume(pct: i64) -> Result<(), String> {
    if master_raw().is_none() {
        return Err("Не удалось обратиться к микшеру колонки".into());
    }
    let start = {
        let clamped = pct.clamp(0, 100);
        let mut v = VOL.lock().unwrap();
        v.set = Some(clamped);
        v.last_known = Some(clamped);
        v.pre_external = None;
        if v.dialog_anchor.is_some() {
            v.dialog_anchor = Some(clamped);
        }
        v.set_at = Some(Instant::now());
        v.pct = Some(clamped as f64 / 10.0);
        v.pct_at = Some(Instant::now());
        let start = !v.busy;
        v.busy = true;
        start
    };
    VOL_GEN.fetch_add(1, Ordering::Relaxed);
    if start {
        std::thread::spawn(ramp_worker);
    }
    Ok(())
}

pub fn set_alice_volume(pct: i64) -> Result<(), String> {
    set_speaker_volume(pct)
}

/// Если аппаратная громкость колонки равна 0, поднимаем её до минимально слышимого уровня (20 ночью / 30 днём),
/// чтобы голос ассистента не пропадал впустую.
pub fn ensure_audible_for_voice(night: bool) -> Option<i64> {
    if speaker_volume() != Some(0) {
        return None;
    }
    let floor = if night { 20 } else { 30 };
    if set_speaker_volume(floor).is_err() {
        return None;
    }
    for _ in 0..9 {
        std::thread::sleep(Duration::from_millis(50));
        if !VOL.lock().unwrap().busy {
            break;
        }
    }
    Some(floor)
}

fn finish() -> i64 {
    let mut v = VOL.lock().unwrap();
    v.busy = false;
    v.set_at = Some(Instant::now());
    let pct = v.set.unwrap_or(0);
    v.last_known = Some(pct);
    v.pct = Some(pct as f64 / 10.0);
    v.pct_at = Some(Instant::now());
    VOL_GEN.fetch_add(1, Ordering::Relaxed);
    pct
}

fn ramp_worker() {
    let mut cur_raw = master_raw().unwrap_or_else(|| pct_to_raw(VOL.lock().unwrap().last_known.unwrap_or(40)));
    for _ in 0..64 {
        let target_pct = VOL.lock().unwrap().set.unwrap_or(0).clamp(0, 100);
        let target_raw = pct_to_raw(target_pct);
        if cur_raw == target_raw {
            finish();
            return;
        }
        let steps = ramp_steps(cur_raw, target_raw);
        for step_raw in steps {
            if VOL.lock().unwrap().set.unwrap_or(0).clamp(0, 100) != target_pct {
                break;
            }
            if let Err(e) = set_master_raw(step_raw) {
                log::warn!("громкость ALSA: {e}");
                finish();
                return;
            }
            cur_raw = step_raw;
            if cur_raw != target_raw {
                std::thread::sleep(Duration::from_millis(12));
            }
        }
    }
    finish();
}

// Голос Джарвиса идёт через тот же регулятор Master, что и Алиса, но сам ещё усилен, чтобы его было слышно
// на тихой колонке. Выше уровня 3 каждый уровень колонки снимает 2 дБ усиления: на 10 — примерно как Алиса.
const TRIM_FROM: f64 = 3.0;
const TRIM_STEP: f64 = 2.0;

/// Множитель громкости голоса при громкости колонки level (0..10).
pub fn voice_trim(level: f64) -> f64 {
    let cut = (level - TRIM_FROM).max(0.0) * TRIM_STEP;
    10f64.powf(-cut / 20.0)
}

/// Громкость колонки 0..10 для поправки голоса: читается в фоне не чаще раза в 3 с — звук не ждёт amixer.
pub fn speaker_level() -> f64 {
    let mut v = VOL.lock().unwrap();
    if let Some(set) = v.set
        && (v.busy || recent(v.set_at, Duration::from_secs(4)))
    {
        return set as f64 / 10.0;
    }
    if !recent(v.pct_at, Duration::from_secs(3)) && !v.pct_busy {
        v.pct_busy = true;
        std::thread::spawn(|| {
            let p = master_percent();
            let mut v = VOL.lock().unwrap();
            if let Some(p) = p {
                v.pct = Some(p as f64 / 10.0);
            }
            v.pct_at = Some(Instant::now());
            v.pct_busy = false;
        });
    }
    v.pct.unwrap_or(TRIM_FROM) // ещё не знаем — без поправки
}

/// Ночью громкость колонки (Алиса, музыка) не выше заданной.
pub fn night_cap(store: &Store) {
    let (night, cap) = store.with(|s| (s.is_night(), s.night.speaker));
    if !night {
        return;
    }
    let Some(v) = speaker_volume() else { return };
    if v <= cap {
        return;
    }
    if let Err(e) = set_alice_volume(cap) {
        log::info!("ночной режим: громкость: {e}");
        return;
    }
    log::info!("ночной режим: громкость колонки {v} → {cap}");
}

/// Следить за ночью раз в минуту; на переходе день↔ночь перенастроить кольцо.
pub fn watch_night(store: Store, leds: std::sync::Arc<Leds>) {
    tokio::spawn(async move {
        let mut was = false;
        loop {
            let night = store.is_night();
            if night != was {
                was = night;
                leds.configure(&store.led_for());
                if night {
                    let (from, to) = store.with(|s| (s.night.from.clone(), s.night.to.clone()));
                    log::info!("ночной режим: начался ({from}–{to})");
                }
            }
            if night {
                let s = store.clone();
                let _ = tokio::task::spawn_blocking(move || night_cap(&s)).await;
            }
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
}

/// Отслеживать внешние изменения аппаратного регулятора ALSA `Master` (`maind`, кнопки, приложение,
/// Bluetooth), чтобы сразу показать громкость `U XX` на табло и синхронизировать панель без fork `amixer`.
pub fn watch_external_volume(store: Store, leds: std::sync::Arc<Leds>) {
    if crate::audio::alsasink_path().is_none() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("vol-watch".into())
        .stack_size(128 * 1024)
        .spawn(move || {
            let mut last_observed: Option<i64> = None;
            loop {
                {
                    let v = VOL.lock().unwrap();
                    let suppressed = v.busy || recent(v.set_at, Duration::from_millis(400));
                    if suppressed {
                        if let Some(s) = v.set {
                            last_observed = Some(s);
                        }
                        drop(v);
                        std::thread::sleep(Duration::from_millis(200));
                        continue;
                    }
                }
                let Some(cur) = master_percent_alsasink().map(|p| p.clamp(0, 100)) else {
                    std::thread::sleep(Duration::from_millis(200));
                    continue;
                };
                let flash_info = {
                    let mut v = VOL.lock().unwrap();
                    let suppressed = v.busy || recent(v.set_at, Duration::from_millis(400));
                    let in_dialog = v.dialog_anchor.is_some();
                    match decide_external_volume(last_observed, cur, suppressed, in_dialog) {
                        ExternalVolumeAction::Init => {
                            last_observed = Some(cur);
                            v.last_known = Some(cur);
                            v.pct = Some(cur as f64 / 10.0);
                            v.pct_at = Some(Instant::now());
                            None
                        }
                        ExternalVolumeAction::Ignore => {
                            if suppressed && let Some(s) = v.set {
                                last_observed = Some(s);
                            }
                            None
                        }
                        ExternalVolumeAction::UpdatedInDialog { prev, cur } => {
                            last_observed = Some(cur);
                            v.pre_external = Some((prev, Instant::now()));
                            v.last_known = Some(cur);
                            v.pct = Some(cur as f64 / 10.0);
                            v.pct_at = Some(Instant::now());
                            VOL_GEN.fetch_add(1, Ordering::Relaxed);
                            None
                        }
                        ExternalVolumeAction::Flash { prev, cur } => {
                            last_observed = Some(cur);
                            v.pre_external = Some((prev, Instant::now()));
                            v.set = None;
                            v.last_known = Some(cur);
                            v.pct = Some(cur as f64 / 10.0);
                            v.pct_at = Some(Instant::now());
                            VOL_GEN.fetch_add(1, Ordering::Relaxed);
                            Some((prev, cur))
                        }
                    }
                };
                if let Some((prev, cur)) = flash_info {
                    log::info!("громкость колонки: внешнее изменение {prev} → {cur}/100");
                    leds.flash_clock_volume(cur, store.is_night());
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_line() {
        let log = "x\n[2026-11-17 03:14:57.123] glagol: Changed volume to 0.55 by user\n[2026-11-17 03:15:00] other\n";
        let (v, stamp) = parse_volume_line(log);
        assert_eq!(v, Some(5.5));
        assert_eq!(stamp, "2026-11-17 03:14:57.123");
        assert_eq!(parse_volume_line("Changed volume to 1.7\n").0, None);
        assert!((voice_trim(3.0) - 1.0).abs() < 1e-9 && voice_trim(10.0) < 0.2);
    }

    #[test]
    fn pct_raw_roundtrip_all_0_to_100() {
        for pct in 0..=100 {
            let raw = pct_to_raw(pct);
            assert!((0..=255).contains(&raw));
            assert_eq!(raw_to_pct(raw), pct, "roundtrip failed for {pct}");
        }
        assert_eq!(pct_to_raw(21), 54);
        assert_eq!(pct_to_raw(23), 59);
        assert_eq!(pct_to_raw(100), 255);
    }

    #[test]
    fn ramp_steps_are_monotonic_smooth_and_exact() {
        assert!(ramp_steps(50, 50).is_empty());

        let up = ramp_steps(0, 100);
        assert!(up.len() >= 6 && up.len() <= 28);
        assert_eq!(up.last().copied(), Some(100));
        assert!(up.windows(2).all(|w| w[0] < w[1]));

        let down = ramp_steps(200, 54);
        assert_eq!(down.last().copied(), Some(54));
        assert!(down.windows(2).all(|w| w[0] > w[1]));

        let tiny = ramp_steps(54, 56);
        assert_eq!(tiny, vec![55, 56]);
    }

    #[test]
    fn dialog_anchor_preserves_baseline_and_resets_on_clear() {
        {
            let mut v = VOL.lock().unwrap();
            v.dialog_anchor = Some(40);
        }
        assert_eq!(speaker_volume_for_command(), Some(40));
        clear_dialog_baseline();
        assert!(VOL.lock().unwrap().dialog_anchor.is_none());
    }

    #[test]
    fn external_volume_decision_cases() {
        assert_eq!(decide_external_volume(None, 40, false, false), ExternalVolumeAction::Init);
        assert_eq!(decide_external_volume(Some(40), 50, true, false), ExternalVolumeAction::Ignore);
        assert_eq!(decide_external_volume(Some(40), 40, false, false), ExternalVolumeAction::Ignore);
        assert_eq!(
            decide_external_volume(Some(40), 50, false, true),
            ExternalVolumeAction::UpdatedInDialog { prev: 40, cur: 50 }
        );
        assert_eq!(
            decide_external_volume(Some(40), 50, false, false),
            ExternalVolumeAction::Flash { prev: 40, cur: 50 }
        );
    }

    #[test]
    fn spotcmd_baseline_uses_recent_pre_external_and_expires() {
        let now = Instant::now();
        let fresh = Some((40, now - Duration::from_millis(500)));
        assert_eq!(resolve_spotcmd_baseline(fresh, Some(50), now), Some(40));

        let expired = Some((40, now - Duration::from_millis(2000)));
        assert_eq!(resolve_spotcmd_baseline(expired, Some(50), now), Some(50));
        assert_eq!(resolve_spotcmd_baseline(None, Some(50), now), Some(50));
    }
}
