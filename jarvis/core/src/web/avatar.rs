//! HTTP routes for 3D avatar animations catalog/files and client animation telemetry logs.

use super::{App, reply, talk::local_voice_server};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use std::time::Duration;

fn valid_anim_filename(name: &str) -> bool {
    if name.is_empty() || name.len() > 120 || name.contains("..") || name.contains('/') || name.contains('\\') {
        return false;
    }
    let low = name.to_lowercase();
    (low.ends_with(".fbx") || low.ends_with(".vrma"))
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ' ' | '(' | ')'))
}

pub async fn avatar_animations_list(State(app): State<App>) -> Response {
    let url = format!("{}/animations", local_voice_server(&app));
    let empty = json!({"items": [], "by_tag": {}});
    match crate::net::direct().get(&url).timeout(Duration::from_secs(5)).send().await {
        Ok(resp) if resp.status().is_success() => {
            let val: Value = resp.json().await.unwrap_or_else(|_| empty.clone());
            reply(StatusCode::OK, val)
        }
        _ => reply(StatusCode::OK, empty),
    }
}

pub async fn avatar_animation_file(State(app): State<App>, Path(name): Path<String>) -> Response {
    if !valid_anim_filename(&name) {
        return super::bad("Неверное имя файла анимации");
    }
    let encoded: String = name.replace(' ', "%20");
    let url = format!("{}/animations/{encoded}", local_voice_server(&app));
    match crate::net::direct().get(&url).timeout(Duration::from_secs(20)).send().await {
        Ok(resp) if resp.status().is_success() => match resp.bytes().await {
            Ok(bytes) => {
                let mut headers = axum::http::HeaderMap::new();
                headers.insert(axum::http::header::CONTENT_TYPE, axum::http::HeaderValue::from_static("application/octet-stream"));
                headers.insert(axum::http::header::CACHE_CONTROL, axum::http::HeaderValue::from_static("public, max-age=3600"));
                (StatusCode::OK, headers, bytes).into_response()
            }
            Err(e) => super::bad(format!("Ошибка чтения анимации: {e}")),
        },
        Ok(resp) => (
            StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY),
            "Анимация не найдена",
        ).into_response(),
        Err(e) => super::bad(format!("Сервер анимаций недоступен: {e}")),
    }
}

pub async fn avatar_log_post(State(app): State<App>, axum::Json(body): axum::Json<Value>) -> Response {
    let url = format!("{}/avatar/log", local_voice_server(&app));
    match crate::net::direct().post(&url).json(&body).timeout(Duration::from_secs(4)).send().await {
        Ok(resp) if resp.status().is_success() => reply(StatusCode::OK, json!({"ok": true})),
        _ => reply(StatusCode::OK, json!({"ok": false})),
    }
}

pub async fn avatar_log_get(State(app): State<App>) -> Response {
    let url = format!("{}/avatar/log?limit=150", local_voice_server(&app));
    let empty = json!({"events": [], "total": 0});
    match crate::net::direct().get(&url).timeout(Duration::from_secs(5)).send().await {
        Ok(resp) if resp.status().is_success() => {
            let val: Value = resp.json().await.unwrap_or_else(|_| empty.clone());
            reply(StatusCode::OK, val)
        }
        _ => reply(StatusCode::OK, empty),
    }
}
