//! Shared TTS disk cache helpers (bounded LRU-like PCM cache in `/tmp/jarvisd/tts_cache`).

use sha2::{Digest, Sha256};
use std::path::PathBuf;

pub fn tts_cache_key(provider: &str, voice: &str, model: &str, emotion: &str, text: &str) -> String {
    let mut h = Sha256::new();
    h.update(provider.as_bytes());
    h.update(b"|");
    h.update(voice.as_bytes());
    h.update(b"|");
    h.update(model.as_bytes());
    h.update(b"|");
    h.update(emotion.as_bytes());
    h.update(b"|");
    h.update(text.trim().to_lowercase().as_bytes());
    hex::encode(&h.finalize()[..12])
}

pub fn tts_cache_dir() -> PathBuf {
    PathBuf::from("/tmp/jarvisd/tts_cache")
}

pub fn tts_cache_get(key: &str) -> Option<Vec<i16>> {
    let bytes = std::fs::read(tts_cache_dir().join(format!("{key}.pcm"))).ok()?;
    if bytes.is_empty() || bytes.len() % 2 != 0 {
        return None;
    }
    Some(bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect())
}

pub fn tts_cache_put(key: &str, samples: &[i16]) {
    const MAX_FILES: usize = 48;
    const MAX_TOTAL_BYTES: u64 = 3 * 1024 * 1024;
    if samples.is_empty() || samples.len() > 24000 * 6 {
        return;
    }
    let dir = tts_cache_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let mut entries: Vec<(std::time::SystemTime, u64, PathBuf)> = Vec::new();
    let mut total_bytes: u64 = 0;
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for ent in rd.flatten() {
            let path = ent.path();
            if path.extension().and_then(|e| e.to_str()) != Some("pcm") {
                continue;
            }
            if let Ok(meta) = ent.metadata() {
                let len = meta.len();
                let mtime = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
                total_bytes = total_bytes.saturating_add(len);
                entries.push((mtime, len, path));
            }
        }
    }
    let new_bytes = (samples.len() * 2) as u64;
    if entries.len() >= MAX_FILES || total_bytes.saturating_add(new_bytes) > MAX_TOTAL_BYTES {
        entries.sort_by_key(|(mtime, _, _)| *mtime);
        let mut count = entries.len();
        for (_, len, path) in entries {
            if count < MAX_FILES && total_bytes.saturating_add(new_bytes) <= MAX_TOTAL_BYTES {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                count = count.saturating_sub(1);
                total_bytes = total_bytes.saturating_sub(len);
            }
        }
    }
    let mut bytes = Vec::with_capacity(samples.len() * 2);
    for &s in samples {
        bytes.extend_from_slice(&s.to_le_bytes());
    }
    let tmp = dir.join(format!("{key}.{}.tmp", crate::settings::rand_hex(4)));
    let dst = dir.join(format!("{key}.pcm"));
    if std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(&tmp, &dst).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}
