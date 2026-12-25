//! CyberNotes vault CRUD, semantic search, and path validation helpers.

use super::{local_voice_url, spoken_err};
use crate::plugins::Host;
use serde_json::{Value, json};
use std::time::Duration;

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

