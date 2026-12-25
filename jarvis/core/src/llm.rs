//! Text inference through the selected module. Tool execution stays in the core.
use crate::{plugins::Host,settings::{Profile,Settings},tools::Tools};
use serde_json::{Value,json};
use std::time::Duration;

fn configured<'a>(s:&'a Settings,id:&str)->&'a str {
    match id{
        "openai"=>&s.openai_key,
        "gemini"=>if !s.gemini_key.is_empty(){&s.gemini_key}else{s.gemini_keys.first().map(String::as_str).unwrap_or("")},
        "grok"=>&s.grok_key,
        _=>""
    }
}

pub const MEMORY_PROVIDERS: [&str; 4] = ["chatgpt", "grok", "gemini", "openai"];
pub const GROK_TEXT_MODEL: &str = "grok-4.7";
pub const GEMINI_TEXT_MODEL: &str = "gemini-3-flash-preview";
pub const GEMINI_FALLBACK_MODELS: &[&str] = &[
    "gemini-3-flash-preview",
    "gemini-3.1-flash-lite",
    "gemini-2.5-flash",
    "gemini-3.5-flash-lite",
    "gemini-3.6-flash",
];

pub fn memory_available(host: &Host, settings: &Settings, provider: &str) -> bool {
    let configured = if provider == "chatgpt" {
        crate::chatgpt::signed_in(&settings.chatgpt)
    } else {
        !configured(settings, provider).is_empty()
    };
    configured && host.provider(provider).is_ok()
}

pub fn memory_candidates(host: &Host, settings: &Settings) -> Vec<&'static str> {
    if settings.memory.off || settings.memory.provider == "none" { return vec![]; }
    let candidates: Vec<_> = MEMORY_PROVIDERS.into_iter()
        .filter(|provider| memory_available(host, settings, provider)).collect();
    if let Some(i) = candidates.iter().position(|provider| *provider == settings.memory.provider) {
        let selected = candidates[i];
        return vec![selected];
    }
    candidates
}

pub fn memory_model<'a>(settings: &'a Settings, provider: &str) -> &'a str {
    let selected = settings.memory.model.trim();
    let use_selected = settings.memory.provider.is_empty() || settings.memory.provider == provider;
    if provider == "grok" {
        return if use_selected && selected.starts_with("grok-") {
            selected
        } else {
            GROK_TEXT_MODEL
        };
    }
    if provider == "gemini" {
        return if use_selected && (selected.starts_with("gemini-") || selected.starts_with("gemma-")) {
            selected
        } else {
            GEMINI_TEXT_MODEL
        };
    }
    if provider == "openai" {
        return if use_selected && !selected.is_empty() && !selected.starts_with("gemini-") && !selected.starts_with("grok-") && !crate::settings::BACKEND_MODELS.contains(&selected) {
            selected
        } else {
            "gpt-4.1-mini"
        };
    }
    if use_selected && crate::settings::BACKEND_MODELS.contains(&selected) {
        selected
    } else {
        crate::settings::BACKEND_MODELS[0]
    }
}

pub fn grok_reasoning_effort(model: &str, effort: &str) -> Option<&'static str> {
    let low = model.trim().to_ascii_lowercase();
    if low.contains("non-reasoning")
        || low.contains("4.20")
        || low.contains("multi-agent")
        || low.contains("grok-2")
        || (low.starts_with("grok-3") && !low.contains("mini"))
    {
        return None;
    }
    Some(match effort.trim().to_ascii_lowercase().as_str() {
        "medium" => "medium",
        "high" => "high",
        _ => "low",
    })
}

fn resolve_model_for_provider<'a>(id: &str, requested: &'a str) -> &'a str {
    match id {
        "gemini" => {
            if requested.starts_with("gemini-") || requested.starts_with("gemma-") {
                requested
            } else {
                GEMINI_TEXT_MODEL
            }
        }
        "grok" => {
            if requested.starts_with("grok-") {
                requested
            } else {
                GROK_TEXT_MODEL
            }
        }
        "chatgpt" => {
            if !requested.is_empty() && crate::settings::BACKEND_MODELS.contains(&requested) {
                requested
            } else {
                crate::settings::BACKEND_MODELS[0]
            }
        }
        _ => {
            let is_codex_only = crate::settings::BACKEND_MODELS.contains(&requested);
            if requested.is_empty()
                || requested.starts_with("gemini-")
                || requested.starts_with("grok-")
                || is_codex_only
            {
                "gpt-4.1-mini"
            } else {
                requested
            }
        }
    }
}

fn gemini_candidate_models(requested: &str) -> Vec<String> {
    let primary = resolve_model_for_provider("gemini", requested);
    let mut out = vec![primary.to_string()];
    for m in GEMINI_FALLBACK_MODELS {
        if !out.iter().any(|existing| existing == m) {
            out.push((*m).to_string());
        }
    }
    out
}

pub fn resolved_llm_model(s: &Settings, p: &Profile) -> String {
    let explicit = p.effective_llm_engine();
    if explicit == "ollama" {
        let m = p.effective_llm_model();
        return if !m.is_empty() { m.to_string() } else { s.local_llm_model.clone() };
    }
    if !explicit.is_empty() && !matches!(explicit, "openai" | "live" | "chatgpt" | "gemini" | "grok") {
        let m = p.effective_llm_model();
        return if !m.is_empty() { m.to_string() } else { explicit.to_string() };
    }
    let id = if !explicit.is_empty() {
        if explicit == "live" { "openai" } else { explicit }
    } else {
        let preferred = if ["openai", "live", ""].contains(&p.engine.as_str()) {
            "openai"
        } else {
            p.engine.as_str()
        };
        if preferred == "chatgpt" && crate::chatgpt::signed_in(&s.chatgpt) {
            "chatgpt"
        } else if !configured(s, preferred).is_empty() {
            preferred
        } else {
            ["openai", "gemini", "grok"]
                .into_iter()
                .find(|cand| !configured(s, cand).is_empty())
                .unwrap_or("chatgpt")
        }
    };
    resolve_model_for_provider(id, p.effective_llm_model()).to_string()
}

fn cloud_failover_providers(s: &Settings, primary: &str) -> Vec<&'static str> {
    let order: &[&str] = if primary == "gemini" {
        &["grok", "openai"]
    } else {
        &["gemini", "grok", "openai"]
    };
    order
        .iter()
        .copied()
        .filter(|&cand| cand != primary && !configured(s, cand).is_empty())
        .collect()
}

fn build_grok_responses_body(
    model: &str,
    effort: &str,
    instructions: &str,
    input: &[Value],
    defs: &[Value],
    use_web: bool,
) -> Value {
    let mut tools: Vec<Value> = defs
        .iter()
        .filter(|d| d["type"] == "function")
        .cloned()
        .collect();
    if use_web {
        tools.push(json!({"type": "web_search"}));
    }
    let mut body = json!({
        "model": model,
        "instructions": instructions,
        "input": input,
        "tools": tools,
        "store": false,
        "stream": false,
    });
    if let Some(eff) = grok_reasoning_effort(model, effort) {
        body["reasoning"] = json!({"effort": eff});
    }
    body
}

fn gemini_should_retry_without_search(err: &str) -> bool {
    let low = err.to_ascii_lowercase();
    low.contains("429")
        || low.contains("400")
        || low.contains("quota")
        || low.contains("googlesearch")
        || low.contains("unsupported")
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Turn {
    pub role: &'static str,
    pub content: String,
}

pub struct AskReply {
    pub text: String,
    pub close_dialog: bool,
    pub final_streamed: bool,
}

#[cfg_attr(not(test), allow(dead_code))]
pub async fn ask(host:&Host,s:&Settings,p:&Profile,instructions:&str,text:&str,tools:&Tools,defs:Vec<Value>)->Result<String,String>{
    ask_with_history(host, s, p, instructions, &[], text, tools, defs).await
}

pub async fn ask_with_pool(host:&Host,s:&Settings,p:&Profile,instructions:&str,text:&str,tools:&Tools,defs:Vec<Value>,gemini_pool:Option<&crate::gemini_pool::GeminiPool>)->Result<String,String>{
    ask_with_history_detail_pool(host, s, p, instructions, &[], text, tools, defs, gemini_pool)
        .await
        .map(|reply| reply.text)
}

#[cfg_attr(not(test), allow(dead_code))]
pub async fn ask_with_history(host:&Host,s:&Settings,p:&Profile,instructions:&str,history:&[Turn],text:&str,tools:&Tools,defs:Vec<Value>)->Result<String,String>{
    ask_with_history_detail(host, s, p, instructions, history, text, tools, defs)
        .await
        .map(|reply| reply.text)
}

#[cfg_attr(not(test), allow(dead_code))]
pub async fn ask_with_history_detail(host:&Host,s:&Settings,p:&Profile,instructions:&str,history:&[Turn],text:&str,tools:&Tools,defs:Vec<Value>)->Result<AskReply,String>{
    ask_with_history_detail_pool(host, s, p, instructions, history, text, tools, defs, None).await
}

fn resolve_primary_provider<'a>(s: &Settings, p: &'a Profile) -> Result<&'a str, String> {
    let explicit = p.effective_llm_engine();
    if !explicit.is_empty() {
        let id = if explicit == "live" { "openai" } else { explicit };
        if id == "chatgpt" {
            if !crate::chatgpt::signed_in(&s.chatgpt) {
                return Err("Войдите в ChatGPT в «Подключениях»".into());
            }
            return Ok("chatgpt");
        }
        if configured(s, id).is_empty() {
            return Err(match id {
                "openai" => "Добавьте ключ OpenAI в «Подключениях»",
                "gemini" => "Добавьте ключ Gemini в «Подключениях»",
                "grok" => "Добавьте ключ Grok в «Подключениях»",
                _ => "Добавьте API-ключ в «Подключениях»",
            }
            .into());
        }
        return Ok(id);
    }
    let preferred = if ["openai", "live", ""].contains(&p.engine.as_str()) {
        "openai"
    } else {
        p.engine.as_str()
    };
    if preferred == "chatgpt" && crate::chatgpt::signed_in(&s.chatgpt) {
        return Ok("chatgpt");
    }
    let id = if !configured(s, preferred).is_empty() {
        preferred
    } else {
        ["openai", "gemini", "grok"]
            .into_iter()
            .find(|cand| !configured(s, cand).is_empty())
            .unwrap_or("chatgpt")
    };
    if id == "chatgpt" && !crate::chatgpt::signed_in(&s.chatgpt) {
        return Err("Добавьте API-ключ или войдите в ChatGPT в «Подключениях»".into());
    }
    Ok(id)
}

pub fn adaptive_temperature(text: &str, reply_style: &str) -> f32 {
    let low = text.to_lowercase();
    if reply_style == "story"
        || [
            "расскажи", "сказк", "истори", "придумай", "сочини", "пошути", "анекдот",
            "факт", "интересн", "посоветуй", "что посмотреть", "что почитать", "легенд",
        ]
        .iter()
        .any(|w| low.contains(w))
    {
        return 0.90;
    }
    if [
        "включи", "выключи", "таймер", "будильник", "громче", "тише", "громкост",
        "погод", "курс", "сколько врем", "экран", "напомни", "заметк", "телеграм",
        "свет", "поставь", "стоп", "пауза", "дальше", "следующ",
    ]
    .iter()
    .any(|w| low.contains(w))
    {
        return 0.25;
    }
    0.75
}

fn gemini_stream_client(proxy: Option<&crate::vpn::Proxy>) -> Result<reqwest::Client, String> {
    let tun_key = match proxy.map(|p| p.route("gemini")) {
        Some(crate::vpn::Route::Tunnel(t)) => Some((t.socks, t.user, t.pass)),
        Some(crate::vpn::Route::Blocked(why)) => return Err(why),
        Some(crate::vpn::Route::Direct) | None => None,
    };
    let mut builder = reqwest::Client::builder()
        .user_agent(crate::net::user_agent())
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_millis(3500))
        .timeout(Duration::from_secs(14));
    if let Some((ref socks, ref user, ref pass)) = tun_key {
        let p = reqwest::Proxy::all(format!("socks5h://{socks}"))
            .map_err(|e| e.to_string())?
            .basic_auth(user, pass);
        builder = builder.proxy(p);
    }
    builder.build().map_err(|e| e.to_string())
}

pub(crate) fn gemini_generation_config(model: &str, temp: f32) -> Value {
    gemini_generation_config_for(model, temp, None)
}

pub(crate) fn gemini_generation_config_for(model: &str, temp: f32, max_tokens: Option<u32>) -> Value {
    let low = model.trim().to_ascii_lowercase();
    let mut cfg = if low.contains("flash") && !low.contains("pro") {
        json!({
            "temperature": temp,
            "thinkingConfig": {"thinkingBudget": 0}
        })
    } else {
        json!({"temperature": temp})
    };
    if let Some(n) = max_tokens {
        cfg["maxOutputTokens"] = json!(n);
    }
    cfg
}

pub(crate) fn gemini_without_thinking(body: &Value) -> Value {
    let mut b = body.clone();
    if let Some(cfg) = b.get_mut("generationConfig").and_then(Value::as_object_mut) {
        cfg.remove("thinkingConfig");
    }
    b
}

pub(crate) fn gemini_should_retry_without_thinking(err: &str) -> bool {
    let low = err.to_ascii_lowercase();
    (low.contains("thinking") && (low.contains("400") || low.contains("invalid") || low.contains("not supported") || low.contains("unknown")))
        || ((low.contains("400") || low.contains("invalid_argument")) && low.contains("invalid argument"))
}

pub async fn ask_gemini_stream(
    s: &Settings,
    p: &Profile,
    proxy: Option<&crate::vpn::Proxy>,
    instructions: &str,
    history: &[Turn],
    text: &str,
    tools: &Tools,
    defs: &[Value],
    gemini_pool: Option<&crate::gemini_pool::GeminiPool>,
    delta_tx: tokio::sync::mpsc::UnboundedSender<String>,
) -> Result<AskReply, String> {
    use futures_util::StreamExt;
    let client = gemini_stream_client(proxy)?;
    let all_keys = crate::gemini_pool::effective_keys(&s.gemini_keys, &s.gemini_key);
    if all_keys.is_empty() {
        return Err("Добавьте ключ Gemini в «Подключениях»".into());
    }
    let gem_models = gemini_candidate_models(p.effective_llm_model());
    let tz = jiff::tz::TimeZone::get(&s.timezone).unwrap_or(jiff::tz::TimeZone::UTC);
    let cands: Vec<(String, usize, String)> = if let Some(pool) = gemini_pool {
        pool.candidates(&all_keys, &s.gemini_key, &gem_models, crate::gemini_pool::now_unix())
            .into_iter()
            .take(3)
            .map(|c| (c.key, c.key_index, c.model))
            .collect()
    } else {
        gem_models
            .iter()
            .take(3)
            .map(|m| (all_keys[0].clone(), 0, m.clone()))
            .collect()
    };
    if cands.is_empty() {
        return Err("Все ключи Gemini в лимите".into());
    }
    let temp = adaptive_temperature(text, &p.reply_style);
    let mut base_contents: Vec<Value> = history
        .iter()
        .map(|t| json!({"role": if t.role == "assistant" { "model" } else { "user" }, "parts": [{"text": t.content}]}))
        .collect();
    base_contents.push(json!({"role": "user", "parts": [{"text": text}]}));
    let skip_tools = defs.is_empty() || crate::classic_voice::is_pure_avatar_gesture_turn(text);
    let declarations = if skip_tools { Vec::new() } else { crate::gemini::declarations(defs) };
    let compound_or_timer = crate::music::has_compound_or_timer_clause(&crate::fastcmd::norm_text(text));
    let max_tok = crate::classic_voice::is_pure_avatar_gesture_turn(text).then_some(96);

    let mut last_err = String::from("Все ключи Gemini в лимите");
    let num_cands = cands.len();
    for (cand_idx, (key, key_index, model)) in cands.into_iter().enumerate() {
        let mut round_contents = base_contents.clone();
        let mut music_turn = crate::music::MusicTurnTracker::default();
        let mut last_tool_result: Option<String> = None;
        let mut executed_any_tool = false;
        let mut sent_any = false;
        let mut round_failed_before_side_effect = false;
        let can_hedge_slow_first_token = cand_idx + 1 < num_cands;

        for round in 0..3 {
            let mut body = json!({
                "contents": round_contents,
                "systemInstruction": {"parts": [{"text": instructions}]},
                "generationConfig": gemini_generation_config_for(&model, temp, max_tok)
            });
            if !declarations.is_empty() {
                body["tools"] = json!([{"functionDeclarations": declarations}]);
            }
            let url = format!("https://generativelanguage.googleapis.com/v1beta/models/{model}:streamGenerateContent?alt=sse&key={key}");
            let t_req_start = std::time::Instant::now();
            let first_token_deadline = t_req_start + Duration::from_millis(2200);
            let send_fut = client.post(&url).json(&body).send();
            let resp_res = if round == 0 && can_hedge_slow_first_token {
                match tokio::time::timeout(Duration::from_millis(2000), send_fut).await {
                    Ok(r) => r,
                    Err(_) => {
                        log::warn!("Gemini ({model}): долгий ответ (>2.0 с), переключаюсь на быстрый резерв");
                        last_err = format!("Gemini stream ({model}): timeout before headers");
                        round_failed_before_side_effect = true;
                        break;
                    }
                }
            } else {
                send_fut.await
            };
            let mut resp = match resp_res {
                Ok(r) => r,
                Err(e) => {
                    last_err = format!("Gemini stream: {e}");
                    if !executed_any_tool && !sent_any {
                        round_failed_before_side_effect = true;
                        break;
                    }
                    if let Some(fallback) = last_tool_result.filter(|v| !v.trim().is_empty()) {
                        let _ = delta_tx.send(fallback.clone());
                        return Ok(AskReply { text: fallback, close_dialog: false, final_streamed: true });
                    }
                    return Err(last_err);
                }
            };
            if resp.status().as_u16() == 400 && body["generationConfig"].get("thinkingConfig").is_some() {
                let err_txt = resp.text().await.unwrap_or_default();
                let synthetic = format!("400 {err_txt}");
                if gemini_should_retry_without_thinking(&synthetic) {
                    body = gemini_without_thinking(&body);
                    resp = match client.post(&url).json(&body).send().await {
                        Ok(r) => r,
                        Err(e) => {
                            last_err = format!("Gemini stream: {e}");
                            if !executed_any_tool && !sent_any {
                                round_failed_before_side_effect = true;
                                break;
                            }
                            return Err(last_err);
                        }
                    };
                } else {
                    last_err = format!("Gemini stream HTTP 400: {}", err_txt.chars().take(180).collect::<String>());
                    if let Some(pool) = gemini_pool {
                        let failure = crate::voice_error::classify("gemini", crate::voice_error::Stage::Connect, &last_err, None, false);
                        let _ = pool.record_failure(&key, key_index, &model, &failure, crate::gemini_pool::now_unix(), &tz);
                    }
                    if !executed_any_tool && !sent_any {
                        round_failed_before_side_effect = true;
                        break;
                    }
                    return Err(last_err);
                }
            }
            if !resp.status().is_success() {
                let status_code = resp.status().as_u16();
                last_err = format!("Gemini stream HTTP {status_code}");
                if let Some(pool) = gemini_pool {
                    let failure = crate::voice_error::classify("gemini", crate::voice_error::Stage::Connect, &last_err, None, false);
                    let _ = pool.record_failure(&key, key_index, &model, &failure, crate::gemini_pool::now_unix(), &tz);
                }
                if !executed_any_tool && !sent_any {
                    round_failed_before_side_effect = true;
                    break;
                }
                return Err(last_err);
            }
            let mut stream = resp.bytes_stream();
            let mut buf = String::new();
            let mut full = String::new();
            let mut model_parts: Vec<Value> = Vec::new();
            let mut round_calls: Vec<Call> = Vec::new();
            let mut hedged_slow = false;
            loop {
                let next_item = if round == 0 && can_hedge_slow_first_token && !sent_any && round_calls.is_empty() {
                    let rem = first_token_deadline
                        .saturating_duration_since(std::time::Instant::now())
                        .max(Duration::from_millis(150));
                    match tokio::time::timeout(rem, stream.next()).await {
                        Ok(item) => item,
                        Err(_) => {
                            log::warn!("Gemini ({model}): долгий первый токен (>2.2 с), переключаюсь на быстрый резерв");
                            last_err = format!("Gemini stream ({model}): slow first token");
                            hedged_slow = true;
                            break;
                        }
                    }
                } else {
                    stream.next().await
                };
                let Some(chunk) = next_item else { break };
                let chunk = match chunk {
                    Ok(c) => c,
                    Err(e) => {
                        last_err = format!("Gemini stream read: {e}");
                        break;
                    }
                };
                buf.push_str(&String::from_utf8_lossy(&chunk));
                while let Some(pos) = buf.find('\n') {
                    let line = buf[..pos].trim().to_string();
                    buf.drain(..=pos);
                    let Some(data) = line.strip_prefix("data:").map(str::trim) else {
                        continue;
                    };
                    if data.is_empty() || data == "[DONE]" {
                        continue;
                    }
                    let Ok(val) = serde_json::from_str::<Value>(data) else {
                        continue;
                    };
                    if let Some(parts) = val.pointer("/candidates/0/content/parts").and_then(Value::as_array) {
                        for part in parts {
                            if part.get("thought").and_then(Value::as_bool) == Some(true) {
                                model_parts.push(part.clone());
                                continue;
                            }
                            if let Some(c) = part.get("functionCall").filter(|v| v.is_object()) {
                                model_parts.push(part.clone());
                                round_calls.push(Call {
                                    name: c["name"].as_str().unwrap_or("").to_string(),
                                    arguments: c["args"].to_string(),
                                    id: c["id"].as_str().unwrap_or("").to_string(),
                                });
                                continue;
                            }
                            if let Some(t) = part.get("text").and_then(Value::as_str)
                                && !t.is_empty()
                            {
                                model_parts.push(part.clone());
                                if round_calls.is_empty() {
                                    full.push_str(t);
                                    if delta_tx.send(t.to_string()).is_ok() {
                                        sent_any = true;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if hedged_slow {
                round_failed_before_side_effect = true;
                break;
            }
            if round_calls.is_empty() {
                if !full.trim().is_empty() {
                    if let Some(pool) = gemini_pool {
                        pool.record_success(&key, &model);
                    }
                    let close_dialog = music_turn.should_close(&full);
                    return Ok(AskReply {
                        text: full,
                        close_dialog,
                        final_streamed: sent_any,
                    });
                }
                if let Some(fallback) = last_tool_result.filter(|v| !v.trim().is_empty()) {
                    if !sent_any {
                        let _ = delta_tx.send(fallback.clone());
                        sent_any = true;
                    }
                    if let Some(pool) = gemini_pool {
                        pool.record_success(&key, &model);
                    }
                    return Ok(AskReply {
                        text: fallback.clone(),
                        close_dialog: music_turn.should_close(&fallback),
                        final_streamed: sent_any,
                    });
                }
                if last_err.is_empty() || last_err == "Все ключи Gemini в лимите" {
                    last_err = "Gemini stream: пустой ответ".into();
                }
                if !executed_any_tool && !sent_any {
                    round_failed_before_side_effect = true;
                    break;
                }
                return Err(last_err);
            }
            round_contents.push(json!({"role": "model", "parts": model_parts}));
            let mut fn_parts = Vec::with_capacity(round_calls.len());
            for call in round_calls {
                executed_any_tool = true;
                let result = run_tool(tools, defs, &call).await?;
                music_turn.observe_tool(&call.name, &call.arguments, &result);
                if !result.trim().is_empty() {
                    last_tool_result = Some(result.clone());
                }
                let mut value = json!({"name": call.name, "response": {"result": result}});
                if !call.id.is_empty() {
                    value["id"] = call.id.into();
                }
                fn_parts.push(json!({"functionResponse": value}));
            }
            if !compound_or_timer
                && !crate::music::wants_keep_talking(text)
                && let Some(title) = music_turn.can_instant_close()
            {
                let msg = crate::humanize::music_start_reply(&format!("Включил «{title}»."), &p.name, "", s.is_night());
                if !sent_any {
                    let _ = delta_tx.send(msg.clone());
                }
                if let Some(pool) = gemini_pool {
                    pool.record_success(&key, &model);
                }
                return Ok(AskReply {
                    text: msg,
                    close_dialog: true,
                    final_streamed: true,
                });
            }
            round_contents.push(json!({"role": "user", "parts": fn_parts}));
        }
        if !round_failed_before_side_effect {
            break;
        }
    }
    Err(last_err)
}

pub async fn ask_with_history_detail_pool(host:&Host,s:&Settings,p:&Profile,instructions:&str,history:&[Turn],text:&str,tools:&Tools,defs:Vec<Value>,gemini_pool:Option<&crate::gemini_pool::GeminiPool>)->Result<AskReply,String>{
    let explicit = p.effective_llm_engine();
    if explicit == "ollama" {
        let model_override = if !p.effective_llm_model().is_empty() {
            p.effective_llm_model()
        } else {
            s.local_llm_model.as_str()
        };
        return ask_local_ollama(host, s, model_override, instructions, history, text, tools, &defs).await;
    }
    if !explicit.is_empty() && !matches!(explicit, "openai" | "live" | "chatgpt" | "gemini" | "grok") {
        return ask_plugin(host, explicit, p.effective_llm_model(), instructions, history, text, tools, &defs).await;
    }
    let cloud_candidate = explicit.is_empty() || matches!(explicit, "openai" | "live" | "chatgpt" | "gemini" | "grok");
    let primary_res: Result<(String, &str), (String, &str)> = match resolve_primary_provider(s, p) {
        Ok("chatgpt") => {
            let res = match host.provider("chatgpt") {
                Ok(prov) => match prov.request("auth.token", Value::Null, Duration::from_secs(20)).await {
                    Ok(auth) => crate::chatgpt::ask_codex_with_history_detail(host, auth, p, instructions, history, text, Some(tools), defs.clone())
                        .await
                        .map(|r| AskReply { text: r.text, close_dialog: r.close_dialog, final_streamed: r.final_streamed }),
                    Err(e) => Err(e),
                },
                Err(e) => Err(e),
            };
            match res {
                Ok(reply) => return Ok(reply),
                Err(e) => Err((e, "chatgpt")),
            }
        }
        Ok(id) => {
            match ask_cloud_provider(host, s, p, id, false, instructions, history, text, tools, &defs, gemini_pool).await {
                Ok(reply) => return Ok(reply),
                Err(e) => Err((e, id)),
            }
        }
        Err(e) => {
            let fallback_id = if explicit == "live" { "openai" } else if !explicit.is_empty() { explicit } else { "chatgpt" };
            Err((e, fallback_id))
        }
    };
    let (primary_err, primary_id) = match primary_res {
        Ok(_) => unreachable!(),
        Err(pair) => pair,
    };
    if !primary_err.contains("необъявленный") {
        for backup_id in cloud_failover_providers(s, primary_id) {
            if host.provider(backup_id).is_err() {
                continue;
            }
            log::warn!("основной ИИ ({primary_id}) не ответил ({primary_err}), переключаюсь на резервный ({backup_id})");
            match ask_cloud_provider(host, s, p, backup_id, true, instructions, history, text, tools, &defs, gemini_pool).await {
                Ok(reply) => return Ok(reply),
                Err(backup_err) => {
                    log::warn!("резервный ИИ ({backup_id}) тоже не ответил ({backup_err})");
                }
            }
        }
        if s.local_llm_fallback && cloud_candidate {
            log::warn!("облачный ИИ недоступен ({primary_err}), переключаюсь на локальный ИИ");
            if let Ok(local_reply) = ask_local_ollama(host, s, &s.local_llm_model, instructions, history, text, tools, &defs).await {
                return Ok(local_reply);
            }
        }
    }
    Err(primary_err)
}

#[allow(clippy::too_many_arguments)]
async fn ask_cloud_provider(
    host: &Host,
    s: &Settings,
    p: &Profile,
    id: &str,
    is_failover: bool,
    instructions: &str,
    history: &[Turn],
    text: &str,
    tools: &Tools,
    defs: &[Value],
    gemini_pool: Option<&crate::gemini_pool::GeminiPool>,
) -> Result<AskReply, String> {
    let provider = host.provider(id)?;
    let key = configured(s, id);
    if key.is_empty() {
        return Err(match id {
            "openai" => "Добавьте ключ OpenAI в «Подключениях»",
            "gemini" => "Добавьте ключ Gemini в «Подключениях»",
            "grok" => "Добавьте ключ Grok в «Подключениях»",
            _ => "Добавьте API-ключ в «Подключениях»",
        }
        .into());
    }
    let requested = if is_failover { "" } else { p.effective_llm_model() };
    let model = resolve_model_for_provider(id, requested);
    let gem_models = if id == "gemini" {
        gemini_candidate_models(requested)
    } else {
        Vec::new()
    };

    let mut input: Vec<Value> = history.iter().map(|t| json!({"role": t.role, "content": t.content})).collect();
    input.push(json!({"role": "user", "content": text}));
    let mut contents: Vec<Value> = history
        .iter()
        .map(|t| json!({"role": if t.role == "assistant" { "model" } else { "user" }, "parts": [{"text": t.content}]}))
        .collect();
    contents.push(json!({"role": "user", "parts": [{"text": text}]}));

    let mut music_turn = crate::music::MusicTurnTracker::default();
    let mut last_tool_result: Option<String> = None;
    let compound_or_timer = crate::music::has_compound_or_timer_clause(&crate::fastcmd::norm_text(text));

    for _ in 0..4 {
        let req_res: Result<Value, String> = match id {
            "gemini" => {
                let use_web = p.web_search && crate::chatgpt::should_use_web_search(text);
                let temp = adaptive_temperature(text, &p.reply_style);
                let declarations = crate::gemini::declarations(defs);
                let mut body_no_search = json!({
                    "contents": contents,
                    "systemInstruction": {"parts": [{"text": instructions}]},
                    "generationConfig": {"temperature": temp}
                });
                if !declarations.is_empty() {
                    body_no_search["tools"] = json!([{"functionDeclarations": declarations}]);
                }
                let body_with_search = if use_web {
                    let mut b = json!({
                        "contents": contents,
                        "systemInstruction": {"parts": [{"text": instructions}]},
                        "generationConfig": {"temperature": temp}
                    });
                    let mut gem_tools = vec![];
                    if !declarations.is_empty() {
                        gem_tools.push(json!({"functionDeclarations": declarations}));
                    }
                    gem_tools.push(json!({"googleSearch": {}}));
                    b["tools"] = gem_tools.into();
                    Some(b)
                } else {
                    None
                };

                let tz = jiff::tz::TimeZone::get(&s.timezone).unwrap_or(jiff::tz::TimeZone::UTC);
                let all_keys = crate::gemini_pool::effective_keys(&s.gemini_keys, &s.gemini_key);
                if let Some(pool) = gemini_pool {
                    let cands = pool.candidates(&all_keys, &s.gemini_key, &gem_models, crate::gemini_pool::now_unix());
                    if cands.is_empty() {
                        let f = pool.all_exhausted_failure(&all_keys, &gem_models, crate::gemini_pool::now_unix(), &tz);
                        log::warn!("Gemini (текст): {} | Что делать: {}", f.detail, f.action);
                        Err(f.detail)
                    } else {
                        let mut reply = None;
                        let mut last_err = String::from("Все ключи Gemini в лимите");
                        for (i, cand) in cands.iter().enumerate() {
                            let mut cand_body = body_with_search.as_ref().unwrap_or(&body_no_search).clone();
                            cand_body["generationConfig"] = gemini_generation_config(&cand.model, temp);
                            let req_timeout = if i + 1 < cands.len() {
                                Duration::from_secs(15)
                            } else {
                                Duration::from_secs(60)
                            };
                            let attempt = match provider
                                .request(id, json!({"op": "text", "key": &cand.key, "model": &cand.model, "body": &cand_body}), req_timeout)
                                .await
                            {
                                Ok(val) => Ok(val),
                                Err(err) if gemini_should_retry_without_thinking(&err) => {
                                    let no_think = gemini_without_thinking(&cand_body);
                                    provider
                                        .request(id, json!({"op": "text", "key": &cand.key, "model": &cand.model, "body": &no_think}), req_timeout)
                                        .await
                                }
                                Err(err) if use_web && gemini_should_retry_without_search(&err) => {
                                    log::warn!("Gemini ({}) googleSearch отклонён ({err}), повторяю без поиска", cand.model);
                                    let mut no_search = body_no_search.clone();
                                    no_search["generationConfig"] = gemini_generation_config(&cand.model, temp);
                                    provider
                                        .request(id, json!({"op": "text", "key": &cand.key, "model": &cand.model, "body": &no_search}), req_timeout)
                                        .await
                                }
                                Err(err) => Err(err),
                            };
                            match attempt {
                                Ok(val) => {
                                    pool.record_success(&cand.key, &cand.model);
                                    reply = Some(val);
                                    break;
                                }
                                Err(err) => {
                                    let failure = crate::voice_error::classify("gemini", crate::voice_error::Stage::Connect, &err, None, false);
                                    if let Some(ev) = pool.record_failure(&cand.key, cand.key_index, &cand.model, &failure, crate::gemini_pool::now_unix(), &tz) {
                                        if let Some(next) = cands.get(i + 1) {
                                            log::warn!("Gemini (текст): {}. Переключаюсь на ключ #{} ({}) / {}.", ev.summary, next.key_index + 1, next.tail, next.model);
                                            continue;
                                        }
                                        let final_f = pool.all_exhausted_failure(&all_keys, &gem_models, crate::gemini_pool::now_unix(), &tz);
                                        log::warn!("Gemini (текст): {} | Что делать: {}", final_f.detail, final_f.action);
                                        last_err = final_f.detail;
                                        break;
                                    }
                                    if let Some(next) = cands.get(i + 1)
                                        && next.model != cand.model
                                    {
                                        log::warn!("Gemini ({}) не ответил ({err}), пробую модель {}", cand.model, next.model);
                                        last_err = err;
                                        continue;
                                    }
                                    last_err = err;
                                    break;
                                }
                            }
                        }
                        reply.ok_or(last_err)
                    }
                } else {
                    let mut reply = None;
                    let mut last_err = String::from("Gemini не ответил");
                    for m in &gem_models {
                        let primary_body = body_with_search.as_ref().unwrap_or(&body_no_search);
                        let attempt = match provider
                            .request(id, json!({"op": "text", "key": key, "model": m, "body": primary_body}), Duration::from_secs(60))
                            .await
                        {
                            Ok(val) => Ok(val),
                            Err(err) if use_web && gemini_should_retry_without_search(&err) => {
                                provider
                                    .request(id, json!({"op": "text", "key": key, "model": m, "body": &body_no_search}), Duration::from_secs(60))
                                    .await
                            }
                            Err(err) => Err(err),
                        };
                        match attempt {
                            Ok(val) => {
                                reply = Some(val);
                                break;
                            }
                            Err(err) => {
                                last_err = err;
                            }
                        }
                    }
                    reply.ok_or(last_err)
                }
            }
            "grok" => {
                let body = build_grok_responses_body(model, &p.effort, instructions, &input, defs, p.web_search);
                provider
                    .request(id, json!({"op": "text", "key": key, "model": model, "body": body}), Duration::from_secs(60))
                    .await
            }
            _ => {
                let use_web = p.web_search && crate::chatgpt::should_use_web_search(text);
                let mut oa_tools = defs.to_vec();
                if use_web {
                    oa_tools.push(json!({"type": "web_search"}));
                }
                let body = json!({
                    "model": model,
                    "instructions": instructions,
                    "input": input,
                    "tools": oa_tools,
                    "reasoning": {"effort": crate::chatgpt::effort(model, &p.effort)},
                    "store": false,
                    "stream": false
                });
                provider
                    .request(id, json!({"op": "text", "key": key, "model": model, "body": body}), Duration::from_secs(60))
                    .await
            }
        };

        let response = match req_res {
            Ok(val) => val,
            Err(err) => {
                if let Some(fallback) = last_tool_result.filter(|s| !s.trim().is_empty()) {
                    let close_dialog = music_turn.should_close(&fallback);
                    return Ok(AskReply { text: fallback, close_dialog, final_streamed: false });
                }
                return Err(err);
            }
        };

        let (answer, calls) = decode(id, &response)?;
        if response["candidates"][0].get("groundingMetadata").is_some()
            || response["output"].as_array().is_some_and(|items| items.iter().any(|item| item["type"] == "web_search_call"))
        {
            music_turn.note_other();
        }
        if calls.is_empty() {
            if answer.trim().is_empty() {
                if let Some(fallback) = last_tool_result.filter(|s| !s.trim().is_empty()) {
                    let close_dialog = music_turn.should_close(&fallback);
                    return Ok(AskReply { text: fallback, close_dialog, final_streamed: false });
                }
                return Err("Модель ничего не ответила".into());
            } else {
                let close_dialog = music_turn.should_close(&answer);
                return Ok(AskReply { text: answer, close_dialog, final_streamed: false });
            }
        }
        match id {
            "gemini" => contents.push(response["candidates"][0]["content"].clone()),
            _ => input.extend(response["output"].as_array().cloned().unwrap_or_default()),
        }
        let mut gemini_results = vec![];
        for call in calls {
            let result = run_tool(tools, defs, &call).await?;
            music_turn.observe_tool(&call.name, &call.arguments, &result);
            if !result.trim().is_empty() {
                last_tool_result = Some(result.clone());
            }
            match id {
                "gemini" => {
                    let mut value = json!({"name": call.name, "response": {"result": result}});
                    if !call.id.is_empty() {
                        value["id"] = call.id.into();
                    }
                    gemini_results.push(json!({"functionResponse": value}));
                }
                _ => input.push(json!({"type": "function_call_output", "call_id": call.id, "output": result})),
            }
        }
        if !gemini_results.is_empty() {
            contents.push(json!({"role": "user", "parts": gemini_results}));
        }
        if !compound_or_timer
            && !crate::music::wants_keep_talking(text)
            && let Some(title) = music_turn.can_instant_close()
        {
            let reply_text = crate::humanize::music_start_reply(&format!("Включил «{title}»."), &p.name, "", s.is_night());
            return Ok(AskReply {
                text: reply_text,
                close_dialog: true,
                final_streamed: false,
            });
        }
    }
    Err("Модель не закончила за 4 шага".into())
}
async fn run_tool(tools: &Tools, defs: &[Value], call: &Call) -> Result<String, String> {
    if call.name.is_empty() || call.name.len() > 100 || call.arguments.len() > 256 * 1024 {
        return Err("Неверный вызов инструмента".into());
    }
    if !defs.iter().any(|def| def["name"] == call.name) {
        return Err("Модель вызвала необъявленный инструмент".into());
    }
    let limit = match call.name.as_str() {
        "play_music" | "manage_podcasts" => 20,
        "music_control" => 15,
        "look_at_screen" | "start_notebook_podcast" => 40,
        _ => 12,
    };
    Ok(match tokio::time::timeout(Duration::from_secs(limit), tools.call(&call.name, &call.arguments)).await {
        Ok(result) => result,
        Err(_) => {
            if call.name == "play_music" {
                tools.cancel_loading_music().await;
            }
            format!("Инструмент не ответил за {limit} с")
        }
    })
}

fn local_ollama_schemas(defs: &[Value]) -> Vec<Value> {
    defs.iter()
        .filter(|d| {
            d["type"] == "function"
                && !matches!(
                    d["name"].as_str(),
                    Some("home_assistant" | "xiaomi_home" | "smart_life" | "smart_home")
                )
        })
        .map(|def| {
            json!({
                "type": "function",
                "function": {
                    "name": def["name"],
                    "description": def["description"],
                    "parameters": def["parameters"],
                }
            })
        })
        .collect()
}

fn has_avatar_gesture_hint(text: &str) -> bool {
    let low = text.to_lowercase().replace('ё', "е");
    const HINTS: &[&str] = &[
        "помаш", "махай", "махни", "кулак", "прыг", "подпрыг", "поклон",
        "покрут", "крут", "кивн", "покачай", "подойд", "ближе", "отойд",
        "дальше", "улыбн", "разозл", "удив", "груст", "жест", "анимац", "эмоц",
        "сядь", "садис", "присяд", "беги", "побеж", "отжим", "отожм",
        "кувыр", "сальто", "стреля", "прицел", "растяж", "выгни",
        "танц", "станц", "потанц", "боевой",
        "дерис", "дереш", "драт", "подрат", "драк", "бокс", "спарринг",
        "тайдзюцу", "удар", "выпад", "прием", "движен", "действ", "примен",
        "покажи", "тренир", "смей", "плеч", "хлоп", "аплод", "флип",
        "куна", "сюрикен", "лотос",
    ];
    HINTS.iter().any(|kw| low.contains(kw))
}

fn local_ollama_schemas_for_text(defs: &[Value], text: &str) -> Vec<Value> {
    if is_fast_local_eligible(text) && !has_avatar_gesture_hint(text) {
        return Vec::new();
    }
    local_ollama_schemas(defs)
}

static LOCAL_FAST_HEALTH: std::sync::LazyLock<std::sync::Mutex<Option<(std::time::Instant, bool, String)>>> =
    std::sync::LazyLock::new(std::sync::Mutex::default);

/// Подходит ли реплика для сверхбыстрого локального роутера (Ollama на домашнем GPU):
/// только короткие повседневные фразы/команды, не требующие веб-поиска, творческих историй или глубокого анализа.
#[allow(dead_code)]
pub fn is_fast_local_eligible(text: &str) -> bool {
    let trimmed = text.trim();
    let chars = trimmed.chars().count();
    if chars < 2 || chars > 96 {
        return false;
    }
    if crate::chatgpt::should_use_web_search(trimmed) {
        return false;
    }
    let low = trimmed.to_lowercase().replace('ё', "е");
    const CLOUD_ONLY: &[&str] = &[
        "расскаж", "сказк", "истор", "объясн", "подробн", "напиш", "код", "програм",
        "перевед", "сочин", "стих", "посовет", "сравн", "почему", "как устроен",
        "рецепт", "подкаст", "урок", "курс", "заметк", "экран", "скрин", "новост",
        "погод", "курс ", "доллар", "биткоин", "сколько стоит", "найди", "поищи",
        "загугл", "вспомни", "забудь", "запомни", "включи", "поставь", "выключи",
        "музык", "трек", "песн", "плейлист", "радио", "камин", "таймер", "будильник",
        "свет", "ламп", "пылесос", "кондиц",
        "громк", "тише", "убав", "прибав", "добав", "список", "покуп",
        "телеграм", "скинь", "отправ", "брифинг", "сводк", "викторин",
        "игр", "книг", "позови", "переключ", "пауз", "стоп", "дальше",
        "следующ", "лайк", "движен", "действ", "дереш", "дерис", "драт",
    ];
    if CLOUD_ONLY.iter().any(|kw| low.contains(kw)) {
        return false;
    }
    true
}

pub fn is_small_ollama_model(name: &str) -> bool {
    let low = name.trim().to_lowercase();
    let mut found_size = false;
    for raw_tok in low.split(|c: char| matches!(c, ':' | '-' | '_' | '/' | ' ')) {
        let tok = raw_tok.trim();
        let tok = tok.strip_prefix('a').filter(|rest| rest.ends_with('b')).unwrap_or(tok);
        if let Some(num_str) = tok.strip_suffix('b')
            && !num_str.is_empty()
            && let Ok(b) = num_str.parse::<f32>()
        {
            found_size = true;
            if b > 4.5 {
                return false;
            }
        }
    }
    found_size || low.contains("mini") || low.contains("nano")
}

async fn fast_local_model_if_healthy(host: &Host, configured_model: &str) -> Option<String> {
    if let Ok(guard) = LOCAL_FAST_HEALTH.lock()
        && let Some((ts, ok, ref mdl)) = *guard
        && ts.elapsed() < Duration::from_secs(30)
    {
        return ok.then(|| mdl.clone());
    }
    let srv = crate::tools::local_voice_url(host);
    let resp = crate::net::direct()
        .get(format!("{srv}/llm/models"))
        .timeout(Duration::from_millis(1200))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        if let Ok(mut guard) = LOCAL_FAST_HEALTH.lock() {
            *guard = Some((std::time::Instant::now(), false, String::new()));
        }
        return None;
    }
    let data: Value = resp.json().await.ok()?;
    let online = data["online"].as_bool().unwrap_or(false);
    let models: Vec<String> = data["models"]
        .as_array()
        .map(|arr| arr.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default();
    if !online || models.is_empty() {
        if let Ok(mut guard) = LOCAL_FAST_HEALTH.lock() {
            *guard = Some((std::time::Instant::now(), false, String::new()));
        }
        return None;
    }
    // Для быстрого роутера/фолбэка берём только компактную модель (<= 4.5B), не затрагивая 26B+ MoE с суффиксом «a4b».
    let chosen = models
        .iter()
        .find(|m| is_small_ollama_model(m))
        .cloned()
        .or_else(|| {
            let pref = configured_model.trim();
            if !pref.is_empty() && models.iter().any(|m| m == pref) {
                Some(pref.to_string())
            } else {
                models.first().cloned()
            }
        })
        .unwrap_or_default();
    let ok = !chosen.is_empty();
    if let Ok(mut guard) = LOCAL_FAST_HEALTH.lock() {
        *guard = Some((std::time::Instant::now(), ok, chosen.clone()));
    }
    ok.then_some(chosen)
}

/// Попытка быстрого ответа через локальную Ollama (таймаут 4.5 с, без инструментов) для короткого smalltalk;
/// при недоступности, задержке или неуверенности мгновенно возвращает None → основной облачный LLM.
#[allow(dead_code)]
pub async fn try_fast_local_reply(
    host: &Host,
    s: &Settings,
    instructions: &str,
    history: &[Turn],
    text: &str,
) -> Option<AskReply> {
    if !s.local_llm_fallback || !is_fast_local_eligible(text) {
        return None;
    }
    let model = fast_local_model_if_healthy(host, &s.local_llm_model).await?;
    let srv = crate::tools::local_voice_url(host);
    // Компактный системный промпт: сохраняем характер персонажа, не перегружая малую модель
    let compact_sys: String = instructions.chars().take(1400).collect();
    let mut messages = Vec::with_capacity(history.len().min(4) + 2);
    messages.push(json!({"role": "system", "content": compact_sys}));
    for turn in history.iter().rev().take(4).rev() {
        messages.push(json!({"role": turn.role, "content": turn.content}));
    }
    messages.push(json!({"role": "user", "content": text}));

    let resp = crate::net::direct()
        .post(format!("{srv}/llm/chat"))
        .json(&json!({"model": model, "messages": messages, "tools": []}))
        .timeout(Duration::from_millis(4500))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let data: Value = resp.json().await.ok()?;
    let answer = data["text"].as_str().unwrap_or_default().trim();
    if answer.is_empty() || answer.chars().count() > 600 {
        return None;
    }
    log::info!("быстрый локальный роутер ({model}): ответил без облака");
    Some(AskReply {
        text: answer.to_string(),
        close_dialog: false,
        final_streamed: false,
    })
}

pub async fn ask_local_ollama_stream(
    host: &Host,
    s: &Settings,
    model_override: &str,
    instructions: &str,
    history: &[Turn],
    text: &str,
    defs: &[Value],
    delta_tx: tokio::sync::mpsc::UnboundedSender<String>,
) -> Result<AskReply, String> {
    use futures_util::StreamExt;
    let srv = crate::tools::local_voice_url(host);
    let schemas = local_ollama_schemas_for_text(defs, text);
    let mut messages = Vec::with_capacity(history.len() + 2);
    messages.push(json!({"role": "system", "content": instructions}));
    for turn in history {
        messages.push(json!({"role": turn.role, "content": turn.content}));
    }
    messages.push(json!({"role": "user", "content": text}));
    let model = model_override.trim();
    let temp = adaptive_temperature(text, &s.active_profile().reply_style);
    let mut payload = json!({
        "messages": messages,
        "tools": schemas,
        "temperature": temp,
    });
    if !model.is_empty() {
        payload["model"] = json!(model);
    }
    let resp = crate::net::direct()
        .post(format!("{srv}/llm/chat/stream"))
        .json(&payload)
        .timeout(Duration::from_secs(75))
        .send()
        .await
        .map_err(|e| format!("Basalt stream: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Basalt stream HTTP {}", resp.status().as_u16()));
    }
    let mut stream = resp.bytes_stream();
    let mut buf = String::new();
    let mut full = String::new();
    let mut sent_any = false;
    loop {
        let next_item = if !sent_any {
            match tokio::time::timeout(Duration::from_secs(10), stream.next()).await {
                Ok(item) => item,
                Err(_) => return Err("Basalt stream: таймаут первого ответа (10 с)".into()),
            }
        } else {
            stream.next().await
        };
        let Some(chunk) = next_item else { break };
        let chunk = chunk.map_err(|e| format!("Basalt stream read: {e}"))?;
        buf.push_str(&String::from_utf8_lossy(&chunk));
        while let Some(pos) = buf.find('\n') {
            let line = buf[..pos].trim().to_string();
            buf.drain(..=pos);
            let Some(data) = line.strip_prefix("data:").map(str::trim) else {
                continue;
            };
            if data.is_empty() || data == "[DONE]" {
                continue;
            }
            let Ok(val) = serde_json::from_str::<Value>(data) else {
                continue;
            };
            if val.get("tool_call").and_then(Value::as_bool) == Some(true) {
                return Err("tool_call".into());
            }
            if let Some(err) = val.get("error").and_then(Value::as_str) {
                return Err(err.to_string());
            }
            if let Some(delta) = val.get("delta").and_then(Value::as_str)
                && !delta.is_empty()
            {
                full.push_str(delta);
                if delta_tx.send(delta.to_string()).is_ok() {
                    sent_any = true;
                }
            }
        }
    }
    if full.trim().is_empty() {
        return Err("Basalt stream: пустой ответ".into());
    }
    Ok(AskReply {
        text: full,
        close_dialog: false,
        final_streamed: sent_any,
    })
}

pub async fn ask_local_ollama(
    host: &Host,
    _s: &Settings,
    model_override: &str,
    instructions: &str,
    history: &[Turn],
    text: &str,
    tools: &Tools,
    defs: &[Value],
) -> Result<AskReply, String> {
    let srv = crate::tools::local_voice_url(host);
    let schemas = local_ollama_schemas_for_text(defs, text);
    let mut messages = Vec::with_capacity(history.len() + 2);
    messages.push(json!({"role": "system", "content": instructions}));
    for turn in history {
        messages.push(json!({"role": turn.role, "content": turn.content}));
    }
    messages.push(json!({"role": "user", "content": text}));

    let mut music_turn = crate::music::MusicTurnTracker::default();
    let mut last_tool_result: Option<String> = None;
    let compound_or_timer = crate::music::has_compound_or_timer_clause(&crate::fastcmd::norm_text(text));
    let preferred_small = if model_override.trim().is_empty() {
        fast_local_model_if_healthy(host, "").await.unwrap_or_default()
    } else {
        model_override.trim().to_string()
    };
    let model = preferred_small.as_str();

    for _ in 0..4 {
        let temp = adaptive_temperature(text, &_s.active_profile().reply_style);
        let mut payload = json!({
            "messages": messages,
            "tools": schemas,
            "temperature": temp,
        });
        if !model.is_empty() {
            payload["model"] = json!(model);
        }
        let resp = crate::net::direct()
            .post(format!("{srv}/llm/chat"))
            .json(&payload)
            .timeout(Duration::from_secs(75))
            .send()
            .await
            .map_err(|e| format!("Локальный ИИ недоступен: {e}"))?;
        let status = resp.status();
        let data: Value = resp.json().await.unwrap_or_default();
        if !status.is_success() {
            let msg = data["detail"].as_str().unwrap_or("Ошибка локального ИИ");
            return Err(msg.to_string());
        }

        let answer = data["text"].as_str().unwrap_or_default().trim();
        let calls = data.get("tool_calls").and_then(Value::as_array).filter(|c| !c.is_empty());
        let Some(calls) = calls else {
            if answer.is_empty() {
                if let Some(fallback) = last_tool_result.filter(|s| !s.trim().is_empty()) {
                    return Ok(AskReply {
                        text: fallback.clone(),
                        close_dialog: music_turn.should_close(&fallback),
                        final_streamed: false,
                    });
                }
                return Err("Локальный ИИ ничего не ответил".into());
            }
            return Ok(AskReply {
                text: answer.to_string(),
                close_dialog: music_turn.should_close(answer),
                final_streamed: false,
            });
        };
        if calls.len() > 16 {
            return Err("Локальный ИИ вернул слишком много вызовов инструментов".into());
        }

        let mut parsed = Vec::with_capacity(calls.len());
        let mut ids = std::collections::HashSet::new();
        for (idx, call) in calls.iter().enumerate() {
            let id = call["id"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 128)
                .map(str::to_string)
                .unwrap_or_else(|| format!("ollama_{idx}"));
            let name = call["name"].as_str().ok_or("Неверный вызов инструмента от локального ИИ")?;
            let arguments = call["arguments"].as_str().unwrap_or("{}");
            if !ids.insert(id.clone())
                || arguments.len() > 32 * 1024
                || !serde_json::from_str::<Value>(arguments).is_ok_and(|v| v.is_object())
                || !schemas.iter().any(|s| s["function"]["name"] == name)
            {
                return Err("Локальный ИИ вызвал неверный или необъявленный инструмент".into());
            }
            parsed.push(Call {
                id,
                name: name.to_string(),
                arguments: arguments.to_string(),
            });
        }
        let tool_calls: Vec<_> = parsed
            .iter()
            .map(|c| {
                json!({
                    "id": c.id,
                    "type": "function",
                    "function": {"name": c.name, "arguments": c.arguments}
                })
            })
            .collect();
        messages.push(json!({"role": "assistant", "content": answer, "tool_calls": tool_calls}));
        for call in parsed {
            let output = run_tool(tools, defs, &call).await?;
            music_turn.observe_tool(&call.name, &call.arguments, &output);
            if !output.trim().is_empty() {
                last_tool_result = Some(output.clone());
            }
            messages.push(json!({"role": "tool", "tool_call_id": call.id, "content": output}));
        }
        if !compound_or_timer
            && !crate::music::wants_keep_talking(text)
            && let Some(title) = music_turn.can_instant_close()
        {
            return Ok(AskReply {
                text: format!("Включил «{title}»."),
                close_dialog: true,
                final_streamed: false,
            });
        }
    }

    Err("Локальный ИИ не закончил за 4 шага".into())
}

async fn ask_plugin(host: &Host, id: &str, model: &str, instructions: &str, history: &[Turn], text: &str, tools: &Tools, defs: &[Value]) -> Result<AskReply, String> {
    let mut messages = Vec::with_capacity(history.len() + 2);
    messages.push(json!({"role":"system","content":instructions}));
    for turn in history {
        messages.push(json!({"role":turn.role,"content":turn.content}));
    }
    messages.push(json!({"role":"user","content":text}));
    let schemas: Vec<_> = defs.iter().filter(|def| def["type"] == "function").map(|def| {
        json!({"type":"function","function":{"name":def["name"],"description":def["description"],"parameters":def["parameters"]}})
    }).collect();
    let mut music_turn = crate::music::MusicTurnTracker::default();
    let mut last_tool_result: Option<String> = None;
    let compound_or_timer = crate::music::has_compound_or_timer_clause(&crate::fastcmd::norm_text(text));
    for _ in 0..4 {
        let mut payload = json!({"messages":messages,"tools":schemas});
        if !model.is_empty() {
            payload["model"] = json!(model);
        }
        let response = host.plugin_chat(id, payload).await?;
        let answer = response.as_str().or_else(|| response["text"].as_str()).unwrap_or_default().trim();
        let Some(calls) = response.get("tool_calls").and_then(Value::as_array).filter(|calls| !calls.is_empty()) else {
            if answer.is_empty() {
                if let Some(fallback) = last_tool_result.filter(|s| !s.trim().is_empty()) {
                    return Ok(AskReply {
                        text: fallback.clone(),
                        close_dialog: music_turn.should_close(&fallback),
                        final_streamed: false,
                    });
                }
                return Err("Текстовый плагин вернул пустой ответ".into());
            }
            if answer.len() > 32 * 1024 {
                return Err("Текстовый плагин вернул слишком длинный ответ".into());
            }
            return Ok(AskReply {
                text: answer.to_owned(),
                close_dialog: music_turn.should_close(answer),
                final_streamed: false,
            });
        };
        if calls.len() > 16 { return Err("Плагин вернул слишком много вызовов инструментов".into()); }
        let mut parsed = Vec::with_capacity(calls.len());
        let mut ids = std::collections::HashSet::new();
        for call in calls {
            let field = |key| call[key].as_str().ok_or("Неверный вызов инструмента от плагина");
            let id = field("id")?;
            let name = field("name")?;
            let arguments = field("arguments")?;
            if id.is_empty() || id.len() > 128 || !ids.insert(id)
                || arguments.len() > 32 * 1024 || !serde_json::from_str::<Value>(arguments).is_ok_and(|v| v.is_object())
                || !schemas.iter().any(|schema| schema["function"]["name"] == name)
            {
                return Err("Плагин вернул неверный или необъявленный инструмент".into());
            }
            parsed.push(Call { id: id.into(), name: name.into(), arguments: arguments.into() });
        }
        let tool_calls: Vec<_> = parsed.iter().map(|call| json!({"id":call.id,"type":"function","function":{"name":call.name,"arguments":call.arguments}})).collect();
        messages.push(json!({"role":"assistant","content":answer,"tool_calls":tool_calls}));
        for call in parsed {
            let output = run_tool(tools, defs, &call).await?;
            music_turn.observe_tool(&call.name, &call.arguments, &output);
            if !output.trim().is_empty() {
                last_tool_result = Some(output.clone());
            }
            messages.push(json!({"role":"tool","tool_call_id":call.id,"content":output}));
        }
        if !compound_or_timer
            && !crate::music::wants_keep_talking(text)
            && let Some(title) = music_turn.can_instant_close()
        {
            return Ok(AskReply {
                text: format!("Включил «{title}»."),
                close_dialog: true,
                final_streamed: false,
            });
        }
    }
    Err("Текстовый плагин не закончил за 5 шагов".into())
}

struct Call {name:String,arguments:String,id:String}

/// Анализ скриншота экрана: сначала через активный облачный VLM (OpenAI/Gemini/ChatGPT),
/// при отсутствии ключа или ошибке — автоматический локальный фолбэк на `jarvis-voice /vision` (Ollama VLM).
pub async fn ask_vision(
    host: &Host,
    s: &Settings,
    p: &Profile,
    voice_srv: &str,
    question: &str,
    jpeg_bytes: &[u8],
) -> Result<String, String> {
    use base64::Engine as _;
    let b64 = base64::engine::general_purpose::STANDARD.encode(jpeg_bytes);
    let data_url = format!("data:image/jpeg;base64,{b64}");
    let prompt = format!(
        "Ты голосовой помощник и видишь скриншот экрана компьютера хозяина. Ответь коротко, по-русски и по сути (2–3 предложения, без Markdown). Запрос: {}",
        question.trim()
    );

    let preferred = p.effective_llm_engine();
    let mut order: Vec<&str> = Vec::new();
    if matches!(preferred, "openai" | "gemini" | "grok" | "chatgpt") {
        order.push(preferred);
    }
    for cand in ["openai", "gemini", "grok", "chatgpt"] {
        if !order.contains(&cand) {
            order.push(cand);
        }
    }

    for prov_id in order {
        let ready = if prov_id == "chatgpt" {
            crate::chatgpt::signed_in(&s.chatgpt) && host.provider("chatgpt").is_ok()
        } else {
            !configured(s, prov_id).is_empty() && host.provider(prov_id).is_ok()
        };
        if !ready {
            continue;
        }
        let attempt: Result<String, String> = match prov_id {
            "gemini" => {
                let model = if p.effective_llm_model().starts_with("gemini-") {
                    p.effective_llm_model()
                } else {
                    GEMINI_TEXT_MODEL
                };
                let body = json!({
                    "contents": [{
                        "role": "user",
                        "parts": [
                            {"text": &prompt},
                            {"inlineData": {"mimeType": "image/jpeg", "data": &b64}}
                        ]
                    }]
                });
                match host
                    .provider("gemini")?
                    .request(
                        "gemini",
                        json!({"op": "text", "key": configured(s, "gemini"), "model": model, "body": body}),
                        Duration::from_secs(30),
                    )
                    .await
                {
                    Ok(v) => decode("gemini", &v).map(|(ans, _)| ans),
                    Err(e) => Err(e),
                }
            }
            "openai" => {
                let requested = p.effective_llm_model();
                let model = if requested.is_empty() || requested.starts_with("gpt-6") {
                    "gpt-4o-mini"
                } else {
                    requested
                };
                let body = json!({
                    "model": model,
                    "input": [{
                        "role": "user",
                        "content": [
                            {"type": "input_text", "text": &prompt},
                            {"type": "input_image", "image_url": &data_url}
                        ]
                    }],
                    "store": false,
                    "stream": false
                });
                match host
                    .provider("openai")?
                    .request(
                        "openai",
                        json!({"op": "text", "key": &s.openai_key, "model": model, "body": body}),
                        Duration::from_secs(30),
                    )
                    .await
                {
                    Ok(v) => decode("openai", &v).map(|(ans, _)| ans),
                    Err(e) => Err(e),
                }
            }
            "grok" => {
                let requested = p.effective_llm_model();
                let model = if requested.starts_with("grok-") {
                    requested
                } else {
                    GROK_TEXT_MODEL
                };
                let body = json!({
                    "model": model,
                    "input": [{
                        "role": "user",
                        "content": [
                            {"type": "input_text", "text": &prompt},
                            {"type": "input_image", "image_url": &data_url}
                        ]
                    }],
                    "store": false,
                    "stream": false
                });
                match host
                    .provider("grok")?
                    .request(
                        "grok",
                        json!({"op": "text", "key": configured(s, "grok"), "model": model, "body": body}),
                        Duration::from_secs(30),
                    )
                    .await
                {
                    Ok(v) => decode("grok", &v).map(|(ans, _)| ans),
                    Err(e) => Err(e),
                }
            }
            "chatgpt" => {
                let auth = host
                    .provider("chatgpt")?
                    .request("auth.token", Value::Null, Duration::from_secs(15))
                    .await;
                if let Ok(auth_val) = auth {
                    let model = if p.effective_llm_model().is_empty() {
                        crate::settings::BACKEND_MODELS[0]
                    } else {
                        p.effective_llm_model()
                    };
                    let body = json!({
                        "model": model,
                        "instructions": "Ответь коротко и по-русски на вопрос по скриншоту экрана.",
                        "input": [{
                            "type": "message",
                            "role": "user",
                            "content": [
                                {"type": "input_text", "text": &prompt},
                                {"type": "input_image", "image_url": &data_url}
                            ]
                        }],
                        "tools": [],
                        "tool_choice": "none",
                        "parallel_tool_calls": false,
                        "reasoning": {"effort": crate::chatgpt::effort(model, &p.effort)},
                        "store": false,
                        "stream": true,
                        "include": []
                    });
                    match host
                        .provider("chatgpt")?
                        .request(
                            "codex.request",
                            json!({"auth": auth_val, "session": crate::chatgpt::new_id(), "body": body}),
                            Duration::from_secs(35),
                        )
                        .await
                    {
                        Ok(r) => Ok(r.get("answer").or(r.get("Answer")).and_then(Value::as_str).unwrap_or("").trim().to_string()),
                        Err(e) => Err(e),
                    }
                } else {
                    Err("ChatGPT auth unavailable".into())
                }
            }
            _ => Err("unsupported".into()),
        };
        if let Ok(ans) = attempt
            && !ans.trim().is_empty()
        {
            return Ok(ans.trim().to_string());
        }
    }

    // Локальный GPU-фолбэк (Ollama Vision в jarvis-voice)
    let resp = crate::net::direct()
        .post(format!("{}/vision", voice_srv.trim_end_matches('/')))
        .json(&json!({"image_b64": b64, "prompt": prompt}))
        .timeout(Duration::from_secs(45))
        .send()
        .await
        .map_err(|e| format!("Vision недоступен: {e}"))?;
    let status = resp.status();
    let v: Value = resp.json().await.unwrap_or_default();
    if !status.is_success() {
        let msg = v["detail"].as_str().unwrap_or("Локальная vision-модель не смогла проанализировать экран");
        return Err(msg.to_string());
    }
    let ans = v["text"].as_str().unwrap_or("").trim().to_string();
    if ans.is_empty() {
        Err("Пустой ответ от vision-модели".into())
    } else {
        Ok(ans)
    }
}
fn decode(id:&str,response:&Value)->Result<(String,Vec<Call>),String>{
    let mut answer=String::new();let mut calls=vec![];
    let field=|v:&Value,k:&str|v[k].as_str().unwrap_or("").to_string();
    let decode_responses = |items: &[Value], answer: &mut String, calls: &mut Vec<Call>| {
        for item in items {
            match item["type"].as_str() {
                Some("function_call") => calls.push(Call {
                    name: field(item, "name"),
                    arguments: field(item, "arguments"),
                    id: field(item, "call_id"),
                }),
                Some("message") => {
                    for part in item["content"].as_array().into_iter().flatten() {
                        if part["type"] == "output_text" {
                            answer.push_str(&field(part, "text"));
                        }
                    }
                }
                _ => {}
            }
        }
    };
    match id {
        "gemini"=>{
            let parts=response["candidates"][0]["content"]["parts"].as_array().ok_or("Gemini не вернул ответ")?;
            for part in parts {if let Some(text)=part["text"].as_str().filter(|_|part["thought"]!=true){answer.push_str(text);}if part["functionCall"].is_object(){let c=&part["functionCall"];calls.push(Call{name:field(c,"name"),arguments:c["args"].to_string(),id:field(c,"id")});}}
        },
        "grok"=>{
            if let Some(items) = response["output"].as_array() {
                decode_responses(items, &mut answer, &mut calls);
            } else {
                let message=&response["choices"][0]["message"];
                answer=field(message,"content");
                for call in message["tool_calls"].as_array().into_iter().flatten(){
                    calls.push(Call{name:field(&call["function"],"name"),arguments:field(&call["function"],"arguments"),id:field(call,"id")});
                }
            }
        },
        _=>{
            let items = response["output"].as_array().ok_or("OpenAI не вернул output")?;
            decode_responses(items, &mut answer, &mut calls);
        },
    }
    if calls.len()>32{return Err("Модель вернула слишком много инструментов".into());}Ok((answer,calls))
}
#[cfg(test)]mod tests{use super::*;
    #[test]
    fn adaptive_temperature_matches_intent() {
        assert!((adaptive_temperature("расскажи интересную историю", "") - 0.90).abs() < 1e-6);
        assert!((adaptive_temperature("привет", "story") - 0.90).abs() < 1e-6);
        assert!((adaptive_temperature("поставь таймер на 5 минут", "") - 0.25).abs() < 1e-6);
        assert!((adaptive_temperature("включи музыку", "") - 0.25).abs() < 1e-6);
        assert!((adaptive_temperature("как у тебя дела", "") - 0.75).abs() < 1e-6);
    }

    #[test]
    fn is_small_ollama_model_checks_parameter_size() {
        assert!(is_small_ollama_model("qwen3.5:2b"));
        assert!(is_small_ollama_model("qwen2.5:3b-instruct"));
        assert!(is_small_ollama_model("phi4-mini:latest"));
        assert!(!is_small_ollama_model("gemma4-26b-a4b:latest"));
        assert!(!is_small_ollama_model("qwen3:14b"));
    }

    #[test]fn decodes_provider_tool_calls_without_speaking_thoughts(){
    let (answer,calls)=decode("gemini",&json!({"candidates":[{"content":{"parts":[{"text":"private","thought":true},{"text":"Ответ"},{"functionCall":{"name":"test","args":{"a":1},"id":"x"}}]}}]})).unwrap();assert_eq!(answer,"Ответ");assert_eq!(calls[0].name,"test");assert_eq!(calls[0].arguments,"{\"a\":1}");
    let (_,calls)=decode("openai",&json!({"output":[{"type":"function_call","name":"x","arguments":"{}","call_id":"id"}]})).unwrap();assert_eq!(calls[0].id,"id");
}

    #[test]
    fn grok_reasoning_effort_guards_unsupported_models_and_none() {
        assert_eq!(grok_reasoning_effort("grok-4.7", "none"), Some("low"));
        assert_eq!(grok_reasoning_effort("grok-4.7", ""), Some("low"));
        assert_eq!(grok_reasoning_effort("grok-4.7", "low"), Some("low"));
        assert_eq!(grok_reasoning_effort("grok-4.7", "medium"), Some("medium"));
        assert_eq!(grok_reasoning_effort("grok-4.7", "high"), Some("high"));
        assert_eq!(grok_reasoning_effort("grok-4.20-0309-reasoning", "low"), None);
        assert_eq!(grok_reasoning_effort("grok-4.20-0309-non-reasoning", "low"), None);
        assert_eq!(grok_reasoning_effort("grok-4.20-multi-agent-0309", "medium"), None);
    }

    #[test]
    fn build_grok_responses_body_includes_web_search_and_function_tools() {
        let defs = vec![json!({
            "type": "function",
            "name": "set_timer",
            "description": "Set timer",
            "parameters": {"type": "object"}
        })];
        let input = vec![json!({"role": "user", "content": "Привет"})];
        let body = build_grok_responses_body("grok-4.7", "none", "sys", &input, &defs, true);
        assert_eq!(body["model"], "grok-4.7");
        assert_eq!(body["instructions"], "sys");
        assert_eq!(body["store"], false);
        assert_eq!(body["reasoning"]["effort"], "low");
        let tools = body["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 2);
        assert_eq!(tools[0]["name"], "set_timer");
        assert_eq!(tools[1], json!({"type": "web_search"}));

        let no_reasoning = build_grok_responses_body("grok-4.20-0309-reasoning", "low", "sys", &input, &defs, false);
        assert!(no_reasoning.get("reasoning").is_none());
        assert_eq!(no_reasoning["tools"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn decodes_grok_responses_output_and_legacy_choices() {
        let resp = json!({
            "output": [
                {"type": "reasoning", "summary": []},
                {"type": "web_search_call", "id": "ws1"},
                {"type": "function_call", "name": "set_timer", "arguments": "{\"seconds\":60}", "call_id": "call_1"},
                {"type": "message", "content": [{"type": "output_text", "text": "Готово."}]}
            ]
        });
        let (ans, calls) = decode("grok", &resp).unwrap();
        assert_eq!(ans, "Готово.");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "set_timer");
        assert_eq!(calls[0].id, "call_1");

        let legacy = json!({
            "choices": [{
                "message": {
                    "content": "Привет",
                    "tool_calls": [{"id": "c1", "function": {"name": "ping", "arguments": "{}"}}]
                }
            }]
        });
        let (ans2, calls2) = decode("grok", &legacy).unwrap();
        assert_eq!(ans2, "Привет");
        assert_eq!(calls2.len(), 1);
        assert_eq!(calls2[0].name, "ping");
    }

    #[test]
    fn cloud_failover_order_pairs_grok_and_gemini() {
        let mut s = Settings::default();
        s.grok_key = "xai-test".into();
        s.gemini_key = "AIza-test".into();
        assert_eq!(cloud_failover_providers(&s, "grok"), vec!["gemini"]);
        assert_eq!(cloud_failover_providers(&s, "gemini"), vec!["grok"]);

        s.gemini_key.clear();
        assert!(cloud_failover_providers(&s, "grok").is_empty());
        assert_eq!(cloud_failover_providers(&s, "gemini"), vec!["grok"]);
    }

    #[test]
    fn resolved_llm_model_ignores_stale_backend_model_for_grok() {
        let mut s = Settings::default();
        s.grok_key = "xai-test".into();
        let p = Profile {
            engine: "classic".into(),
            llm_engine: "grok".into(),
            llm_model: String::new(),
            backend_model: "gpt-6.1-terra".into(),
            ..Default::default()
        };
        assert_eq!(resolved_llm_model(&s, &p), GROK_TEXT_MODEL);
    }

    #[test]
    fn filters_smart_home_from_ollama_schemas() {
        let defs = vec![
            json!({"type": "function", "name": "home_assistant", "description": "d", "parameters": {}}),
            json!({"type": "function", "name": "smart_home", "description": "d", "parameters": {}}),
            json!({"type": "function", "name": "play_music", "description": "m", "parameters": {}}),
            json!({"type": "function", "name": "save_note", "description": "n", "parameters": {}}),
        ];
        let out = local_ollama_schemas(&defs);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0]["function"]["name"], "play_music");
        assert_eq!(out[1]["function"]["name"], "save_note");
    }

    #[test]
    fn preserves_all_non_smart_home_tools_beyond_sixteen() {
        let mut defs = vec![
            json!({"type": "function", "name": "home_assistant", "description": "d", "parameters": {}}),
            json!({"type": "function", "name": "smart_home", "description": "d", "parameters": {}}),
        ];
        for i in 0..22 {
            defs.push(json!({
                "type": "function",
                "name": format!("tool_{i}"),
                "description": "d",
                "parameters": {}
            }));
        }
        let out = local_ollama_schemas(&defs);
        assert_eq!(out.len(), 22);
        assert_eq!(out[0]["function"]["name"], "tool_0");
        assert_eq!(out[21]["function"]["name"], "tool_21");
    }

    #[test]
    fn fast_local_router_routes_short_chitchat_and_keeps_complex_or_tools_in_cloud() {
        assert!(is_fast_local_eligible("Привет, как дела?"));
        assert!(is_fast_local_eligible("Спасибо, ты молодец"));
        assert!(is_fast_local_eligible("Сколько будет 17 плюс 25?"));
        assert!(!is_fast_local_eligible("Какой сегодня курс доллара?"));
        assert!(!is_fast_local_eligible("Расскажи длинную сказку на ночь"));
        assert!(!is_fast_local_eligible("Включи свет на кухне"));
        assert!(!is_fast_local_eligible("Поставь музыку для работы"));
        assert!(!is_fast_local_eligible("Запомни, что я люблю зелёный чай"));
    }

    #[cfg(feature = "lua")]
    #[tokio::test]
    async fn selected_lua_provider_can_use_a_declared_tool() {
        let dir = std::env::temp_dir().join(format!("jarvis-llm-{}", crate::settings::rand_hex(6)));
        let plugin = dir.join("plugins/example-llm");
        std::fs::create_dir_all(&plugin).unwrap();
        std::fs::write(plugin.join("plugin.json"), json!({
            "id":"example-llm","name":"Example","version":"1.0.0","kind":"lua","category":"assistant",
            "main":"main.lua","api":1,"provides":["llm"],"permissions":["tools"]
        }).to_string()).unwrap();
        std::fs::write(plugin.join("main.lua"), r#"return {
            chat = function(request)
                local last = request.messages[#request.messages]
                if last.role == 'tool' then return last.content end
                assert(request.messages[1].content == 'system text')
                assert(request.tools[1]["function"].name == 'probe')
                local name = last.content == 'denied' and 'undeclared' or 'probe'
                return { tool_calls = {{ id = 'one', name = name, arguments = '{"text":"works"}' }} }
            end,
            tools = {{name = 'probe', description = 'Test', parameters = {type = 'object'},
                handler = function(args) return args.text end}}
        }"#).unwrap();
        let host = Host::new(dir.clone(), crate::plugins::Hooks::default());
        host.load().await;
        assert_eq!(host.text_plugins()[0]["id"], "example-llm");
        let store = crate::settings::Store::open(dir.join("settings.json")).unwrap();
        let tools = Tools::new(host.clone(), store);
        let profile = Profile { llm_plugin: "example-llm".into(), ..Default::default() };
        let reply = ask(&host, &Settings::default(), &profile, "system text", "test", &tools, host.tools()).await;
        assert_eq!(reply.as_deref(), Ok("works"));
        let denied = ask(&host, &Settings::default(), &profile, "system text", "denied", &tools, host.tools()).await;
        assert!(denied.unwrap_err().contains("необъявленный"));
        host.set_enabled("example-llm", false).await.unwrap();
        assert!(host.text_plugins().is_empty());
        assert!(ask(&host, &Settings::default(), &profile, "system text", "test", &tools, vec![]).await.is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "lua")]
    #[tokio::test]
    async fn lua_openrouter_example_forwards_model_and_history_with_tools() {
        let dir = std::env::temp_dir().join(format!("jarvis-openrouter-{}", crate::settings::rand_hex(6)));
        let plugin = dir.join("plugins/lua-openrouter");
        std::fs::create_dir_all(&plugin).unwrap();
        std::fs::write(
            plugin.join("plugin.json"),
            include_str!("../../../plugins/examples/lua-openrouter/plugin.json"),
        ).unwrap();
        let src = format!(
            r#"
            jarvis.settings = {{ api_key = 'sk-or-test', model = 'default/model' }}
            jarvis.fetch = function(url, opts)
                local req = jarvis.json.decode(opts.body)
                assert(url == 'https://openrouter.ai/api/v1/chat/completions')
                assert(req.model == 'qwen/qwen3-235b')
                assert(req.messages[2].role == 'user' and req.messages[2].content == 'prev q')
                assert(req.messages[3].role == 'assistant' and req.messages[3].content == 'prev a')
                local last = req.messages[#req.messages]
                if last.role == 'tool' then
                    return {{ ok = true, status = 200, body = jarvis.json.encode({{ choices = {{ {{ message = {{ content = 'got:' .. last.content }} }} }} }}) }}
                end
                return {{ ok = true, status = 200, body = jarvis.json.encode({{ choices = {{ {{ message = {{ content = '', tool_calls = {{ {{ id = 'c1', ["function"] = {{ name = 'probe', arguments = '{{"x":"ok"}}' }} }} }} }} }} }} }}) }}
            end
            local mod = (function()
            {}
            end)()
            mod.tools = {{ {{ name = 'probe', description = 'Test', parameters = {{type = 'object'}}, handler = function(a) return a.x end }} }}
            return mod
            "#,
            include_str!("../../../plugins/examples/lua-openrouter/main.lua")
        );
        // Add "tools" permission just for the mocked test tool in the same plugin.
        let mut manifest: Value = serde_json::from_str(include_str!("../../../plugins/examples/lua-openrouter/plugin.json")).unwrap();
        manifest["permissions"] = json!(["network", "tools"]);
        std::fs::write(plugin.join("plugin.json"), manifest.to_string()).unwrap();
        std::fs::write(plugin.join("main.lua"), src).unwrap();

        let host = Host::new(dir.clone(), crate::plugins::Hooks::default());
        host.load().await;
        let store = crate::settings::Store::open(dir.join("settings.json")).unwrap();
        let tools = Tools::new(host.clone(), store);
        let profile = Profile {
            llm_engine: "lua-openrouter".into(),
            llm_model: "qwen/qwen3-235b".into(),
            ..Default::default()
        };
        let history = [
            Turn { role: "user", content: "prev q".into() },
            Turn { role: "assistant", content: "prev a".into() },
        ];
        let reply = ask_with_history(&host, &Settings::default(), &profile, "sys", &history, "now", &tools, host.tools()).await;
        assert_eq!(reply.as_deref(), Ok("got:ok"));
        host.stop_all().await;
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn local_ollama_schemas_skips_heavy_tools_on_smalltalk_keeps_on_commands_and_gestures() {
        let defs = vec![
            json!({"type": "function", "name": "avatar_action", "description": "gesture", "parameters": {"type": "object"}}),
            json!({"type": "function", "name": "set_timer", "description": "timer", "parameters": {"type": "object"}}),
            json!({"type": "function", "name": "play_music", "description": "music", "parameters": {"type": "object"}}),
        ];
        assert!(local_ollama_schemas_for_text(&defs, "Как дела?").is_empty());
        assert!(local_ollama_schemas_for_text(&defs, "Да, второй.").is_empty());
        assert!(local_ollama_schemas_for_text(&defs, "помаши рукой").iter().any(|s| s["function"]["name"] == "avatar_action"));
        let fight_schemas = local_ollama_schemas_for_text(&defs, "Покажи, как ты дерёшься");
        assert!(fight_schemas.iter().any(|s| s["function"]["name"] == "avatar_action"));
        let action_schemas = local_ollama_schemas_for_text(&defs, "Примени какое-то действие");
        assert!(action_schemas.iter().any(|s| s["function"]["name"] == "avatar_action"));
        let compound = local_ollama_schemas_for_text(&defs, "включи музыку и помаши рукой");
        assert!(compound.iter().any(|s| s["function"]["name"] == "avatar_action"));
        assert_eq!(local_ollama_schemas_for_text(&defs, "поставь таймер на 5 минут").len(), 3);
        assert_eq!(local_ollama_schemas_for_text(&defs, "включи музыку и поставь таймер").len(), 3);
    }

    #[test]
    fn gemini_fallback_order_prefers_lite_before_flash_36() {
        let preview_idx = GEMINI_FALLBACK_MODELS.iter().position(|m| *m == "gemini-3-flash-preview").unwrap();
        let lite35_idx = GEMINI_FALLBACK_MODELS.iter().position(|m| *m == "gemini-3.5-flash-lite").unwrap();
        let flash36_idx = GEMINI_FALLBACK_MODELS.iter().position(|m| *m == "gemini-3.6-flash").unwrap();
        assert_eq!(preview_idx, 0);
        assert!(lite35_idx < flash36_idx);
        assert!(gemini_should_retry_without_thinking("400 Request contains an invalid argument."));
        assert_eq!(gemini_generation_config_for("gemini-3.1-flash-lite", 0.7, Some(96))["maxOutputTokens"], 96);
        let p = Profile { avatar_3d_frame: "full".into(), ..Default::default() };
        assert!(p.has_3d_avatar());
        assert!(!Profile::default().has_3d_avatar());
    }

    #[test]
    fn gemini_generation_config_disables_thinking_on_flash_models_only() {
        let flash36 = gemini_generation_config("gemini-3.6-flash", 0.75);
        assert_eq!(flash36["thinkingConfig"]["thinkingBudget"], 0);
        let lite25 = gemini_generation_config("gemini-2.5-flash-lite", 0.75);
        assert_eq!(lite25["thinkingConfig"]["thinkingBudget"], 0);
        let pro25 = gemini_generation_config("gemini-2.5-pro", 0.75);
        assert!(pro25.get("thinkingConfig").is_none());
        let neon = gemini_generation_config("gemini-4-neon", 0.75);
        assert!(neon.get("thinkingConfig").is_none());
        let stripped = gemini_without_thinking(&json!({"generationConfig": flash36}));
        assert!(stripped["generationConfig"].get("thinkingConfig").is_none());
    }
}
