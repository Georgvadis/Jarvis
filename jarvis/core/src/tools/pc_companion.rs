//! PC-companion HTTP actions, clipboard sync, macros, and vision screen description.

use super::{local_voice_url, spoken_err};
use crate::{plugins::Host, settings::Store};
use serde_json::{Value, json};
use std::time::Duration;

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

pub(crate) fn pc_config(store: &Store) -> Result<(String, String), String> {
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

