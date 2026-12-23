use super::{App, bad, reply};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::Response,
};
use serde_json::{Value, json};
use std::collections::HashMap;

pub async fn get(State(app): State<App>) -> Json<Value> {
    Json(app.engine.music.snapshot(&app.plugins).await)
}

pub async fn post(State(app): State<App>, Json(v): Json<Value>) -> Response {
    let action = v["action"].as_str().unwrap_or("");
    let query = v["query"].as_str().unwrap_or("").trim();
    let (op, args) = match action {
        "play" | "queue" if query.is_empty() => return bad("Что включить?"),
        "play" => ("play", json!({"query":query})),
        "id" if !query.is_empty() => (
            "play_id",
            json!({"id":query,"title":v["title"],"author":v["author"]}),
        ),
        "queue" => (
            "enqueue",
            json!({"query":query,"title":v["title"],"author":v["author"]}),
        ),
        "like" | "unlike" => (
            "like",
            json!({
                "id": v["id"],
                "liked": action == "like",
                "title": v["title"],
                "author": v["author"]
            }),
        ),
        "liked" => (
            "play_liked",
            json!({
                "index": v.get("index").and_then(Value::as_u64),
                "shuffle": v["shuffle"] == true,
                "queue": v["queue"] == true
            }),
        ),
        "playlist" => {
            let id = v["id"].as_str().unwrap_or("").trim();
            if id.is_empty() && query.is_empty() {
                return bad("Укажите плейлист");
            }
            (
                "play_playlist",
                json!({
                    "id": id,
                    "query": query,
                    "index": v.get("index").and_then(Value::as_u64),
                    "shuffle": v["shuffle"] == true,
                    "queue": v["queue"] == true
                }),
            )
        }
        "tracks" => {
            let Some(arr) = v["tracks"].as_array().filter(|a| !a.is_empty()) else {
                return bad("Нет треков для воспроизведения");
            };
            (
                "play_tracks",
                json!({
                    "tracks": arr,
                    "shuffle": v["shuffle"] == true,
                    "queue": v["queue"] == true
                }),
            )
        }
        "wave" => (
            "play_wave",
            json!({
                "mood": v["mood"].as_str().unwrap_or("").trim(),
                "fresh": v["fresh"] == true,
                "queue": v["queue"] == true
            }),
        ),
        "pause" | "resume" | "next" | "prev" | "stop" => (action, Value::Null),
        "seek" => match v["sec"].as_f64().filter(|s| s.is_finite() && *s >= 0.0) {
            Some(sec) => ("seek", json!({"delta":sec,"abs":true})),
            None => return bad("Неверная позиция"),
        },
        "unqueue" => match v["index"].as_u64() {
            Some(i) => ("unqueue", json!({"index":i})),
            None => return bad("Неверный номер в очереди"),
        },
        "repeat" => match v["on"].as_bool() {
            Some(on) => ("repeat", json!({"on": on})),
            None => return bad("Нужно указать on"),
        },
        "radio" => {
            let Some(on) = v["on"].as_bool() else {
                return bad("Нужно указать on");
            };
            if let Err(e) = app.store.update(|s| -> Result<(), std::io::Error> {
                s.radio_off = !on;
                Ok(())
            }) {
                return bad(e.to_string());
            }
            return reply(
                StatusCode::OK,
                app.engine.music.snapshot(&app.plugins).await,
            );
        }
        _ => return bad("Неизвестная команда"),
    };
    match app.engine.music.transport(&app.plugins, op, args).await {
        Ok(_) => reply(
            StatusCode::OK,
            app.engine.music.snapshot(&app.plugins).await,
        ),
        Err(e) => bad(e),
    }
}

pub async fn youtube_state(app: &App) -> Value {
    let plugin = app.plugins.provider("youtube").is_ok();
    if !plugin {
        return json!({"plugin":false});
    }
    let mut state = app.engine.music.call(&app.plugins, "account", Value::Null).await
        .unwrap_or_else(|_| json!({}));
    if !state.is_object() {
        state = json!({});
    }
    state["plugin"] = true.into();
    state
}

async fn youtube_op(app: App, op: &str, args: Value) -> Response {
    match app.engine.music.call(&app.plugins, op, args).await {
        Ok(_) => reply(StatusCode::OK, youtube_state(&app).await),
        Err(error) => bad(error),
    }
}

pub async fn set_cookies(State(app): State<App>, Json(value): Json<Value>) -> Response {
    let Some(cookies) = value["cookies"].as_str().filter(|v| !v.is_empty() && v.len() <= 200 << 10) else {
        return bad("Нужен файл cookies.txt (до 200 КБ)");
    };
    youtube_op(app, "cookies_set", json!({"cookies":cookies})).await
}

pub async fn clear_cookies(State(app): State<App>) -> Response {
    youtube_op(app, "cookies_clear", Value::Null).await
}

pub async fn youtube_login(State(app): State<App>) -> Response {
    youtube_op(app, "account_begin", Value::Null).await
}

pub async fn youtube_logout(State(app): State<App>) -> Response {
    youtube_op(app, "account_logout", Value::Null).await
}

pub async fn youtube_library(
    State(app): State<App>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let refresh = q.get("refresh").is_some_and(|v| v == "1" || v == "true");
    match app
        .engine
        .music
        .call(&app.plugins, "library", json!({"refresh": refresh}))
        .await
    {
        Ok(value) => reply(StatusCode::OK, value),
        Err(error) => bad(error),
    }
}

pub async fn youtube_home(
    State(app): State<App>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let refresh = q.get("refresh").is_some_and(|v| v == "1" || v == "true");
    let continuation = q.get("continuation").map(String::as_str).unwrap_or("");
    match app
        .engine
        .music
        .call(
            &app.plugins,
            "home",
            json!({"continuation": continuation, "refresh": refresh}),
        )
        .await
    {
        Ok(value) => reply(StatusCode::OK, value),
        Err(error) => bad(error),
    }
}

pub async fn youtube_explore(
    State(app): State<App>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let refresh = q.get("refresh").is_some_and(|v| v == "1" || v == "true");
    let params = q.get("params").map(String::as_str).unwrap_or("");
    match app
        .engine
        .music
        .call(
            &app.plugins,
            "explore",
            json!({"params": params, "refresh": refresh}),
        )
        .await
    {
        Ok(value) => reply(StatusCode::OK, value),
        Err(error) => bad(error),
    }
}

pub async fn youtube_artist(
    State(app): State<App>,
    Path(id): Path<String>,
) -> Response {
    match app
        .engine
        .music
        .call(&app.plugins, "artist", json!({"id": id}))
        .await
    {
        Ok(value) => reply(StatusCode::OK, value),
        Err(error) => bad(error),
    }
}

pub async fn youtube_catalog(
    State(app): State<App>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let refresh = q.get("refresh").is_some_and(|v| v == "1" || v == "true");
    let mood = q.get("mood").map(String::as_str).unwrap_or("wave");
    match app
        .engine
        .music
        .call(
            &app.plugins,
            "catalog",
            json!({"mood": mood, "refresh": refresh}),
        )
        .await
    {
        Ok(value) => reply(StatusCode::OK, value),
        Err(error) => bad(error),
    }
}

pub async fn youtube_suggest(
    State(app): State<App>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let query = q.get("q").map(String::as_str).unwrap_or("");
    match app
        .engine
        .music
        .call(&app.plugins, "suggest", json!({"query": query}))
        .await
    {
        Ok(value) => reply(StatusCode::OK, value),
        Err(error) => bad(error),
    }
}

pub async fn youtube_related(
    State(app): State<App>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let id = q.get("id").map(String::as_str).unwrap_or("");
    match app
        .engine
        .music
        .call(&app.plugins, "similar", json!({"id": id}))
        .await
    {
        Ok(value) => reply(StatusCode::OK, value),
        Err(error) => bad(error),
    }
}

pub async fn youtube_mix(
    State(app): State<App>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let exclude: Vec<&str> = q
        .get("exclude")
        .map(|s| s.split(',').map(str::trim).filter(|id| !id.is_empty()).take(100).collect())
        .unwrap_or_default();
    let args = json!({
        "genre": q.get("genre").map(String::as_str).unwrap_or(""),
        "mood": q.get("mood").map(String::as_str).unwrap_or(""),
        "novelty": q.get("novelty").map(String::as_str).unwrap_or("mix"),
        "from_likes": q.get("from_likes").is_some_and(|v| v == "1" || v == "true"),
        "exclude_ids": exclude,
    });
    match app.engine.music.call(&app.plugins, "mix", args).await {
        Ok(value) => reply(StatusCode::OK, value),
        Err(error) => bad(error),
    }
}

pub(crate) fn parse_vibe_lines(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in raw.lines() {
        if out.len() >= 16 {
            break;
        }
        let mut s = line.trim();
        if s.is_empty() || s.starts_with("```") {
            continue;
        }
        // Strip leading list markers like "1. ", "12) ", "- ", "* ", "• "
        if let Some(rest) = s
            .strip_prefix("- ")
            .or_else(|| s.strip_prefix("* "))
            .or_else(|| s.strip_prefix("• "))
            .or_else(|| s.strip_prefix("— "))
        {
            s = rest.trim();
        } else {
            let digits_end = s.bytes().take_while(|b| b.is_ascii_digit()).count();
            if digits_end > 0 {
                let after = &s[digits_end..];
                if let Some(rest) = after
                    .strip_prefix('.')
                    .or_else(|| after.strip_prefix(')'))
                    .or_else(|| after.strip_prefix('-'))
                {
                    s = rest.trim();
                }
            }
        }
        let clean_owned = s
            .trim_matches(|c| c == '"' || c == '«' || c == '»' || c == '\'' || c == '`')
            .replace("**", "");
        let clean = clean_owned.trim();
        if clean.chars().count() < 3 || clean.len() > 140 {
            continue;
        }
        if !out.iter().any(|x: &String| x.eq_ignore_ascii_case(clean)) {
            out.push(clean.to_string());
        }
    }
    out
}

pub async fn youtube_vibe(State(app): State<App>, Json(v): Json<Value>) -> Response {
    let prompt = v["prompt"].as_str().unwrap_or("").trim();
    if prompt.chars().count() < 2 {
        return bad("Опишите настроение или стиль музыки");
    }
    let prompt: String = prompt.chars().take(300).collect();

    let s = app.store.get();
    let p = s.active_profile();
    let sys_prompt = "Ты — музыкальный куратор Джарвис. Подбери ровно 16 реальных песен, \
        точно подходящих под описание пользователя (вайб, жанр, эпоха, язык, похожие артисты). \
        Максимум 1-2 песни от одного исполнителя. \
        Ответь ТОЛЬКО списком в формате `Исполнитель - Название`, по одной песне на строку, \
        без нумерации, без markdown, без вступлений и пояснений.";
    let user_prompt = format!("Подбери треки под запрос: {prompt}");

    let llm_future = crate::llm::ask_with_pool(
        &app.plugins,
        &s,
        &p,
        sys_prompt,
        &user_prompt,
        &app.engine.tools,
        Vec::new(),
        Some(&app.engine.gemini_pool),
    );
    let queries = match tokio::time::timeout(std::time::Duration::from_secs(20), llm_future).await {
        Ok(Ok(ans)) => parse_vibe_lines(&crate::sfx::strip_tags(ans.trim())),
        _ => Vec::new(),
    };

    if queries.len() >= 3
        && let Ok(resolved) = app
            .engine
            .music
            .call(&app.plugins, "resolve_batch", json!({"queries": queries}))
            .await
        && resolved["tracks"].as_array().is_some_and(|a| a.len() >= 3)
    {
        return reply(
            StatusCode::OK,
            json!({
                "prompt": prompt,
                "source": "ai",
                "tracks": resolved["tracks"],
            }),
        );
    }

    // Fallback: direct YTM song search + similar tracks from top hit
    let mut tracks: Vec<Value> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    if let Ok(found) = app
        .engine
        .music
        .call(&app.plugins, "search", json!({"query": prompt, "type": "songs"}))
        .await
        && let Some(arr) = found["items"].as_array()
    {
        for it in arr.iter().take(12) {
            if let Some(id) = it["ID"].as_str().filter(|id| !id.is_empty())
                && seen.insert(id.to_string())
            {
                tracks.push(json!({
                    "ID": id,
                    "Title": it["Title"],
                    "Author": it["Author"],
                    "Thumb": it["Thumb"],
                }));
            }
        }
    }
    if let Some(seed_id) = tracks.first().and_then(|t| t["ID"].as_str()).map(str::to_string)
        && let Ok(rel) = app
            .engine
            .music
            .call(&app.plugins, "similar", json!({"id": seed_id}))
            .await
        && let Some(arr) = rel["tracks"].as_array()
    {
        for it in arr {
            if tracks.len() >= 18 {
                break;
            }
            if let Some(id) = it["ID"].as_str().filter(|id| !id.is_empty())
                && seen.insert(id.to_string())
            {
                tracks.push(it.clone());
            }
        }
    }
    reply(
        StatusCode::OK,
        json!({
            "prompt": prompt,
            "source": "fallback",
            "tracks": tracks,
        }),
    )
}

pub async fn youtube_playlist(
    State(app): State<App>,
    Path(id): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let refresh = q.get("refresh").is_some_and(|v| v == "1" || v == "true");
    match app
        .engine
        .music
        .call(
            &app.plugins,
            "playlist_items",
            json!({"id": id, "refresh": refresh}),
        )
        .await
    {
        Ok(value) => reply(StatusCode::OK, value),
        Err(error) => bad(error),
    }
}

pub async fn youtube_like(State(app): State<App>, Json(v): Json<Value>) -> Response {
    match app.engine.music.call(&app.plugins, "like", v).await {
        Ok(value) => reply(
            StatusCode::OK,
            json!({
                "ok": true,
                "id": value["id"],
                "liked": value["liked"],
                "track": value["track"],
                "music": app.engine.music.snapshot(&app.plugins).await,
            }),
        ),
        Err(error) => bad(error),
    }
}

pub async fn youtube_search(
    State(app): State<App>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let args = json!({
        "query": q.get("q").map(String::as_str).unwrap_or(""),
        "type": q.get("type").map(String::as_str).unwrap_or("video"),
        "params": q.get("params").map(String::as_str).unwrap_or(""),
        "structured": q.get("structured").is_some_and(|v| v == "1" || v == "true"),
        "sort": q.get("sort").map(String::as_str).unwrap_or("relevance"),
        "date": q.get("date").map(String::as_str).unwrap_or(""),
        "duration": q.get("duration").map(String::as_str).unwrap_or(""),
        "live": q.get("live").is_some_and(|v| v == "1" || v == "true"),
    });
    match app.engine.music.call(&app.plugins, "search", args).await {
        Ok(value) => reply(StatusCode::OK, value),
        Err(error) => bad(error),
    }
}

#[cfg(test)]
mod tests {
    use super::parse_vibe_lines;

    #[test]
    fn parse_vibe_lines_strips_markers_and_dedups() {
        let raw = "```text\n1. Animal Джаз - Три полоски\n- **M83 - Midnight City**\n• \"Кино - Группа крови\"\n1) Animal Джаз - Три полоски\n\nAir - La femme d'argent\n```";
        let got = parse_vibe_lines(raw);
        assert_eq!(
            got,
            vec![
                "Animal Джаз - Три полоски",
                "M83 - Midnight City",
                "Кино - Группа крови",
                "Air - La femme d'argent",
            ]
        );
    }
}
