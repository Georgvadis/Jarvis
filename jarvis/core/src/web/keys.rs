//! Credentials are validated by the selected provider before committing settings.
use super::{App,bad,ok};
use crate::settings::{Settings,ElevenKey};
use axum::{Json,extract::State,response::Response};
use serde_json::{Value,json};
use std::time::Duration;

fn snapshot(s:&Settings,service:&str)->Value {
    match service {
        "openai"=>json!(s.openai_key),"grok"=>json!(s.grok_key),"yandex"=>json!(s.yandex_token),
        "gemini"=>json!([s.gemini_key,s.gemini_keys]),"elevenlabs"=>json!([s.elevenlabs_key,s.eleven_keys]),_=>Value::Null,
    }
}
fn assign(s:&mut Settings,service:&str,key:String){
    let auto_select = !key.is_empty();
    match service {
        "openai"=>s.openai_key=key,"grok"=>s.grok_key=key,
        "yandex"=>{let was=s.home_connected("yandex");s.yandex_token=key;if !was && s.home_connected("yandex"){s.home_use.remove("yandex");}},
        "gemini"=>{
            if key.is_empty(){s.gemini_key.clear();s.gemini_keys.clear();}
            else {if !s.gemini_keys.contains(&key){s.gemini_keys.push(key.clone());}if s.gemini_key.is_empty(){s.gemini_key=key;}}
        },
        "elevenlabs"=>{
            if key.is_empty(){s.elevenlabs_key.clear();s.eleven_keys.clear();}
            else {if !s.eleven_keys.iter().any(|k|k.key==key){s.eleven_keys.push(ElevenKey{key:key.clone(),..Default::default()});}if s.elevenlabs_key.is_empty(){s.elevenlabs_key=key;}}
        },_=>{},
    }
    if auto_select {
        s.auto_select_engine(service);
    }
}
pub async fn put(State(app):State<App>,Json(v):Json<Value>)->Response {
    let Some(values)=v.as_object().filter(|v|v.len()==1)else{return bad("Нужно одно подключение");};
    let (service,value)=values.iter().next().unwrap();
    if !["openai","gemini","grok","elevenlabs","yandex"].contains(&service.as_str()){return bad("Неизвестное подключение");}
    let Some(key)=value.as_str()else{return bad("Ключ должен быть строкой");};let key=key.trim().to_string();
    let before=app.store.with(|s|snapshot(s,service));
    if !key.is_empty(){
        let capability=if service=="yandex"{"yandexhome"}else{service.as_str()};
        let provider=match app.plugins.provider(capability){Ok(p)=>p,Err(e)=>return bad(e)};
        let params=if service=="yandex"{json!({"op":"settings.validate","token":key})}else{json!({"op":"settings.validate","key":key})};
        if let Err(e)=provider.request(capability,params,Duration::from_secs(20)).await{return bad(e);}
    }
    let gemini_key_for_pool = (service == "gemini").then(|| key.clone());
    match app.store.update(|s|->Result<(),std::io::Error>{
        if snapshot(s,service)!=before{return Err(std::io::Error::other("Подключение изменилось; повторите сохранение"));}
        assign(s,service,key);Ok(())
    }){
        Ok(())=>{
            clear_models_cache();
            if let Some(k) = gemini_key_for_pool {
                if k.is_empty() {
                    app.engine.gemini_pool.clear_all();
                } else {
                    app.engine.gemini_pool.reset_key(&k);
                }
            }
            ok()
        }
        Err(e)=>bad(e.to_string())
    }
}
pub async fn gemini_pool(State(app):State<App>,Json(v):Json<Value>)->Response{pool(&app,"gemini",v)}
pub async fn eleven_pool(State(app):State<App>,Json(v):Json<Value>)->Response{pool(&app,"elevenlabs",v)}
pub async fn eleven_voices(State(app):State<App>)->Response{
    let key=app.store.with(|s|s.elevenlabs_key.clone());
    let provider=match app.plugins.provider("elevenlabs"){Ok(p)=>p,Err(e)=>return bad(e)};
    match provider.request("elevenlabs",json!({"op":"voices","key":key}),Duration::from_secs(25)).await{
        Ok(value)=>super::reply(axum::http::StatusCode::OK,json!({"voices":value["voices"],"models":[{"id":crate::settings::ELEVEN_DEFAULT_MODEL,"name":"Eleven Flash v2.5"},{"id":"eleven_multilingual_v2","name":"Eleven Multilingual v2"},{"id":"eleven_v3","name":"Eleven v3"}]})),
        Err(e)=>bad(e),
    }
}
pub async fn tts_voices(
    State(app): State<App>,
    axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Response {
    let provider = query.get("provider").map(String::as_str).unwrap_or("elevenlabs").trim();
    if provider == "elevenlabs" {
        return eleven_voices(State(app)).await;
    }
    if !crate::plugins::valid_id(provider) {
        return bad("Неверный идентификатор плагина озвучки");
    }
    match app.plugins.plugin_tts_voices(provider).await {
        Ok(voices) => super::reply(axum::http::StatusCode::OK, json!({"voices": voices})),
        Err(e) => bad(e),
    }
}
fn validate_voice_input<'a>(name: &'a str, prompt: &'a str) -> Result<(&'a str, &'a str), String> {
    let name = name.trim();
    let prompt = prompt.trim();
    if name.is_empty()
        || name.chars().count() > 80
        || prompt.chars().count() < 10
        || prompt.chars().count() > 2000
    {
        return Err("Нужны название и описание голоса (хотя бы пара фраз)".into());
    }
    Ok((name, prompt))
}

pub async fn create_voice(State(app): State<App>, Json(v): Json<Value>) -> Response {
    let (name, prompt) = match validate_voice_input(
        v["name"].as_str().unwrap_or(""),
        v["prompt"].as_str().unwrap_or(""),
    ) {
        Ok(pair) => pair,
        Err(e) => return bad(e),
    };
    let openai_key = app.store.with(|s| s.openai_key.clone());
    if openai_key.is_empty() {
        return bad("Добавьте ключ OpenAI в «Подключениях»");
    }
    let client = match super::vpn::route_client(&app.proxy.route("openai"), Duration::from_secs(60)) {
        Ok(c) => c,
        Err(e) => return bad(e),
    };
    let mut resp = match client
        .post("https://api.openai.com/v1/audio/voices")
        .bearer_auth(&openai_key)
        .json(&json!({"type": "prompt", "name": name, "prompt": prompt, "model": "auto"}))
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => return bad(crate::net::short(&e)),
    };
    let status = resp.status();
    let mut body = Vec::new();
    while body.len() < 256 * 1024 {
        match resp.chunk().await {
            Ok(Some(chunk)) => {
                let remaining = (256 * 1024) - body.len();
                body.extend_from_slice(&chunk[..chunk.len().min(remaining)]);
            }
            Ok(None) | Err(_) => break,
        }
    }
    let data: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let id = data["id"].as_str().map(str::trim).unwrap_or("");
    if !status.is_success() || id.is_empty() {
        let mut msg = format!("OpenAI ответил {}", status.as_u16());
        if let Some(err_msg) = data
            .pointer("/error/message")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let safe: String = err_msg.replace(&openai_key, "***").chars().take(240).collect();
            msg.push_str(": ");
            msg.push_str(&safe);
        }
        return bad(msg);
    }
    if let Err(e) = app.store.update(|s| -> Result<(), std::io::Error> {
        s.live_voices.push(crate::settings::CustomVoice {
            id: id.to_string(),
            name: name.to_string(),
            prompt: prompt.to_string(),
        });
        Ok(())
    }) {
        return bad(e.to_string());
    }
    super::reply(axum::http::StatusCode::OK, json!({"ok": true, "id": id}))
}

pub async fn delete_voice(
    State(app): State<App>,
    axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Response {
    let id = query.get("id").map(|s| s.trim()).unwrap_or("");
    match app.store.update(|s| -> Result<(), std::io::Error> {
        s.live_voices.retain(|v| v.id != id);
        Ok(())
    }) {
        Ok(()) => ok(),
        Err(e) => bad(e.to_string()),
    }
}
fn pool(app:&App,service:&str,v:Value)->Response{
    let Some(object)=v.as_object().filter(|o|o.len()==1)else{return bad("Нужна одна операция с ключом");};
    let (op,value)=object.iter().next().unwrap();
    if service == "gemini" && op == "reset_all" {
        app.engine.gemini_pool.clear_all();
        return ok();
    }
    let Some(index)=value.as_u64().and_then(|i|usize::try_from(i).ok())else{return bad("Неверный номер ключа");};
    let allowed = op == "remove"
        || (service == "elevenlabs" && op == "reset")
        || (service == "gemini" && matches!(op.as_str(), "reset" | "activate"));
    if !allowed {return bad("Неизвестная операция с ключом");}
    let mut reset_gemini_key: Option<String> = None;
    match app.store.update(|s|->Result<(),std::io::Error>{
        let invalid=||std::io::Error::other("Ключ с таким номером отсутствует");
        if service=="gemini"{
            if index>=s.gemini_keys.len(){return Err(invalid());}
            match op.as_str() {
                "remove" => {
                    let removed = s.gemini_keys.remove(index);
                    reset_gemini_key = Some(removed);
                    if !s.gemini_keys.contains(&s.gemini_key){
                        s.gemini_key=s.gemini_keys.first().cloned().unwrap_or_default();
                    }
                }
                "reset" => {
                    reset_gemini_key = Some(s.gemini_keys[index].clone());
                }
                "activate" => {
                    s.gemini_key = s.gemini_keys[index].clone();
                }
                _ => {}
            }
        }else{
            if index>=s.eleven_keys.len(){return Err(invalid());}
            if op=="remove"{s.eleven_keys.remove(index);}else{s.eleven_keys[index].until=0;s.eleven_keys[index].why.clear();}
            let now=jiff::Timestamp::now().as_second();
            let active=s.eleven_keys.iter().find(|k|k.key==s.elevenlabs_key && k.until<=now).or_else(||s.eleven_keys.iter().find(|k|k.until<=now)).or_else(||s.eleven_keys.iter().min_by_key(|k|k.until));
            s.elevenlabs_key=active.map(|k|k.key.clone()).unwrap_or_default();
        }
        Ok(())
    }){
        Ok(())=>{
            clear_models_cache();
            if let Some(key) = reset_gemini_key {
                app.engine.gemini_pool.reset_key(&key);
            }
            ok()
        }
        Err(e)=>bad(e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn key_pool_add_clear_and_duplicates_preserve_selected_key(){
        let mut s=Settings::default();assign(&mut s,"gemini","first".into());assign(&mut s,"gemini","second".into());assign(&mut s,"gemini","second".into());
        assert_eq!(s.gemini_key,"first");assert_eq!(s.gemini_keys,vec!["first","second"]);
        assert_eq!(s.active_profile_ref().unwrap().engine, "gemini");
        assign(&mut s,"openai","sk-test".into());
        assert_eq!(s.active_profile_ref().unwrap().engine, "gemini");
        assign(&mut s,"elevenlabs","a".into());assign(&mut s,"elevenlabs","b".into());assert_eq!(s.elevenlabs_key,"a");assert_eq!(s.eleven_keys.len(),2);
        assign(&mut s,"gemini","".into());assign(&mut s,"elevenlabs","".into());assert!(s.gemini_keys.is_empty() && s.eleven_keys.is_empty());
    }

    #[test]
    fn auto_select_engine_sets_chatgpt_and_custom_voices_validate_and_mutate() {
        let mut s = Settings::default();
        assert_eq!(s.active_profile_ref().unwrap().engine, "");
        s.auto_select_engine("chatgpt");
        assert_eq!(s.active_profile_ref().unwrap().engine, "chatgpt");

        assert!(validate_voice_input("", "Достаточно длинное описание").is_err());
        assert!(validate_voice_input("Бархат", "коротко").is_err());
        let (name, prompt) = validate_voice_input(" Бархат ", "  Спокойный низкий мужской голос  ").unwrap();
        assert_eq!(name, "Бархат");
        assert_eq!(prompt, "Спокойный низкий мужской голос");

        s.live_voices.push(crate::settings::CustomVoice {
            id: "v1".into(),
            name: name.into(),
            prompt: prompt.into(),
        });
        assert_eq!(s.live_voices.len(), 1);
        s.live_voices.retain(|v| v.id != "v1");
        assert!(s.live_voices.is_empty());
    }

    #[test]
    fn parses_and_sorts_provider_models() {
        let oa = serde_json::json!({
            "data": [
                {"id": "whisper-1", "created": 100},
                {"id": "gpt-4o-mini", "created": 200},
                {"id": "gpt-4o-realtime-preview", "created": 250},
                {"id": "gpt-4.1", "created": 300},
                {"id": "o4-mini", "created": 350},
                {"id": "text-embedding-3-small", "created": 400}
            ]
        });
        let oa_list = parse_openai_models(&oa);
        let oa_ids: Vec<&str> = oa_list.iter().map(|v| v["id"].as_str().unwrap()).collect();
        assert_eq!(oa_ids, vec!["o4-mini", "gpt-4.1", "gpt-4o-mini"]);

        let gem = serde_json::json!({
            "models": [
                {"name": "models/embedding-001", "supportedGenerationMethods": ["embedContent"]},
                {"name": "models/gemma-3-27b-it", "displayName": "Gemma 3 27B", "supportedGenerationMethods": ["generateContent"]},
                {"name": "models/gemini-2.0-flash", "displayName": "Gemini 2.0 Flash", "supportedGenerationMethods": ["generateContent"]},
                {"name": "models/gemini-3.8-flash", "displayName": "Gemini 3.8 Flash", "supportedGenerationMethods": ["generateContent"]},
                {"name": "models/gemini-4-flash", "displayName": "Gemini 4 Flash", "supportedGenerationMethods": ["generateContent"]},
                {"name": "models/gemini-3.5-transcribe", "displayName": "Gemini 3.5 Transcribe", "supportedGenerationMethods": ["generateContent"]},
                {"name": "models/gemini-3.1-pro-preview-customtools", "displayName": "Gemini 3.1 Pro Preview Custom Tools", "supportedGenerationMethods": ["generateContent"]},
                {"name": "models/gemini-3.1-pro-preview", "displayName": "Gemini 3.1 Pro Preview", "supportedGenerationMethods": ["generateContent"]},
                {"name": "models/gemini-3.1-flash-lite-preview", "displayName": "Gemini 3.1 Flash Lite Preview", "supportedGenerationMethods": ["generateContent"]},
                {"name": "models/gemini-3.1-flash-lite", "displayName": "Gemini 3.1 Flash Lite", "supportedGenerationMethods": ["generateContent"]},
                {"name": "models/gemini-2.5-computer-use-preview", "displayName": "Gemini 2.5 Computer Use Preview", "supportedGenerationMethods": ["generateContent"]},
                {"name": "models/gemini-2.5-flash-001", "displayName": "Gemini 2.5 Flash 001", "supportedGenerationMethods": ["generateContent"]},
                {"name": "models/gemini-2.5-flash", "displayName": "Gemini 2.5 Flash", "supportedGenerationMethods": ["generateContent"]},
                {"name": "models/gemini-4-live", "displayName": "Gemini 4 Live", "supportedGenerationMethods": ["bidiGenerateContent", "generateContent"]},
                {"name": "models/gemini-nano-banana-3", "displayName": "Nano Banana 3", "supportedGenerationMethods": ["generateContent"]},
                {"name": "models/gemini-omni-1.2-flash", "displayName": "Gemini Omni 1.2 Flash", "supportedGenerationMethods": ["generateContent"]},
                {"name": "models/gemini-2.5-flash-native-audio-preview", "supportedGenerationMethods": ["bidiGenerateContent", "generateContent"]}
            ]
        });
        let gem_list = parse_gemini_models(&gem);
        let gem_ids: Vec<&str> = gem_list.iter().map(|v| v["id"].as_str().unwrap()).collect();
        assert_eq!(
            gem_ids,
            vec![
                "gemini-4-flash",
                "gemini-3.8-flash",
                "gemini-3.1-flash-lite",
                "gemini-3.1-pro-preview",
                "gemini-2.5-flash",
                "gemini-2.0-flash",
            ]
        );

        let grok = serde_json::json!({
            "data": [
                {"id": "grok-2-image-1212", "created": 500},
                {"id": "grok-3-mini", "created": 300},
                {"id": "grok-4-1-fast-non-reasoning", "created": 450}
            ]
        });
        let grok_list = parse_grok_models(&grok);
        let grok_ids: Vec<&str> = grok_list.iter().map(|v| v["id"].as_str().unwrap()).collect();
        assert_eq!(grok_ids, vec!["grok-4-1-fast-non-reasoning", "grok-3-mini"]);
    }

    #[test]
    fn preserves_order_when_filtering_live_gemini_models() {
        let mut results = vec![
            (2usize, Some(json!({"id": "gemini-3.5-flash-lite", "name": "Lite"}))),
            (0usize, Some(json!({"id": "gemini-4-neon", "name": "Neon"}))),
            (1usize, None),
        ];
        let live = collect_live_gemini_models(&mut results);
        let ids: Vec<&str> = live.iter().map(|v| v["id"].as_str().unwrap()).collect();
        assert_eq!(ids, vec!["gemini-4-neon", "gemini-3.5-flash-lite"]);

        let mut empty = vec![(0usize, None), (1usize, None)];
        assert!(collect_live_gemini_models(&mut empty).is_empty());
    }
}

static LLM_MODELS_CACHE: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, Value)>>> =
    std::sync::LazyLock::new(std::sync::Mutex::default);

pub fn clear_models_cache() {
    if let Ok(mut c) = LLM_MODELS_CACHE.lock() {
        c.clear();
    }
}

fn resolve_auto_provider(s: &Settings) -> &'static str {
    if !s.openai_key.is_empty() {
        "openai"
    } else if !s.gemini_key.is_empty() || !s.gemini_keys.is_empty() {
        "gemini"
    } else if !s.grok_key.is_empty() {
        "grok"
    } else {
        "chatgpt"
    }
}

fn parse_openai_models(val: &Value) -> Vec<Value> {
    let mut items: Vec<(i64, String)> = val["data"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|m| {
                    let id = m["id"].as_str()?.trim();
                    let low = id.to_ascii_lowercase();
                    let is_chat = low.starts_with("gpt-")
                        || low.starts_with("o1")
                        || low.starts_with("o3")
                        || low.starts_with("o4")
                        || low.starts_with("chatgpt-");
                    let excluded = [
                        "whisper", "tts", "transcribe", "dall-e", "image", "embedding",
                        "moderation", "realtime", "audio", "sora", "babbage", "davinci", "instruct",
                    ]
                    .iter()
                    .any(|bad| low.contains(bad));
                    if !is_chat || excluded {
                        return None;
                    }
                    let created = m["created"].as_i64().unwrap_or(0);
                    Some((created, id.to_string()))
                })
                .collect()
        })
        .unwrap_or_default();
    items.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    items.dedup_by(|a, b| a.1 == b.1);
    items.into_iter().map(|(_, id)| json!({"id": id, "name": id})).collect()
}

fn gemini_rank(id: &str) -> (u8, u8, String) {
    let tier = if id.starts_with("gemini-4") {
        5
    } else if id.starts_with("gemini-3") {
        4
    } else if id.starts_with("gemini-2.5") {
        3
    } else if id.starts_with("gemini-2.0") {
        2
    } else if id.starts_with("gemini-") {
        1
    } else {
        0
    };
    let is_dated = is_dated_gemini_id(id);
    let is_preview = id.contains("-preview");
    let stability = if is_dated {
        0
    } else if is_preview {
        1
    } else {
        2
    };
    (tier, stability, id.to_string())
}

fn strip_dated_suffix(id: &str) -> Option<&str> {
    let (head, tail) = id.rsplit_once('-')?;
    if tail.len() >= 3 && tail.chars().all(|c| c.is_ascii_digit()) {
        if let Some((head2, tail2)) = head.rsplit_once('-')
            && tail2.len() == 2
            && tail2.chars().all(|c| c.is_ascii_digit())
        {
            return Some(head2);
        }
        return Some(head);
    }
    None
}

fn is_dated_gemini_id(id: &str) -> bool {
    strip_dated_suffix(id).is_some()
}

fn parse_gemini_models(val: &Value) -> Vec<Value> {
    let mut items: Vec<(String, String)> = val["models"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|m| {
                    let methods = m["supportedGenerationMethods"].as_array()?;
                    if !methods.iter().any(|x| x.as_str() == Some("generateContent")) {
                        return None;
                    }
                    let raw = m["name"].as_str()?.trim();
                    let id = raw.strip_prefix("models/").unwrap_or(raw).trim();
                    let low = id.to_ascii_lowercase();
                    if id.is_empty() || !low.starts_with("gemini-") {
                        return None;
                    }
                    let excluded = [
                        "embedding", "aqa", "imagen", "veo", "tts", "native-audio", "live", "image", "robotics",
                        "transcribe", "translate", "customtools", "computer-use", "deep-research", "vision", "-exp",
                        "experimental", "audio", "dialog", "tuning", "-latest", "nano-banana", "omni",
                    ]
                    .iter()
                    .any(|bad| low.contains(bad));
                    if excluded {
                        return None;
                    }
                    let name = m["displayName"]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(id)
                        .to_string();
                    Some((id.to_string(), name))
                })
                .collect()
        })
        .unwrap_or_default();
    let ids: std::collections::HashSet<String> = items.iter().map(|(id, _)| id.clone()).collect();
    items.retain(|(id, _)| {
        if let Some(base) = id.strip_suffix("-preview")
            && ids.contains(base)
        {
            return false;
        }
        if let Some(base) = strip_dated_suffix(id)
            && ids.contains(base)
        {
            return false;
        }
        true
    });
    items.sort_by(|a, b| gemini_rank(&b.0).cmp(&gemini_rank(&a.0)));
    items.dedup_by(|a, b| a.0 == b.0);
    items.into_iter().map(|(id, name)| json!({"id": id, "name": name})).collect()
}

fn parse_grok_models(val: &Value) -> Vec<Value> {
    let mut items: Vec<(i64, String)> = val["data"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|m| {
                    let id = m["id"].as_str()?.trim();
                    let low = id.to_ascii_lowercase();
                    if ["image", "imagine", "video", "embed"].iter().any(|bad| low.contains(bad)) {
                        return None;
                    }
                    let created = m["created"].as_i64().unwrap_or(0);
                    Some((created, id.to_string()))
                })
                .collect()
        })
        .unwrap_or_default();
    items.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    items.dedup_by(|a, b| a.1 == b.1);
    items.into_iter().map(|(_, id)| json!({"id": id, "name": id})).collect()
}

fn collect_live_gemini_models(results: &mut [(usize, Option<Value>)]) -> Vec<Value> {
    results.sort_by_key(|(idx, _)| *idx);
    let mut out: Vec<Value> = results.iter_mut().filter_map(|(_, val)| val.take()).collect();
    let has_latency = out.iter().any(|v| v.get("latency_ms").and_then(Value::as_u64).is_some());
    if has_latency {
        // Stable speed-tier promotion: fast verified models (<= 1800ms) sort ahead of sluggish (> 2500ms)
        out.sort_by_key(|v| {
            let ms = v.get("latency_ms").and_then(Value::as_u64).unwrap_or(2000);
            let band = if ms <= 1800 { 0u8 } else if ms <= 2500 { 1u8 } else { 2u8 };
            (band, ms)
        });
    }
    out
}

async fn probe_live_gemini_models(prov: &crate::plugins::Runtime, key: &str, models: Vec<Value>) -> Vec<Value> {
    use futures_util::stream::{self, StreamExt};
    let mut results: Vec<(usize, Option<Value>)> = stream::iter(models.into_iter().enumerate())
        .map(|(idx, mut item)| {
            let p = prov.clone();
            let k = key.to_string();
            async move {
                let id = item["id"].as_str().unwrap_or_default().trim().to_string();
                if id.is_empty() {
                    return (idx, None);
                }
                let mut gen_cfg = crate::llm::gemini_generation_config(&id, 0.0);
                gen_cfg["maxOutputTokens"] = json!(1);
                let body = json!({
                    "contents": [{"role": "user", "parts": [{"text": "1"}]}],
                    "generationConfig": gen_cfg,
                });
                let t0 = std::time::Instant::now();
                let res = p
                    .request("gemini", json!({"op": "text", "key": &k, "model": &id, "body": &body}), Duration::from_secs(6))
                    .await;
                let ok = match res {
                    Ok(_) => true,
                    Err(err) if crate::llm::gemini_should_retry_without_thinking(&err) => {
                        let no_think = crate::llm::gemini_without_thinking(&body);
                        p.request("gemini", json!({"op": "text", "key": &k, "model": &id, "body": &no_think}), Duration::from_secs(6))
                            .await
                            .is_ok()
                    }
                    Err(_) => false,
                };
                if ok {
                    let ms = t0.elapsed().as_millis() as u64;
                    if let Some(obj) = item.as_object_mut() {
                        obj.insert("latency_ms".into(), json!(ms));
                        let base_name = obj.get("name").and_then(Value::as_str).unwrap_or(&id).to_string();
                        obj.insert("name".into(), json!(format!("{base_name} · {ms} мс")));
                    }
                    (idx, Some(item))
                } else {
                    (idx, None)
                }
            }
        })
        .buffer_unordered(6)
        .collect()
        .await;
    collect_live_gemini_models(&mut results)
}

pub async fn llm_models(
    State(app): State<App>,
    axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Response {
    let requested = query.get("provider").map(|s| s.trim()).unwrap_or("").to_string();
    let refresh = query.get("refresh").is_some_and(|v| v == "1" || v == "true");
    let s = app.store.get();
    let provider = if requested.is_empty() {
        resolve_auto_provider(&s).to_string()
    } else {
        requested.clone()
    };
    let cache_ttl = if provider == "gemini" {
        Duration::from_secs(1800)
    } else {
        Duration::from_secs(300)
    };
    if !refresh
        && let Ok(c) = LLM_MODELS_CACHE.lock()
        && let Some((at, val)) = c.get(&provider)
        && at.elapsed() < cache_ttl
    {
        let mut out = val.clone();
        if let Some(o) = out.as_object_mut() {
            o.insert("requested".into(), json!(requested));
        }
        return super::reply(axum::http::StatusCode::OK, out);
    }

    let payload = match provider.as_str() {
        "chatgpt" => {
            let list: Vec<Value> = super::state::catalog()
                .get("backend_models")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(|id| json!({"id": id, "name": id}))
                        .collect()
                })
                .unwrap_or_default();
            json!({"provider": "chatgpt", "requested": requested, "source": "catalog", "models": list})
        }
        "openai" => {
            if s.openai_key.is_empty() {
                json!({"provider": "openai", "requested": requested, "source": "error", "models": [], "error": "Добавьте ключ OpenAI в «Подключениях»"})
            } else {
                match app.plugins.provider("openai") {
                    Ok(prov) => match prov.request("openai", json!({"op": "models", "key": &s.openai_key}), Duration::from_secs(15)).await {
                        Ok(val) => json!({"provider": "openai", "requested": requested, "source": "api", "models": parse_openai_models(&val)}),
                        Err(e) => json!({"provider": "openai", "requested": requested, "source": "error", "models": [], "error": e}),
                    },
                    Err(e) => json!({"provider": "openai", "requested": requested, "source": "error", "models": [], "error": e}),
                }
            }
        }
        "gemini" => {
            let key = if !s.gemini_key.is_empty() {
                s.gemini_key.clone()
            } else {
                s.gemini_keys.first().cloned().unwrap_or_default()
            };
            if key.is_empty() {
                json!({"provider": "gemini", "requested": requested, "source": "error", "models": [], "error": "Добавьте ключ Gemini в «Подключениях»"})
            } else {
                match app.plugins.provider("gemini") {
                    Ok(prov) => match prov.request("gemini", json!({"op": "models", "key": &key}), Duration::from_secs(15)).await {
                        Ok(val) => {
                            let parsed = parse_gemini_models(&val);
                            let all_keys = crate::gemini_pool::effective_keys(&s.gemini_keys, &s.gemini_key);
                            let now = crate::gemini_pool::now_unix();
                            let candidates: Vec<Value> = if !refresh {
                                parsed
                                    .iter()
                                    .filter(|m| {
                                        let id = m["id"].as_str().unwrap_or_default().to_string();
                                        !app.engine.gemini_pool.candidates(&all_keys, &s.gemini_key, &[id], now).is_empty()
                                    })
                                    .cloned()
                                    .collect()
                            } else {
                                parsed.clone()
                            };
                            let probe_input = if candidates.is_empty() { parsed.clone() } else { candidates };
                            let live = probe_live_gemini_models(&prov, &key, probe_input).await;
                            if !live.is_empty() {
                                json!({"provider": "gemini", "requested": requested, "source": "api", "models": live})
                            } else {
                                json!({"provider": "gemini", "requested": requested, "source": "api", "models": parsed, "error": "Нет доступных моделей Gemini (проверь ключ/VPN)"})
                            }
                        }
                        Err(e) => json!({"provider": "gemini", "requested": requested, "source": "error", "models": [], "error": e}),
                    },
                    Err(e) => json!({"provider": "gemini", "requested": requested, "source": "error", "models": [], "error": e}),
                }
            }
        }
        "grok" => {
            if s.grok_key.is_empty() {
                json!({"provider": "grok", "requested": requested, "source": "error", "models": [], "error": "Добавьте ключ Grok в «Подключениях»"})
            } else {
                match app.plugins.provider("grok") {
                    Ok(prov) => match prov.request("grok", json!({"op": "models", "key": &s.grok_key}), Duration::from_secs(15)).await {
                        Ok(val) => json!({"provider": "grok", "requested": requested, "source": "api", "models": parse_grok_models(&val)}),
                        Err(e) => json!({"provider": "grok", "requested": requested, "source": "error", "models": [], "error": e}),
                    },
                    Err(e) => json!({"provider": "grok", "requested": requested, "source": "error", "models": [], "error": e}),
                }
            }
        }
        "ollama" => {
            let url = format!("{}/llm/models", crate::tools::local_voice_url(&app.plugins));
            match crate::net::direct().get(&url).timeout(Duration::from_secs(4)).send().await {
                Ok(r) if r.status().is_success() => {
                    let v: Value = r.json().await.unwrap_or_default();
                    let list: Vec<Value> = v["models"]
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|m| m.as_str().or_else(|| m["id"].as_str()).or_else(|| m["name"].as_str()))
                                .map(|id| json!({"id": id, "name": id}))
                                .collect()
                        })
                        .unwrap_or_default();
                    json!({"provider": "ollama", "requested": requested, "source": "api", "models": list})
                }
                _ => json!({"provider": "ollama", "requested": requested, "source": "error", "models": [], "error": "Локальный сервер ИИ недоступен"}),
            }
        }
        other => {
            if !crate::plugins::valid_id(other) {
                return bad("Неверный идентификатор провайдера");
            }
            match app.plugins.provider(other) {
                Ok(prov) => match prov.request(other, json!({"op": "models"}), Duration::from_secs(8)).await {
                    Ok(val) => {
                        let raw = val["models"].as_array().or_else(|| val["data"].as_array());
                        let list: Vec<Value> = raw
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|m| {
                                        if let Some(id) = m.as_str() {
                                            Some(json!({"id": id, "name": id}))
                                        } else {
                                            let id = m["id"].as_str()?;
                                            let name = m["name"].as_str().unwrap_or(id);
                                            Some(json!({"id": id, "name": name}))
                                        }
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        json!({"provider": other, "requested": requested, "source": "plugin", "models": list})
                    }
                    Err(_) => json!({"provider": other, "requested": requested, "source": "plugin", "models": []}),
                },
                Err(_) => json!({"provider": other, "requested": requested, "source": "plugin", "models": []}),
            }
        }
    };

    if payload["source"] != "error"
        && let Ok(mut c) = LLM_MODELS_CACHE.lock()
    {
        c.insert(provider, (std::time::Instant::now(), payload.clone()));
    }
    super::reply(axum::http::StatusCode::OK, payload)
}
