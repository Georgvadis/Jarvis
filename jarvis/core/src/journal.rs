//! Журнал последних реплик (в памяти) и короткая история диалога для контекста следующего разговора.

use serde::Serialize;
use std::{
    collections::VecDeque,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, Default, Serialize)]
pub struct Turn {
    pub id: i64,
    pub ts: f64,
    pub text: String,
    pub answer: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub audio_s: f64,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub live: bool,
    pub route: String,
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stt_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub llm_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tts_ms: Option<u64>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub error: String,
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub spoken_ms: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub profile: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub path: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub filler: String,
}

fn is_zero_u64(v: &u64) -> bool {
    *v == 0
}

const TRACE_FILE: &str = "/tmp/jarvisd/voice_trace.jsonl";
const TRACE_MAX_BYTES: u64 = 200 * 1024;

/// Дописывает реплику строкой JSON; при разрастании файла выполняет O(1) ротацию в `.jsonl.1` без чтения файла в RAM.
fn append_trace_file(path: &std::path::Path, turn: &Turn) {
    use std::io::Write;
    let Some(dir) = path.parent() else { return };
    if !dir.exists() {
        return;
    }
    let Ok(line) = serde_json::to_string(turn) else { return };
    if std::fs::metadata(path).map(|m| m.len() > TRACE_MAX_BYTES).unwrap_or(false) {
        let backup = path.with_extension("jsonl.1");
        let _ = std::fs::rename(path, backup);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{line}");
    }
}

fn clip(s: &str, n: usize) -> String {
    let mut out: String = s.chars().take(n).collect();
    if s.chars().count() > n {
        out.push('…');
    }
    out
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

pub fn now_s() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as f64 / 1000.0).unwrap_or(0.0)
}

#[derive(Default)]
struct St {
    items: VecDeque<Turn>, // новые — в начале
    next: i64,
    history: VecDeque<Turn>,
}

#[derive(Default)]
pub struct Journal {
    st: Mutex<St>,
    /// Реплика закончилась (общий чат ChatGPT, память).
    pub on_remember: Mutex<Option<Box<dyn Fn(Turn) + Send + Sync>>>,
}

impl Journal {
    pub fn new_turn(&self, route: &str, model: &str) -> i64 {
        let mut st = crate::sync_util::lock_or_recover(&self.st);
        st.next += 1;
        let id = st.next;
        st.items.push_front(Turn { id, ts: now_s(), route: route.into(), model: model.into(), ..Default::default() });
        st.items.truncate(100);
        drop(st);
        crate::event_bus::wake();
        id
    }

    pub fn update(&self, id: i64, f: impl FnOnce(&mut Turn)) {
        if id == 0 {
            return;
        }
        let mut st = crate::sync_util::lock_or_recover(&self.st);
        if let Some(t) = st.items.iter_mut().find(|t| t.id == id) {
            f(t);
        }
        drop(st);
        crate::event_bus::wake();
    }

    pub fn get(&self, id: i64) -> Option<Turn> {
        crate::sync_util::lock_or_recover(&self.st).items.iter().find(|t| t.id == id).cloned()
    }

    pub fn remember(&self, id: i64) {
        let done = {
            let mut st = crate::sync_util::lock_or_recover(&self.st);
            let Some(t) = st.items.iter().find(|t| t.id == id).cloned() else { return };
            if t.text.is_empty() && t.answer.is_empty() {
                return;
            }
            st.history.push_back(t.clone());
            while st.history.len() > 12 {
                st.history.pop_front();
            }
            t
        };
        append_trace_file(std::path::Path::new(TRACE_FILE), &done);
        log::info!(
            "trace: [{}] path={} spoken={}ms stt={:?} llm={:?} tts={:?} | user=«{}» -> answer=«{}»",
            done.profile,
            if done.path.is_empty() { &done.route } else { &done.path },
            done.spoken_ms,
            done.stt_ms,
            done.llm_ms,
            done.tts_ms,
            clip(&done.text, 120),
            clip(&done.answer, 120)
        );
        if let Some(h) = crate::sync_util::lock_or_recover(&self.on_remember).as_ref() {
            h(done);
        }
        crate::event_bus::wake();
    }

    /// Реплики за последние 30 минут.
    pub fn history(&self) -> Vec<Turn> {
        let now = now_s();
        crate::sync_util::lock_or_recover(&self.st).history.iter().filter(|t| now - t.ts < 1800.0).cloned().collect()
    }

    pub fn items(&self, limit: usize) -> Vec<Turn> {
        crate::sync_util::lock_or_recover(&self.st).items.iter().take(limit).cloned().collect()
    }

    /// Реплика, выполненная без разговора с моделью (стоп, команда Алисе, умный дом).
    pub fn note(&self, route: &str, text: &str, answer: &str) {
        self.note_with_profile(route, "", text, answer);
    }

    /// Реплика без разговора с моделью с явной атрибуцией активного профиля.
    pub fn note_with_profile(&self, route: &str, profile: &str, text: &str, answer: &str) {
        let id = self.new_turn(route, "");
        self.update(id, |t| {
            t.text = text.into();
            t.answer = answer.into();
            if !profile.trim().is_empty() {
                t.profile = profile.trim().into();
            }
        });
        self.remember(id);
    }

    /// Ошибка без разговора (нет ключа и т. п.).
    pub fn fail(&self, msg: &str) {
        let id = self.new_turn("Джарвис", "");
        self.update(id, |t| t.error = msg.into());
        log::info!("{msg}");
    }

    /// Очистить ленту чата в веб-панели (постоянная память не затрагивается).
    pub fn clear(&self) {
        crate::sync_util::lock_or_recover(&self.st).items.clear();
        crate::event_bus::wake();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trace_file_is_valid_jsonl_and_trims() {
        let dir = std::env::temp_dir().join(format!("jarvis-trace-{}", crate::settings::rand_hex(6)));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("voice_trace.jsonl");
        let turn = Turn {
            id: 1,
            text: "включи музыку".into(),
            answer: "Включаю".into(),
            spoken_ms: 900,
            profile: "Рюк".into(),
            path: "direct_music".into(),
            filler: "Секунду…".into(),
            ..Default::default()
        };
        append_trace_file(&path, &turn);
        let v: serde_json::Value = serde_json::from_str(std::fs::read_to_string(&path).unwrap().lines().next().unwrap()).unwrap();
        assert_eq!(v["spoken_ms"], 900);
        assert_eq!(v["profile"], "Рюк");
        assert_eq!(v["path"], "direct_music");
        assert_eq!(v["filler"], "Секунду…");
        let big = Turn { answer: "я".repeat(2000), ..Default::default() };
        for _ in 0..200 {
            append_trace_file(&path, &big);
        }
        assert!(path.with_extension("jsonl.1").exists(), "expected O(1) rotated backup file");
        assert!(std::fs::read_to_string(&path).unwrap().lines().count() <= 105);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
