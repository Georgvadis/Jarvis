//! Classic STT → tools/LLM → TTS, without a Go process.
use crate::{modes::{ModeManager, SpecialMode}, plugins::Host, settings::{Settings, Profile}, tools::Tools, journal::Journal, session::{Session, Dialog}};
use std::{sync::{Arc,Mutex,atomic::{AtomicBool,AtomicU64,Ordering},mpsc::{Receiver,SyncSender,sync_channel}},time::Duration};
use tokio::sync::mpsc;
use serde_json::json;
use base64::{Engine as _,engine::general_purpose::STANDARD as B64};

pub struct Classic {
    dialog:Dialog,frames:mpsc::Sender<Vec<i16>>,say:mpsc::Sender<String>,
    out:Mutex<Option<SyncSender<Vec<i16>>>>,audio:Mutex<Option<Receiver<Vec<i16>>>>,
    closed:AtomicBool,generation:AtomicU64,interrupted:AtomicBool,stop:tokio::sync::Notify,
    last_failure:Mutex<Option<crate::voice_error::VoiceFailure>>,
}

type FishWsStream = tokio_tungstenite::WebSocketStream<
    tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
>;
type PrewarmedFishWsHandle = tokio::task::JoinHandle<Result<FishWsStream, String>>;

/// Заранее открывает WebSocket Fish Audio Live и отправляет `start`-фрейм параллельно с STT и TTFT LLM,
/// чтобы убрать ~680 мс TLS+WS рукопожатия с критического пути первого звука.
fn spawn_prewarm_fish_ws(context: &Arc<Context>) -> Option<PrewarmedFishWsHandle> {
    if (context.profile.tts_speed - 1.0).abs() > 0.02
        || context.profile.effective_tts_engine() != "fish-audio-tts"
    {
        return None;
    }
    if context.proxy.as_ref().is_some_and(|p| !matches!(p.route("plugins"), crate::vpn::Route::Direct)) {
        return None;
    }
    let voice = effective_tts_voice(&context.profile);
    let (api_key, ref_id, fish_model) = fish_audio_params(context, voice, &context.profile.tts_model)?;
    Some(tokio::spawn(async move {
        use futures_util::SinkExt;
        use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest, http::HeaderValue};
        let mut req = "wss://api.fish.audio/v1/tts/live"
            .into_client_request()
            .map_err(|e| e.to_string())?;
        let auth_val = HeaderValue::from_str(&format!("Bearer {api_key}"))
            .map_err(|_| "bad auth header".to_string())?;
        let mdl_val = HeaderValue::from_str(&fish_model)
            .map_err(|_| "bad model header".to_string())?;
        req.headers_mut().insert("Authorization", auth_val);
        req.headers_mut().insert("model", mdl_val);
        let (mut ws, _) = tokio::time::timeout(
            Duration::from_secs(4),
            tokio_tungstenite::connect_async(req),
        )
        .await
        .map_err(|_| "Fish WS connect timeout".to_string())?
        .map_err(|e| format!("Fish WS connect: {e}"))?;
        ws.send(Message::Binary(crate::msgpack::encode_fish_start(&ref_id, 24000).into()))
            .await
            .map_err(|e| format!("Fish WS start: {e}"))?;
        Ok(ws)
    }))
}

struct Context {
    host: Arc<Host>,
    tools: Arc<Tools>,
    settings: Settings,
    profile: Profile,
    instructions: String,
    phrase: String,
    history: Arc<Mutex<Vec<crate::llm::Turn>>>,
    gemini_pool: Option<Arc<crate::gemini_pool::GeminiPool>>,
    proxy: Option<Arc<crate::vpn::Proxy>>,
    pending_user_text: Arc<Mutex<String>>,
    active_turn_pcm: Arc<Mutex<Option<Vec<i16>>>>,
    has_spoken_turn: Arc<AtomicBool>,
    play_cursor: Arc<Mutex<Option<std::time::Instant>>>,
}

impl Context {
    /// Сдвигает курсор планируемого воспроизведения вперёд (при отправке аудио или паузы) и ставит эмоцию лица
    /// ровно на момент старта воспроизведения этого фрагмента, чтобы длинные/многофразовые ответы не опережали звук.
    fn schedule_emotion(&self, emotion: crate::led::FaceEmotion, led_color: Option<&str>, samples_24k: usize) {
        let now = std::time::Instant::now();
        let start_at = {
            let mut cur = crate::sync_util::lock_or_recover(&self.play_cursor);
            let at = match *cur {
                Some(t) if t > now => t,
                _ => now,
            };
            *cur = Some(at + Duration::from_secs_f64(samples_24k as f64 / 24000.0));
            at
        };
        if let Some(leds) = &self.tools.leds {
            leds.cue_emotion(start_at, emotion, led_color);
        }
    }

    fn advance_silence(&self, samples_24k: usize) {
        let now = std::time::Instant::now();
        let mut cur = crate::sync_util::lock_or_recover(&self.play_cursor);
        let base = match *cur {
            Some(t) if t > now => t,
            _ => now,
        };
        *cur = Some(base + Duration::from_secs_f64(samples_24k as f64 / 24000.0));
    }

    fn reset_play_cursor(&self) {
        *crate::sync_util::lock_or_recover(&self.play_cursor) = None;
        if let Some(leds) = &self.tools.leds {
            leds.clear_cues();
        }
    }
}
impl Classic {
    #[allow(dead_code)]
    pub fn open(rt:&tokio::runtime::Handle,host:Arc<Host>,tools:Arc<Tools>,journal:Arc<Journal>,settings:Settings,profile:Profile,instructions:String,phrase:String)->Arc<Self>{
        Self::open_with(rt,host,tools,journal,settings,profile,instructions,phrase,None,None)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn open_with(rt:&tokio::runtime::Handle,host:Arc<Host>,tools:Arc<Tools>,journal:Arc<Journal>,settings:Settings,profile:Profile,instructions:String,phrase:String,gemini_pool:Option<Arc<crate::gemini_pool::GeminiPool>>,proxy:Option<Arc<crate::vpn::Proxy>>)->Arc<Self>{
        rt.spawn_blocking(crate::speakervol::capture_dialog_baseline);
        let (out,audio)=sync_channel(512);let (frames,mut input)=mpsc::channel(512);let (say,mut messages)=mpsc::channel(8);
        let model = crate::llm::resolved_llm_model(&settings, &profile);
        // Подтягиваем последние 6 реплик из постоянной памяти (переживает перезагрузку колонки),
        // а если память выключена или пуста — из оперативного журнала за 30 минут.
        let mut initial_history: Vec<crate::llm::Turn> = Vec::new();
        if let Some(mem) = &tools.memory {
            for t in mem.recent_turns_for(6, &profile.name) {
                let u = t.user.trim();
                let a = t.bot.trim();
                if !u.is_empty() && !a.is_empty() && !is_poisoned_history_answer(a) {
                    initial_history.push(crate::llm::Turn { role: "user", content: u.to_owned() });
                    initial_history.push(crate::llm::Turn { role: "assistant", content: a.to_owned() });
                }
            }
        }
        if initial_history.is_empty() {
            for t in journal.history().into_iter().rev().take(6).collect::<Vec<_>>().into_iter().rev() {
                let u = t.text.trim();
                let a = t.answer.trim();
                let same_char = t.profile.is_empty() || t.profile.eq_ignore_ascii_case(&profile.name);
                if same_char && !u.is_empty() && !a.is_empty() && t.error.is_empty() && !is_poisoned_history_answer(a) {
                    initial_history.push(crate::llm::Turn { role: "user", content: u.to_owned() });
                    initial_history.push(crate::llm::Turn { role: "assistant", content: a.to_owned() });
                }
            }
        }
        let me=Arc::new(Self{dialog:Dialog::new(journal,"классический",&model),frames,say,out:Mutex::new(Some(out)),audio:Mutex::new(Some(audio)),closed:AtomicBool::new(false),generation:AtomicU64::new(0),interrupted:AtomicBool::new(false),stop:tokio::sync::Notify::new(),last_failure:Mutex::new(None)});
        me.dialog.set_profile(&profile.name);
        let actor=me.clone();let context=Arc::new(Context{host,tools,settings,profile,instructions,phrase,history:Arc::new(Mutex::new(initial_history)),gemini_pool,proxy,pending_user_text:Arc::new(Mutex::default()),active_turn_pcm:Arc::new(Mutex::default()),has_spoken_turn:Arc::new(AtomicBool::new(false)),play_cursor:Arc::new(Mutex::default())});
        rt.spawn(async move {
            let mut vad=Capture::new(context.settings.vad_threshold, context.settings.vad_silence_ms);let mut tasks=tokio::task::JoinSet::new();
            let mut ws_stt: Option<WsSttHandle> = None;
            loop {tokio::select! {
                biased;
                _=actor.stop.notified()=>break,
                Some(text)=messages.recv()=>{
                    ws_stt = None;
                    tasks.abort_all();let generation=actor.generation.fetch_add(1,Ordering::SeqCst)+1;
                    context.reset_play_cursor();
                    let me=actor.clone();let context=context.clone();
                    actor.dialog.working(1);
                    tasks.spawn(async move{me.speak(&context,&text,generation,false).await});
                },
                result=tasks.join_next(),if !tasks.is_empty()=>{
                    actor.dialog.working(-1);
                    if tasks.is_empty() {
                        context.has_spoken_turn.store(false, Ordering::SeqCst);
                    }
                    if let Some(Ok(Err(error)))=result {
                        actor.dialog.finish_turn(&error);
                        if actor.last_failure.lock().unwrap().is_some() {
                            break;
                        }
                    }
                },
                Some(pcm)=input.recv()=>{
                    let was_speaking = vad.speaking;
                    if let Some(utt_pcm)=vad.feed(&pcm){
                        let ws_rx = ws_stt.take().map(|h| {
                            let _ = h.tx.try_send(pcm.clone());
                            drop(h.tx);
                            h.rx
                        });
                        // Не допускаем двух параллельных turn() с одним generation: иначе их аудио и ответы
                        // перемешиваются. Если предыдущий turn ещё не заговорил, сохраняем накопленный контекст для склейки.
                        if !tasks.is_empty() {
                            tasks.abort_all();
                            if context.has_spoken_turn.swap(false, Ordering::SeqCst) {
                                actor.interrupted.store(true, Ordering::SeqCst);
                                crate::sync_util::lock_or_recover(&context.pending_user_text).clear();
                                *crate::sync_util::lock_or_recover(&context.active_turn_pcm) = None;
                                context.reset_play_cursor();
                            }
                        }
                        let generation = actor.generation.fetch_add(1, Ordering::SeqCst) + 1;
                        let me=actor.clone();let context=context.clone();
                        actor.dialog.working(1);tasks.spawn(async move{me.turn(&context,utt_pcm,generation,ws_rx).await});
                    } else {
                        if !was_speaking && vad.speaking {
                            // Речь только началась — сразу открываем потоковый WebSocket STT и шлём preroll+первый кадр
                            if context.profile.effective_stt_engine() == "local-rvc-voice" {
                                ws_stt = Some(spawn_ws_stt(&context, &vad.speech));
                            }
                        } else if was_speaking && vad.speaking {
                            if let Some(ref h) = ws_stt {
                                let _ = h.tx.try_send(pcm);
                            }
                        } else if was_speaking && !vad.speaking {
                            // Короткий щелчок отброшен VAD — закрываем поток WS
                            ws_stt = None;
                        }
                        if should_barge_in(
                            context.has_spoken_turn.load(Ordering::SeqCst),
                            vad.speaking,
                            vad.voiced_samples,
                            vad.neural_prob,
                        ) {
                            // Перебиваем только при подтверждённой речевой длительности >=300 мс и earshot >= 0.45,
                            // оставляя ws_stt открытым, чтобы не потерять начало фразы пользователя.
                            tasks.abort_all();
                            actor.generation.fetch_add(1, Ordering::SeqCst);
                            actor.interrupted.store(true, Ordering::SeqCst);
                            context.has_spoken_turn.store(false, Ordering::SeqCst);
                            crate::sync_util::lock_or_recover(&context.pending_user_text).clear();
                            *crate::sync_util::lock_or_recover(&context.active_turn_pcm) = None;
                            context.reset_play_cursor();
                        }
                    }
                },
            }}
            drop(ws_stt);
            tasks.shutdown().await;crate::sync_util::lock_or_recover(&actor.out).take();
        });me
    }
    fn record_failure(&self, context: &Context, provider: &str, stage: crate::voice_error::Stage, err: &str) {
        let vpn_blocked = context.proxy.as_ref().is_some_and(|p| matches!(p.route(provider), crate::vpn::Route::Blocked(_)));
        *crate::sync_util::lock_or_recover(&self.last_failure) = Some(crate::voice_error::classify(provider, stage, err, None, vpn_blocked));
    }
    async fn turn(
        self: &Arc<Self>,
        context: &Arc<Context>,
        pcm: Vec<i16>,
        generation: u64,
        ws_stt_rx: Option<tokio::sync::oneshot::Receiver<Result<String, String>>>,
    ) -> Result<(), String> {
        context.reset_play_cursor();
        let (pcm, had_prev_pcm) = {
            let mut slot = crate::sync_util::lock_or_recover(&context.active_turn_pcm);
            let had_prev = slot.is_some();
            let merged = if let Some(prev) = slot.take() {
                if prev.len() + pcm.len() <= 16000 * 45 {
                    let mut m = prev;
                    m.extend_from_slice(&[0i16; 2400]);
                    m.extend_from_slice(&pcm);
                    m
                } else {
                    pcm
                }
            } else {
                pcm
            };
            *slot = Some(merged.clone());
            (merged, had_prev)
        };
        let utt_peak = crate::engine::peak(&pcm);
        let whisper_ceiling = (context.settings.vad_threshold.clamp(100, 3000) as f64) * 2.3;
        let is_whisper = context.settings.whisper_mode && utt_peak > 0.0 && utt_peak < whisper_ceiling;
        let prewarm_ws = (!is_whisper).then(|| spawn_prewarm_fish_ws(context)).flatten();
        let stt=context.profile.effective_stt_engine();
        let t_stt0 = std::time::Instant::now();
        let response=match stt {
            "openai"|"elevenlabs"=>{
                let wav_bytes = wav(&pcm);
                let wav_b64=B64.encode(&wav_bytes);
                let key=if stt=="openai"{&context.settings.openai_key}else{&context.settings.elevenlabs_key};
                let model=if context.profile.stt_model.is_empty(){if stt=="openai"{"gpt-4o-mini-transcribe"}else{"scribe_v2"}}else{&context.profile.stt_model};
                match context.host.provider(stt)?.request(stt,json!({"op":"stt","key":key,"model":model,"language":context.settings.language,"audio":wav_b64}),Duration::from_secs(45)).await {
                    Ok(v) => v,
                    Err(e) => {
                        *crate::sync_util::lock_or_recover(&context.active_turn_pcm) = None;
                        self.record_failure(context, stt, crate::voice_error::Stage::Connect, &e);
                        return Err(e);
                    }
                }
            },
            "local-rvc-voice" => {
                let bilingual_tutor = context.tools.modes.as_ref().is_some_and(|m| {
                    matches!(m.current(), crate::modes::SpecialMode::Tutor { bilingual: true, .. })
                });
                let stt_lang = if bilingual_tutor { "" } else { context.settings.language.as_str() };
                let stt_mdl = if bilingual_tutor {
                    "whisper"
                } else if context.profile.stt_model.trim().is_empty() {
                    "gigaam-v3"
                } else {
                    context.profile.stt_model.as_str()
                };
                let ws_hit = if !had_prev_pcm && let Some(rx) = ws_stt_rx {
                    match tokio::time::timeout(Duration::from_secs(4), rx).await {
                        Ok(Ok(Ok(txt))) => Some(txt),
                        Ok(Ok(Err(e))) => {
                            log::debug!("WS STT fallback to HTTP ({e})");
                            None
                        }
                        _ => None,
                    }
                } else {
                    None
                };
                if let Some(txt) = ws_hit {
                    json!({"text": txt})
                } else {
                    let wav_bytes = wav(&pcm);
                    match stt_local_whisper(&context.host, &wav_bytes, stt_lang, stt_mdl).await {
                        Ok(txt) => json!({"text": txt}),
                        Err(direct_err) => {
                            log::warn!("Local Whisper direct STT failed ({direct_err}), falling back to plugin_stt");
                            let wav_b64 = B64.encode(&wav_bytes);
                            match context.host.plugin_stt("local-rvc-voice", json!({"audio_b64":wav_b64,"format":"wav","rate":16000,"model":stt_mdl,"language":stt_lang})).await {
                                Ok(v) => v,
                                Err(e) => {
                                    *crate::sync_util::lock_or_recover(&context.active_turn_pcm) = None;
                                    self.record_failure(context, "local-rvc-voice", crate::voice_error::Stage::Connect, &e);
                                    return Err(e);
                                }
                            }
                        }
                    }
                }
            },
            id=>{
                let wav_bytes = wav(&pcm);
                let wav_b64=B64.encode(&wav_bytes);
                match context.host.plugin_stt(id,json!({"audio_b64":wav_b64,"format":"wav","rate":16000,"model":context.profile.stt_model,"language":context.settings.language})).await {
                    Ok(v) => v,
                    Err(e) => {
                        *crate::sync_util::lock_or_recover(&context.active_turn_pcm) = None;
                        self.record_failure(context, id, crate::voice_error::Stage::Connect, &e);
                        return Err(e);
                    }
                }
            },
        };
        if self.generation.load(Ordering::SeqCst) != generation {
            *crate::sync_util::lock_or_recover(&context.active_turn_pcm) = None;
            return Ok(());
        }
        *crate::sync_util::lock_or_recover(&context.active_turn_pcm) = None;
        let stt_ms = t_stt0.elapsed().as_millis() as u64;
        let raw_text=response.as_str().or_else(||response["text"].as_str()).unwrap_or("").trim();
        if raw_text.is_empty(){return Ok(());}
        let raw_cmd = if context.phrase == crate::wake_profiles::DEFAULT_PHRASE {
            raw_text.to_owned()
        } else {
            crate::fastcmd::command_for_phrase(raw_text, &context.phrase)
        };
        let raw_cmd = crate::fastcmd::strip_active_wake_prefix(&raw_cmd, &context.phrase, &context.profile.name);
        if crate::fastcmd::is_stop(&raw_cmd) {
            log::info!("Джарвис: «{raw_text}» — разговор закрыт, музыка не тронута (STT)");
            crate::sync_util::lock_or_recover(&context.pending_user_text).clear();
            context.tools.stop_all_activities(context.tools.engine().as_deref(), true);
            self.dialog.mute();
            self.dialog.annotate("стоп", "");
            self.dialog.finish_turn("");
            self.dialog.request_close();
            self.close();
            return Ok(());
        }
        let has_pending_prefix = !crate::sync_util::lock_or_recover(&context.pending_user_text).trim().is_empty();
        if !has_pending_prefix && is_bare_wake_phrase(raw_text, &context.phrase, &context.profile.name) {
            log::info!("классика: голое слово активации «{raw_text}» — отвечаю без вызова модели");
            self.dialog.touch();
            self.dialog.set_user(raw_text);
            self.dialog.set_timings(Some(stt_ms), None, None);
            self.dialog.on_bot("Слушаю.");
            self.speak(context, "Слушаю.", generation, is_whisper).await?;
            context.has_spoken_turn.store(false, Ordering::SeqCst);
            crate::sync_util::lock_or_recover(&context.pending_user_text).clear();
            self.dialog.finish_turn("");
            return Ok(());
        }
        let full_text = {
            let mut pending = crate::sync_util::lock_or_recover(&context.pending_user_text);
            if pending.trim().is_empty() {
                *pending = raw_text.to_owned();
            } else {
                let prev = pending.trim_end();
                *pending = format!("{prev} {raw_text}");
            }
            pending.clone()
        };
        self.dialog.set_user(&full_text);
        self.dialog.set_timings(Some(stt_ms), None, None);
        if is_intro_filler(&full_text) {
            log::info!("классика: вводная фраза «{full_text}» — жду продолжения");
            self.dialog.touch();
            return Ok(());
        }
        let text = full_text.as_str();
        let command = crate::turn_router::normalize_user_command(text, &context.phrase, &context.profile.name);
        let command = command.as_str();
        context.tools.begin_user_turn();
        crate::turn_router::pretrigger_avatar_gesture(command, context.tools.leds.as_deref());
        if crate::fastcmd::is_stop(command){
            crate::sync_util::lock_or_recover(&context.pending_user_text).clear();
            context.tools.stop_all_activities(context.tools.engine().as_deref(), true);
            self.dialog.mute();
            self.dialog.annotate("стоп","");self.dialog.finish_turn("");self.dialog.request_close();self.close();return Ok(());
        }
        if let Some(leds) = &context.tools.leds {
            leds.set(crate::led::Mode::Thinking);
        }
        if context.settings.thinking_sound {
            if let Some(tx) = crate::sync_util::lock_or_recover(&self.out).clone() {
                let _ = tx.try_send(thinking_chime_for(&context.settings.sound_theme));
            }
        }
        if context.tools.store.with(|s| s.profiles.len() > 1)
            && let Some(target) = crate::fastcmd::profile_switch_target(command)
        {
            crate::sync_util::lock_or_recover(&context.pending_user_text).clear();
            let answer = match context.tools.switch_profile(&target) {
                Ok(answer) | Err(answer) => answer,
            };
            self.dialog.set_trace_meta(&context.profile.name, "profile_switch");
            self.dialog.on_bot(&answer);
            self.speak(context, &answer, generation, is_whisper).await?;
            self.dialog.provider_turn_complete();
            self.dialog.finish_turn("");
            return Ok(());
        }
        let mut owned_ctx: Option<Arc<Context>> = None;
        let mut command_owned: Option<String> = None;
        let profile_names: Vec<(String, String)> = context
            .tools
            .store
            .with(|s| s.profiles.iter().map(|p| (p.id.clone(), p.name.clone())).collect());
        if profile_names.len() > 1
            && let Some((target_id, tail)) = crate::fastcmd::addressed_profile(command, &profile_names)
        {
            if target_id != context.profile.id {
                if let Some(eng) = context.tools.engine()
                    && let Some((new_s, new_p, new_inst)) = eng.switch_active_profile_silent(&target_id)
                {
                    log::info!("адресация по имени: переключил на «{}» (фраза: «{}»)", new_p.name, tail);
                    owned_ctx = Some(Arc::new(Context {
                        host: context.host.clone(),
                        tools: context.tools.clone(),
                        settings: new_s,
                        profile: new_p,
                        instructions: new_inst,
                        phrase: context.phrase.clone(),
                        history: context.history.clone(),
                        gemini_pool: context.gemini_pool.clone(),
                        proxy: context.proxy.clone(),
                        pending_user_text: context.pending_user_text.clone(),
                        active_turn_pcm: context.active_turn_pcm.clone(),
                        has_spoken_turn: context.has_spoken_turn.clone(),
                        play_cursor: context.play_cursor.clone(),
                    }));
                }
            }
            if tail.is_empty() {
                let ctx_ref = owned_ctx.as_ref().unwrap_or(context);
                crate::sync_util::lock_or_recover(&context.pending_user_text).clear();
                let greet = "Слушаю";
                self.dialog.on_bot(greet);
                self.speak(ctx_ref, greet, generation, is_whisper).await?;
                self.dialog.provider_turn_complete();
                self.dialog.finish_turn("");
                return Ok(());
            }
            command_owned = Some(tail);
        }
        let context = owned_ctx.as_ref().unwrap_or(context);
        self.dialog.set_profile(&context.profile.name);
        let command = command_owned.as_deref().unwrap_or(command);
        // Если мы сейчас на уроке (SpecialMode::Tutor) и пользователь просит закончить урок —
        // сохраняем конспект, новые карточки, слабые места и заметку в CyberNotes до сброса истории.
        if let Some(modes) = &context.tools.modes
            && let crate::modes::SpecialMode::Tutor { course_id, lesson_idx, .. } = modes.current()
            && let Some(send_tg) = crate::turn_router::tutor_exit_request(command)
        {
            let history = modes.history();
            modes.reset(context.tools.ambient.as_deref());
            if let (Some(courses), Some(eng)) = (context.tools.courses.clone(), context.tools.engine()) {
                crate::tools::spawn_finish_tutor_lesson(eng, courses, course_id, lesson_idx, history, send_tg);
            }
            let done_msg = if send_tg {
                "Отлично поработали! Сохраняю итоги урока и отправляю конспект в Telegram."
            } else {
                "Отлично поработали! Сохраняю конспект урока и новые карточки."
            };
            crate::sync_util::lock_or_recover(&context.pending_user_text).clear();
            self.dialog.on_bot(done_msg);
            self.speak(context, done_msg, generation, is_whisper).await?;
            self.dialog.finish_turn("");
            return Ok(());
        }
        if let Some(modes) = &context.tools.modes
            && let Some(mode_reply) = modes.try_command(command, context.tools.ambient.as_deref())
        {
            crate::sync_util::lock_or_recover(&context.pending_user_text).clear();
            self.dialog.set_trace_meta(&context.profile.name, "mode");
            self.dialog.on_bot(&crate::sfx::strip_tags(&mode_reply));
            self.speak(context, &mode_reply, generation, is_whisper).await?;
            self.dialog.finish_turn("");
            return Ok(());
        }
        if let Some(question)=crate::fastcmd::clarification(command) {
            crate::sync_util::lock_or_recover(&context.pending_user_text).clear();
            self.dialog.annotate("уточнение",question);self.speak(context,question,generation,is_whisper).await?;self.dialog.finish_turn("");return Ok(());
        }
        let is_bedtime = ModeManager::is_bedtime_command(command);
        let is_night = crate::humanize::is_night_hour(context.settings.now().hour());
        let active_mode = context.tools.modes.as_ref().map(|m| m.current()).unwrap_or_default();
        if active_mode.is_game()
            && let Some(games) = &context.tools.games
            && let Some(eng) = context.tools.engine()
            && let Some(game_reply) = games.handle_turn(&eng, command).await
        {
            crate::sync_util::lock_or_recover(&context.pending_user_text).clear();
            self.dialog.set_trace_meta(&context.profile.name, "game");
            self.dialog.on_bot(&crate::sfx::strip_tags(&game_reply));
            self.speak(context, &game_reply, generation, is_whisper).await?;
            self.dialog.finish_turn("");
            return Ok(());
        }
        if !is_bedtime && active_mode == SpecialMode::Normal && !crate::turn_router::is_compound_command(command) {
            if let Some(answer) = context.tools.fast_local(command).await {
                crate::sync_util::lock_or_recover(&context.pending_user_text).clear();
                self.dialog.set_trace_meta(&context.profile.name, "fast_local");
                self.dialog.on_bot(&answer);
                let music_vol_cmd = crate::tools::is_volume_command(command)
                    && context.tools.engine().is_some_and(|e| e.music.playing());
                let dj_next_cmd = answer.starts_with("Переключаю на следующий трек");
                self.speak(context, &answer, generation, is_whisper).await?;
                self.dialog.finish_turn("");
                if music_vol_cmd || dj_next_cmd {
                    self.dialog.request_close();
                }
                return Ok(());
            }
            if let Some(control)=&context.tools.music_fast {
                let answer=control(command.to_string()).await;
                if let Some(answer)=answer{
                    let answer = crate::humanize::music_start_reply(&answer, &context.profile.name, &context.instructions, is_night);
                    crate::sync_util::lock_or_recover(&context.pending_user_text).clear();
                    self.dialog.set_trace_meta(&context.profile.name, "music_fast");
                    self.dialog.on_bot(&answer);
                    let is_error = answer.starts_with("Не получилось:");
                    let is_proposal = answer.contains('?');
                    self.speak(context,&answer,generation,is_whisper).await?;
                    self.dialog.finish_turn("");
                    if !is_proposal && !is_error && (context.tools.engine().is_some_and(|e| e.music.playing()) || matches!(answer.as_str(), "Пауза." | "Выключил.")) {
                        self.dialog.request_close();
                    }
                    return Ok(());
                }
            }
            if let Some(direct) = crate::music::parse_direct_music_request(command)
                && let Some(eng) = context.tools.engine()
            {
                let has_yt = context.host.provider("youtube").is_ok();
                let use_ym = context.settings.use_home("yandexmusic");
                let handled: Option<(String, bool)> = match direct {
                    crate::music::PlayDirect::Liked { shuffle } if has_yt => {
                        context.tools.stop_audio_for_standalone_music();
                        Some((eng.music.play_liked(&context.host, shuffle, false).await, false))
                    }
                    crate::music::PlayDirect::Playlist { query, shuffle } if has_yt => {
                        context.tools.stop_audio_for_standalone_music();
                        let mut res = eng.music.play_playlist(&context.host, &query, shuffle, false).await;
                        if res.starts_with("Не получилось:") && !res.contains("операция отменена") && use_ym {
                            let cmd = crate::tools::format_yandex_music_cmd(&query);
                            if let Ok(Ok(())) = tokio::task::spawn_blocking(move || crate::alice::text(&cmd, true)).await {
                                res = format!("В YouTube Music не нашлось, поэтому включил в Яндекс Музыке: {query}.");
                            }
                        }
                        Some((res, false))
                    }
                    crate::music::PlayDirect::Wave { mood, fresh } if has_yt => {
                        context.tools.stop_audio_for_standalone_music();
                        let mut res = eng.music.play_wave(&context.host, &mood, fresh, false).await;
                        if res.starts_with("Не получилось:") && !res.contains("операция отменена") && use_ym {
                            let ym_q = if mood.is_empty() {
                                "моя волна"
                            } else if mood == "other" {
                                "другую музыку"
                            } else {
                                mood.as_str()
                            };
                            let cmd = crate::tools::format_yandex_music_cmd(ym_q);
                            if let Ok(Ok(())) = tokio::task::spawn_blocking(move || crate::alice::text(&cmd, true)).await {
                                res = if mood.is_empty() || mood == "other" {
                                    "YouTube Music не ответил, поэтому включил Яндекс Музыку.".into()
                                } else {
                                    format!("YouTube Music не ответил, поэтому включил в Яндекс Музыке: {ym_q}.")
                                };
                            }
                        }
                        Some((res, false))
                    }
                    crate::music::PlayDirect::Wave { mood, .. } if use_ym && mood.is_empty() => {
                        context.tools.stop_audio_for_standalone_music();
                        let _ = eng.music.call(&context.host, "stop", serde_json::Value::Null).await;
                        let res = match tokio::task::spawn_blocking(move || crate::alice::text("включи мою волну", true)).await {
                            Ok(Ok(())) => crate::humanize::yandex_music_reply("моя волна", &context.profile.name, &context.instructions, is_night),
                            Ok(Err(e)) => format!("Не получилось: {e}"),
                            Err(e) => format!("Не получилось: {e}"),
                        };
                        Some((res, false))
                    }
                    crate::music::PlayDirect::Yandex { query } if use_ym => {
                        context.tools.stop_audio_for_standalone_music();
                        let _ = eng.music.call(&context.host, "stop", serde_json::Value::Null).await;
                        let cmd = crate::tools::format_yandex_music_cmd(&query);
                        let res = match tokio::task::spawn_blocking(move || crate::alice::text(&cmd, true)).await {
                            Ok(Ok(())) => crate::humanize::yandex_music_reply(&query, &context.profile.name, &context.instructions, is_night),
                            Ok(Err(e)) => format!("Не получилось: {e}"),
                            Err(e) => format!("Не получилось: {e}"),
                        };
                        Some((res, false))
                    }
                    crate::music::PlayDirect::Queue { query } if has_yt => {
                        Some((eng.music.play(&context.host, &query, true).await, true))
                    }
                    crate::music::PlayDirect::Track { query } if has_yt => {
                        context.tools.stop_audio_for_standalone_music();
                        let mut res = eng.music.play(&context.host, &query, false).await;
                        if res.starts_with("Не получилось:") && !res.contains("операция отменена") && use_ym {
                            let cmd = crate::tools::format_yandex_music_cmd(&query);
                            if let Ok(Ok(())) = tokio::task::spawn_blocking(move || crate::alice::text(&cmd, true)).await {
                                res = format!("В YouTube Music не нашлось, поэтому включил в Яндекс Музыке: {query}.");
                            }
                        }
                        Some((res, false))
                    }
                    _ => None,
                };
                if let Some((answer, is_queue)) = handled {
                    if self.generation.load(Ordering::SeqCst) != generation {
                        return Ok(());
                    }
                    let answer = crate::humanize::music_start_reply(&answer, &context.profile.name, &context.instructions, is_night);
                    crate::sync_util::lock_or_recover(&context.pending_user_text).clear();
                    self.dialog.set_trace_meta(&context.profile.name, "direct_music");
                    self.dialog.on_bot(&answer);
                    let is_error = answer.starts_with("Не получилось:");
                    if is_error {
                        self.speak(context, &answer, generation, is_whisper).await?;
                        self.dialog.finish_turn("");
                        return Ok(());
                    }
                    self.speak(context, &answer, generation, is_whisper).await?;
                    self.dialog.finish_turn("");
                    if !is_queue || eng.music.playing() {
                        self.dialog.request_close();
                    }
                    return Ok(());
                }
            }
            if let Some(city_q) = fast_weather_query(command) {
                let city_arg = if city_q.is_empty() { context.settings.city.as_str() } else { city_q.as_str() };
                if let Ok(raw_weather) = crate::briefing::fetch_weather_fast(city_arg, &context.settings.timezone).await {
                    let spoken_weather = clean_weather_for_tts(&raw_weather);
                    crate::sync_util::lock_or_recover(&context.pending_user_text).clear();
                    self.dialog.set_trace_meta(&context.profile.name, "weather");
                    self.dialog.on_bot(&spoken_weather);
                    self.speak(context, &spoken_weather, generation, is_whisper).await?;
                    self.dialog.finish_turn("");
                    return Ok(());
                }
            }
            let has_youtube = context.host.provider("youtube").is_ok();
            if context.settings.use_home("alice")
                && let Some(command)=crate::fastcmd::alice_skill_for_ex(command,context.settings.use_home("yandexmusic"),has_youtube)
            {
                crate::sync_util::lock_or_recover(&context.pending_user_text).clear();
                tokio::task::spawn_blocking(move||crate::alice::text(&command,false)).await.map_err(|e|e.to_string())??;
                self.dialog.set_trace_meta(&context.profile.name, "alice");
                self.dialog.on_bot("Передал Алисе");self.dialog.finish_turn("");return Ok(());
            }
        }
        if is_bedtime && let Some(amb) = &context.tools.ambient {
            let _ = amb.start_async("ocean").await;
            amb.set_sleep(crate::turn_router::BEDTIME_SLEEP_MIN);
        }
        let is_whisper = is_whisper || is_bedtime;
        let mut close_after = false;
        let mut already_spoken = false;
        let answer=if !is_bedtime && active_mode == SpecialMode::Normal && !crate::turn_router::is_compound_command(command) {
            if let Some(answer)=context.host.command(command).await{Some(answer)}
            else if let Some(answer)=context.tools.ha_vacuum(command).await{Some(answer)}
            else if let Some(answer)=context.tools.smartlife_fast(command).await{Some(answer)}
            else { context.tools.fast(command).await }
        } else { None };
        let fast_home = answer.is_some();
        let answer = if let Some(a) = answer { a } else {
            let history = if active_mode == SpecialMode::Normal {
                crate::sync_util::lock_or_recover(&context.history).clone()
            } else {
                context.tools.modes.as_ref().map(|m| m.history()).unwrap_or_default()
            };
            let llm_provider = {
                let e = context.profile.effective_llm_engine();
                if e.is_empty() { "classic" } else { e }
            };
            let can_stream_chatgpt = llm_provider == "chatgpt"
                && crate::chatgpt::signed_in(&context.settings.chatgpt)
                && matches!(active_mode, SpecialMode::Normal | SpecialMode::Chat);
            let needs_tools = matches!(active_mode, SpecialMode::Normal | SpecialMode::Chat)
                && !is_pure_social_or_face_turn(command)
                && !is_pure_avatar_gesture_turn(command);
            let ((extra, defs), prefetched_auth) = tokio::join!(
                async {
                    if needs_tools {
                        context.tools.prepare_for(command).await
                    } else {
                        (String::new(), Vec::new())
                    }
                },
                async {
                    if can_stream_chatgpt {
                        if let Ok(prov) = context.host.provider("chatgpt") {
                            prov.request("auth.token", json!(null), Duration::from_secs(20)).await.ok()
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                }
            );
            let whisper_hint = crate::turn_router::build_turn_hints(
                is_bedtime,
                is_whisper,
                context.settings.expressive_mode,
                context.profile.has_3d_avatar(),
                is_night,
            );
            let sys_prompt = ModeManager::build_prompt(
                &active_mode,
                &context.instructions,
                crate::rules::BACKEND_RULES,
                &extra,
                &whisper_hint,
            );
            let speech_started = Arc::new(AtomicBool::new(false));
            let filler_handle = if crate::humanize::needs_wait_filler(command) {
                let me_f = self.clone();
                let ctx_f = context.clone();
                let started = speech_started.clone();
                let cmd_f = command.to_string();
                Some(tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(1400)).await;
                    if me_f.generation.load(Ordering::SeqCst) != generation
                        || ctx_f.has_spoken_turn.load(Ordering::SeqCst)
                        || started.load(Ordering::SeqCst)
                    {
                        return;
                    }
                    if !is_night
                        && !is_whisper
                        && let Some(chime) = crate::sfx::generate_sfx("think")
                    {
                        let _ = me_f.send_pcm_samples_ctx(Some(&ctx_f), &chime, generation).await;
                    }
                    tokio::time::sleep(Duration::from_millis(3100)).await;
                    if me_f.generation.load(Ordering::SeqCst) != generation
                        || ctx_f.has_spoken_turn.load(Ordering::SeqCst)
                        || started.swap(true, Ordering::SeqCst)
                    {
                        return;
                    }
                    let filler = crate::humanize::wait_filler(&cmd_f, &ctx_f.profile.name, &ctx_f.instructions, is_night);
                    me_f.dialog.set_filler(filler);
                    if let Ok(pcm) = me_f.synthesize_one(&ctx_f, filler, None).await
                        && me_f.generation.load(Ordering::SeqCst) == generation
                        && !ctx_f.has_spoken_turn.load(Ordering::SeqCst)
                    {
                        let _ = me_f.send_pcm_samples_ctx(Some(&ctx_f), &pcm, generation).await;
                    }
                }))
            } else {
                None
            };
            let t_llm0 = std::time::Instant::now();
            let mut prewarm_slot = prewarm_ws;
            let llm_ttft_recorded = Arc::new(AtomicBool::new(false));
            // Идём сразу в основной потоковый LLM без блокирующего ожидания локального Ollama;
            // при сбое облака ask_with_history_detail_pool сам переключится на локальный Ollama.
            let streamed_reply = if let Some(auth) = prefetched_auth {
                let (delta_tx, delta_rx) = mpsc::unbounded_channel::<String>();
                let me_s = self.clone();
                let ctx_s = context.clone();
                let pw = prewarm_slot.take();
                let ttft_f = llm_ttft_recorded.clone();
                let stream_task = tokio::spawn(async move {
                    me_s.speak_stream_deltas(&ctx_s, delta_rx, generation, is_whisper, pw, Some((t_llm0, ttft_f))).await
                });
                match crate::chatgpt::ask_codex_with_history_detail_stream(
                    &context.host,
                    auth,
                    &context.profile,
                    &sys_prompt,
                    &history,
                    text,
                    Some(&context.tools),
                    defs.clone(),
                    Some(delta_tx),
                )
                .await
                {
                    Ok(r) => {
                        let spoken = stream_task.await.ok().and_then(|res| res.ok()).unwrap_or(0);
                        if spoken > 0 && r.final_streamed {
                            already_spoken = true;
                        }
                        Some(crate::llm::AskReply { text: r.text, close_dialog: r.close_dialog, final_streamed: r.final_streamed })
                    }
                    Err(e) => {
                        stream_task.abort();
                        log::warn!("ChatGPT stream: {e}, пробую стандартный путь/фолбэк");
                        None
                    }
                }
            } else if llm_provider == "gemini" && !crate::humanize::needs_wait_filler(text) {
                let (delta_tx, delta_rx) = mpsc::unbounded_channel::<String>();
                let me_s = self.clone();
                let ctx_s = context.clone();
                let pw = prewarm_slot.take();
                let ttft_f = llm_ttft_recorded.clone();
                let stream_task = tokio::spawn(async move {
                    me_s.speak_stream_deltas(&ctx_s, delta_rx, generation, is_whisper, pw, Some((t_llm0, ttft_f))).await
                });
                match crate::llm::ask_gemini_stream(
                    &context.settings,
                    &context.profile,
                    context.proxy.as_deref(),
                    &sys_prompt,
                    &history,
                    text,
                    &context.tools,
                    &defs,
                    context.gemini_pool.as_deref(),
                    delta_tx,
                )
                .await
                {
                    Ok(r) => {
                        let spoken = stream_task.await.ok().and_then(|res| res.ok()).unwrap_or(0);
                        if spoken > 0 && r.final_streamed {
                            already_spoken = true;
                        }
                        Some(r)
                    }
                    Err(e) => {
                        stream_task.abort();
                        if e != "tool_call" {
                            log::debug!("Gemini stream: {e}, перехожу на стандартный путь");
                        }
                        None
                    }
                }
            } else if llm_provider == "ollama" && !crate::humanize::needs_wait_filler(text) {
                let (delta_tx, delta_rx) = mpsc::unbounded_channel::<String>();
                let me_s = self.clone();
                let ctx_s = context.clone();
                let pw = prewarm_slot.take();
                let ttft_f = llm_ttft_recorded.clone();
                let stream_task = tokio::spawn(async move {
                    me_s.speak_stream_deltas(&ctx_s, delta_rx, generation, is_whisper, pw, Some((t_llm0, ttft_f))).await
                });
                let model_override = if !context.profile.effective_llm_model().is_empty() {
                    context.profile.effective_llm_model()
                } else {
                    context.settings.local_llm_model.as_str()
                };
                match crate::llm::ask_local_ollama_stream(
                    &context.host,
                    &context.settings,
                    model_override,
                    &sys_prompt,
                    &history,
                    text,
                    &defs,
                    delta_tx,
                )
                .await
                {
                    Ok(r) => {
                        let spoken = stream_task.await.ok().and_then(|res| res.ok()).unwrap_or(0);
                        if spoken > 0 && r.final_streamed {
                            already_spoken = true;
                        }
                        Some(r)
                    }
                    Err(e) => {
                        stream_task.abort();
                        if e != "tool_call" {
                            log::debug!("Basalt stream: {e}, перехожу на стандартный путь");
                        }
                        None
                    }
                }
            } else {
                if let Some(pw) = prewarm_slot.take() {
                    pw.abort();
                }
                None
            };
            let reply = if let Some(r) = streamed_reply {
                r
            } else {
                match crate::llm::ask_with_history_detail_pool(&context.host,&context.settings,&context.profile,&sys_prompt,&history,text,&context.tools,defs,context.gemini_pool.as_deref()).await {
                    Ok(r) => r,
                    Err(e) => { self.record_failure(context, llm_provider, crate::voice_error::Stage::Connect, &e); return Err(e); }
                }
            };
            speech_started.store(true, Ordering::SeqCst);
            if let Some(h) = filler_handle { h.abort(); }
            if !llm_ttft_recorded.swap(true, Ordering::SeqCst) {
                self.dialog.set_timings(None, Some(t_llm0.elapsed().as_millis() as u64), None);
            }
            close_after = active_mode == SpecialMode::Normal && reply.close_dialog && !crate::music::wants_keep_talking(text);
            crate::tools::trigger_avatar_tags_in_text(&reply.text);
            let display_reply = strip_web_citations(&crate::sfx::strip_tags(&reply.text));
            if self.generation.load(Ordering::SeqCst)==generation{
                if active_mode == SpecialMode::Normal {
                    let mut h=crate::sync_util::lock_or_recover(&context.history);
                    h.push(crate::llm::Turn{role:"user",content:text.to_owned()});
                    h.push(crate::llm::Turn{role:"assistant",content:display_reply.clone()});
                    if h.len()>20{let drop_n=h.len()-20;h.drain(..drop_n);}
                } else if let Some(modes) = &context.tools.modes {
                    modes.push_turn(text, &display_reply);
                }
            }
            reply.text
        };
        if self.generation.load(Ordering::SeqCst)!=generation{return Ok(());}
        crate::sync_util::lock_or_recover(&context.pending_user_text).clear();
        self.dialog.set_trace_meta(&context.profile.name, if fast_home { "fast_home" } else { "llm" });
        self.dialog.set_bot(&strip_web_citations(&crate::sfx::strip_tags(&answer)));
        if close_after {
            if !already_spoken {
                self.speak(context, &answer, generation, is_whisper).await?;
            }
            context.has_spoken_turn.store(false, Ordering::SeqCst);
            self.dialog.finish_turn("");
            self.dialog.request_close();
            return Ok(());
        }
        if !already_spoken {
            self.speak(context,&answer,generation,is_whisper).await?;
        }
        context.has_spoken_turn.store(false, Ordering::SeqCst);
        self.dialog.finish_turn("");Ok(())
    }
    async fn synthesize_provider(&self,context:&Context,provider:&str,voice:&str,model:&str,text:&str,emotion:Option<&str>)->Result<Vec<i16>,String>{
        if provider == "fish-audio-tts"
            && let Some((api_key, ref_id, fish_model)) = fish_audio_params(context, voice, model)
        {
            return synth_fish_tts_direct(context.proxy.as_deref(), &api_key, &ref_id, &fish_model, text).await;
        }
        if provider == "local-rvc-voice" {
            match synth_local_qwen_direct(&context.host, voice, emotion, text).await {
                Ok(pcm) => return Ok(pcm),
                Err(e) => log::debug!("Local Qwen direct 24kHz TTS fallback to plugin_tts ({e})"),
            }
        }
        let result=match provider {
            "openai"=>{
                let model=if model.is_empty(){"gpt-4o-mini-tts"}else{model};
                let voice=if voice.is_empty(){"alloy"}else{voice};
                let body=json!({"model":model,"voice":voice,"input":text});
                context.host.provider("openai")?.request("openai",json!({"op":"tts","key":&context.settings.openai_key,"voice":voice,"body":body}),Duration::from_secs(60)).await?
            },
            "elevenlabs"=>{
                let model=if model.is_empty(){crate::settings::ELEVEN_DEFAULT_MODEL}else{model};
                let body=json!({"text":text,"model_id":model});
                context.host.provider("elevenlabs")?.request("elevenlabs",json!({"op":"tts","key":&context.settings.elevenlabs_key,"voice":voice,"body":body}),Duration::from_secs(60)).await?
            },
            id=>context.host.plugin_tts(id,json!({"text":text,"voice":voice,"model":model,"language":context.settings.language,"emotion":emotion.unwrap_or("")})).await?,
        };
        let b64=result["audio"].as_str().or_else(||result["audio_b64"].as_str()).ok_or("Нет голоса TTS")?;
        let bytes=B64.decode(b64).map_err(|_|"Неверный голос TTS")?;
        let rate=result["rate"].as_u64().unwrap_or(24000) as usize;
        if !matches!(rate,16000|24000|48000) || bytes.len()%2!=0{return Err("Неверный формат TTS".into());}
        let samples:Vec<i16>=bytes.chunks_exact(2).map(|b|i16::from_le_bytes([b[0],b[1]])).collect();
        Ok(resample_pcm(&samples,rate,24000))
    }
    async fn synthesize_one(&self,context:&Context,text:&str,emotion:Option<&str>)->Result<Vec<i16>,String>{
        let provider=context.profile.effective_tts_engine();
        let voice=if !context.profile.tts_voice.is_empty(){context.profile.tts_voice.as_str()}else if !context.profile.voice.is_empty(){context.profile.voice.as_str()}else if provider=="openai"{"alloy"}else{""};
        let cache_key = if text.chars().count() <= 60 {
            Some(tts_cache_key(provider, voice, &context.profile.tts_model, emotion.unwrap_or(""), text))
        } else {
            None
        };
        if let Some(ref key) = cache_key {
            let k = key.clone();
            if let Ok(Some(cached)) = tokio::task::spawn_blocking(move || tts_cache_get(&k)).await {
                return Ok(cached);
            }
        }
        let primary = match self.synthesize_provider(context, provider, voice, &context.profile.tts_model, text, emotion).await {
            Ok(pcm) => Ok(pcm),
            Err(first_err) => {
                // Один быстрый повтор при кратковременном сетевом/API сбое, чтобы длинная сказка не обрывалась на середине
                log::warn!("TTS «{provider}»: повтор после сбоя ({first_err})");
                tokio::time::sleep(Duration::from_millis(450)).await;
                self.synthesize_provider(context, provider, voice, &context.profile.tts_model, text, emotion).await
            }
        };
        match primary {
            Ok(pcm) => {
                if let Some(key) = cache_key {
                    let pcm_copy = pcm.clone();
                    drop(tokio::task::spawn_blocking(move || tts_cache_put(&key, &pcm_copy)));
                }
                Ok(pcm)
            }
            Err(primary_err) => {
                let fallback = context.profile.tts_fallback_engine.trim();
                if !fallback.is_empty() && fallback != provider {
                    log::warn!("TTS: основной провайдер «{provider}» не ответил ({primary_err}), пробую резервный «{fallback}»");
                    match self.synthesize_provider(context, fallback, "", "", text, emotion).await {
                        Ok(pcm) => return Ok(pcm),
                        Err(fb_err) => {
                            log::warn!("TTS: резервный «{fallback}» тоже не ответил: {fb_err}");
                            self.record_failure(context, fallback, crate::voice_error::Stage::Connect, &fb_err);
                            return Err(fb_err);
                        }
                    }
                }
                self.record_failure(context, provider, crate::voice_error::Stage::Connect, &primary_err);
                Err(primary_err)
            }
        }
    }
    async fn send_pcm_samples_ctx(&self, context: Option<&Context>, samples: &[i16], generation: u64) -> Result<(), String> {
        if let Some(ctx) = context
            && samples.iter().any(|&v| v != 0)
        {
            ctx.has_spoken_turn.store(true, Ordering::SeqCst);
            ctx.pending_user_text.lock().unwrap().clear();
            self.dialog.add_spoken_ms((samples.len() as u64 * 1000) / 24000);
        }
        for chunk in samples.chunks(1200) {
            let mut pcm = chunk.to_vec();
            loop {
                if self.closed.load(Ordering::SeqCst) || self.generation.load(Ordering::SeqCst) != generation {
                    return Ok(());
                }
                let tx = crate::sync_util::lock_or_recover(&self.out).clone().ok_or("Разговор закрыт")?;
                match tx.try_send(pcm) {
                    Ok(()) => break,
                    Err(std::sync::mpsc::TrySendError::Full(data)) => pcm = data,
                    Err(_) => return Ok(()),
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
        Ok(())
    }
    async fn send_pcm_samples(&self, samples: &[i16], generation: u64) -> Result<(), String> {
        self.send_pcm_samples_ctx(None, samples, generation).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn stream_fish_tts_live(
        &self,
        context: &Context,
        api_key: &str,
        ref_id: &str,
        model: &str,
        text: &str,
        mul: f32,
        generation: u64,
        led_color: Option<&'static str>,
        face_emotion: crate::led::FaceEmotion,
        t_tts0: std::time::Instant,
        recorded_timing: &AtomicBool,
    ) -> Result<bool, String> {
        const PREBUFFER_SAMPLES: usize = 4800; // 200 мс анти-джиттер буфер при 24 кГц
        let client = fish_http_client(context.proxy.as_deref())?;
        let payload = json!({
            "text": text,
            "reference_id": ref_id,
            "format": "pcm",
            "sample_rate": 24000,
            "latency": "balanced",
        });
        let mut resp = client
            .post("https://api.fish.audio/v1/tts")
            .bearer_auth(api_key)
            .header("Content-Type", "application/json")
            .header("model", model)
            .json(&payload)
            .send()
            .await
            .map_err(|e| format!("Fish Audio TTS: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Fish Audio TTS HTTP {}", resp.status().as_u16()));
        }

        let cache_eligible = text.chars().count() <= 60;
        let cache_key = cache_eligible.then(|| tts_cache_key("fish-audio-tts", ref_id, model, "", text));
        let mut carry: Option<u8> = None;
        let mut buf: Vec<i16> = Vec::with_capacity(6400);
        let mut all_samples: Vec<i16> = if cache_eligible { Vec::with_capacity(24000 * 4) } else { Vec::new() };
        let mut started_stream = false;
        let mut stream_start: Option<std::time::Instant> = None;
        let mut streamed_samples = 0usize;
        let scale_sample = (mul - 1.0).abs() > 0.02;
        let scale = |s: i16| -> i16 {
            if scale_sample {
                ((s as f32) * mul).clamp(-32767.0, 32767.0) as i16
            } else {
                s
            }
        };

        loop {
            let chunk = match resp.chunk().await {
                Ok(Some(c)) => c,
                Ok(None) => break,
                Err(e) => {
                    if started_stream {
                        log::warn!("Fish Audio stream оборвался в середине ({e}) — завершаю фразу без повтора сначала");
                        break;
                    }
                    return Err(format!("Fish Audio stream: {e}"));
                }
            };
            if self.closed.load(Ordering::SeqCst) || self.generation.load(Ordering::SeqCst) != generation {
                return Ok(started_stream);
            }
            let bytes = chunk.as_ref();
            let mut idx = 0usize;
            if let Some(prev) = carry.take() {
                if let Some(&b1) = bytes.first() {
                    let s = i16::from_le_bytes([prev, b1]);
                    buf.push(scale(s));
                    if cache_eligible && all_samples.len() <= 24000 * 6 {
                        all_samples.push(s);
                    }
                    idx = 1;
                } else {
                    carry = Some(prev);
                }
            }
            let rest = &bytes[idx..];
            for pair in rest.chunks_exact(2) {
                let s = i16::from_le_bytes([pair[0], pair[1]]);
                buf.push(scale(s));
                if cache_eligible && all_samples.len() <= 24000 * 6 {
                    all_samples.push(s);
                }
            }
            if rest.len() % 2 == 1 {
                carry = rest.last().copied();
            }

            if !started_stream && buf.len() >= PREBUFFER_SAMPLES {
                started_stream = true;
                if !recorded_timing.swap(true, Ordering::SeqCst) {
                    self.dialog.set_timings(None, None, Some(t_tts0.elapsed().as_millis() as u64));
                }
                let start_at = {
                    let now = std::time::Instant::now();
                    let cur = crate::sync_util::lock_or_recover(&context.play_cursor);
                    match *cur {
                        Some(t) if t > now => t,
                        _ => now,
                    }
                };
                stream_start = Some(start_at);
                if let Some(leds) = &context.tools.leds {
                    leds.cue_emotion(start_at, face_emotion, led_color);
                }
                streamed_samples += buf.len();
                self.send_pcm_samples_ctx(Some(context), &buf, generation).await?;
                buf.clear();
            } else if started_stream && buf.len() >= 1200 {
                streamed_samples += buf.len();
                self.send_pcm_samples_ctx(Some(context), &buf, generation).await?;
                buf.clear();
            }
        }

        if !buf.is_empty() {
            if !started_stream {
                started_stream = true;
                if !recorded_timing.swap(true, Ordering::SeqCst) {
                    self.dialog.set_timings(None, None, Some(t_tts0.elapsed().as_millis() as u64));
                }
                let start_at = {
                    let now = std::time::Instant::now();
                    let cur = crate::sync_util::lock_or_recover(&context.play_cursor);
                    match *cur {
                        Some(t) if t > now => t,
                        _ => now,
                    }
                };
                stream_start = Some(start_at);
                if let Some(leds) = &context.tools.leds {
                    leds.cue_emotion(start_at, face_emotion, led_color);
                }
            }
            streamed_samples += buf.len();
            self.send_pcm_samples_ctx(Some(context), &buf, generation).await?;
        }
        if let Some(start_at) = stream_start && streamed_samples > 0 {
            let mut cur = crate::sync_util::lock_or_recover(&context.play_cursor);
            *cur = Some(start_at + Duration::from_secs_f64(streamed_samples as f64 / 24000.0));
        }
        if started_stream && let Some(key) = cache_key && !all_samples.is_empty() && all_samples.len() <= 24000 * 6 {
            drop(tokio::task::spawn_blocking(move || tts_cache_put(&key, &all_samples)));
        }
        Ok(started_stream)
    }

    #[allow(clippy::too_many_arguments)]
    async fn stream_local_qwen_live(
        &self,
        context: &Context,
        voice: &str,
        emotion: Option<&str>,
        text: &str,
        mul: f32,
        generation: u64,
        led_color: Option<&'static str>,
        face_emotion: crate::led::FaceEmotion,
        t_tts0: std::time::Instant,
        recorded_timing: &AtomicBool,
    ) -> Result<bool, String> {
        const PREBUFFER_SAMPLES: usize = 4800; // 200 мс буфер при 24 кГц в локальной сети
        let srv = crate::tools::local_voice_url(&context.host);
        let mut payload = json!({
            "text": text,
            "sample_rate": 24000,
        });
        if !voice.trim().is_empty() && voice != "default" {
            payload["voice"] = json!(voice.trim());
        }
        if let Some(emo) = emotion.filter(|e| !e.trim().is_empty()) {
            payload["emotion"] = json!(emo.trim());
        }
        let mut resp = crate::net::direct()
            .post(format!("{srv}/speak/stream"))
            .json(&payload)
            .timeout(Duration::from_secs(30))
            .send()
            .await
            .map_err(|e| format!("Local Qwen stream: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Local Qwen stream HTTP {}", resp.status().as_u16()));
        }
        let src_rate = resp
            .headers()
            .get("x-sample-rate")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|&r| matches!(r, 16000 | 24000 | 48000))
            .unwrap_or(24000);
        let mut carry: Option<u8> = None;
        let mut buf: Vec<i16> = Vec::with_capacity(6400);
        let mut started_stream = false;
        let mut stream_start: Option<std::time::Instant> = None;
        let mut streamed_samples = 0usize;
        let scale_sample = (mul - 1.0).abs() > 0.02;
        loop {
            let chunk = match resp.chunk().await {
                Ok(Some(c)) => c,
                Ok(None) => break,
                Err(e) => {
                    if started_stream {
                        break;
                    }
                    return Err(format!("Local Qwen stream: {e}"));
                }
            };
            if self.closed.load(Ordering::SeqCst) || self.generation.load(Ordering::SeqCst) != generation {
                return Ok(started_stream);
            }
            let bytes = chunk.as_ref();
            let mut idx = 0usize;
            if let Some(prev) = carry.take() {
                if let Some(&b1) = bytes.first() {
                    buf.push(i16::from_le_bytes([prev, b1]));
                    idx = 1;
                } else {
                    carry = Some(prev);
                }
            }
            let rest = &bytes[idx..];
            for pair in rest.chunks_exact(2) {
                buf.push(i16::from_le_bytes([pair[0], pair[1]]));
            }
            if rest.len() % 2 == 1 {
                carry = rest.last().copied();
            }
            let threshold = if started_stream { 1200 } else { PREBUFFER_SAMPLES };
            if buf.len() >= threshold {
                if !started_stream {
                    started_stream = true;
                    if !recorded_timing.swap(true, Ordering::SeqCst) {
                        self.dialog.set_timings(None, None, Some(t_tts0.elapsed().as_millis() as u64));
                    }
                    let start_at = {
                        let now = std::time::Instant::now();
                        let cur = crate::sync_util::lock_or_recover(&context.play_cursor);
                        match *cur {
                            Some(t) if t > now => t,
                            _ => now,
                        }
                    };
                    stream_start = Some(start_at);
                    if let Some(leds) = &context.tools.leds {
                        leds.cue_emotion(start_at, face_emotion, led_color);
                    }
                }
                let mut out = resample_pcm(&buf, src_rate, 24000);
                if scale_sample {
                    for s in &mut out {
                        *s = ((*s as f32) * mul).clamp(-32767.0, 32767.0) as i16;
                    }
                }
                streamed_samples += out.len();
                self.send_pcm_samples_ctx(Some(context), &out, generation).await?;
                buf.clear();
            }
        }
        if !buf.is_empty() {
            if !started_stream {
                started_stream = true;
                if !recorded_timing.swap(true, Ordering::SeqCst) {
                    self.dialog.set_timings(None, None, Some(t_tts0.elapsed().as_millis() as u64));
                }
                let start_at = {
                    let now = std::time::Instant::now();
                    let cur = crate::sync_util::lock_or_recover(&context.play_cursor);
                    match *cur {
                        Some(t) if t > now => t,
                        _ => now,
                    }
                };
                stream_start = Some(start_at);
                if let Some(leds) = &context.tools.leds {
                    leds.cue_emotion(start_at, face_emotion, led_color);
                }
            }
            let mut out = resample_pcm(&buf, src_rate, 24000);
            if scale_sample {
                for s in &mut out {
                    *s = ((*s as f32) * mul).clamp(-32767.0, 32767.0) as i16;
                }
            }
            streamed_samples += out.len();
            self.send_pcm_samples_ctx(Some(context), &out, generation).await?;
        }
        if let Some(start_at) = stream_start && streamed_samples > 0 {
            let mut cur = crate::sync_util::lock_or_recover(&context.play_cursor);
            *cur = Some(start_at + Duration::from_secs_f64(streamed_samples as f64 / 24000.0));
        }
        Ok(started_stream)
    }

    #[allow(clippy::too_many_arguments)]
    async fn try_live_first_fish(
        &self,
        context: &Context,
        sentence: &str,
        emo_ref: Option<&str>,
        speed: f64,
        mul: f32,
        generation: u64,
        led_color: Option<&'static str>,
        face_emotion: crate::led::FaceEmotion,
        t_tts0: std::time::Instant,
        recorded_timing: &AtomicBool,
    ) -> Result<bool, String> {
        if (speed - 1.0).abs() > 0.02 {
            return Ok(false);
        }
        let provider = context.profile.effective_tts_engine();
        if provider == "local-rvc-voice" {
            let voice = effective_tts_voice(&context.profile);
            return self
                .stream_local_qwen_live(context, voice, emo_ref, sentence, mul, generation, led_color, face_emotion, t_tts0, recorded_timing)
                .await;
        }
        if provider != "fish-audio-tts" {
            return Ok(false);
        }
        let voice = effective_tts_voice(&context.profile);
        let Some((api_key, ref_id, fish_model)) = fish_audio_params(context, voice, &context.profile.tts_model) else {
            return Ok(false);
        };
        if sentence.chars().count() <= 60 && emo_ref.is_none() && (mul - 1.0).abs() <= 0.02 {
            let key = tts_cache_key("fish-audio-tts", &ref_id, &fish_model, "", sentence);
            if tokio::task::spawn_blocking(move || tts_cache_get(&key)).await.ok().flatten().is_some() {
                return Ok(false);
            }
        }
        match self
            .stream_fish_tts_live(context, &api_key, &ref_id, &fish_model, sentence, mul, generation, led_color, face_emotion, t_tts0, recorded_timing)
            .await
        {
            Ok(true) => Ok(true),
            Ok(false) => Ok(false),
            Err(first_err) => {
                log::warn!("TTS stream «fish-audio-tts»: повтор после сбоя ({first_err})");
                tokio::time::sleep(Duration::from_millis(350)).await;
                self.stream_fish_tts_live(context, &api_key, &ref_id, &fish_model, sentence, mul, generation, led_color, face_emotion, t_tts0, recorded_timing)
                    .await
            }
        }
    }
    /// Синтезирует один потоковый фрагмент (сцену/SFX/речь) в готовый список PCM-операций для конвейера,
    /// либо (если `live_first` == true) стримит самую первую фразу напрямую из Fish Audio в динамик.
    #[allow(clippy::too_many_arguments)]
    async fn synth_stream_chunk_or_live(
        self: &Arc<Self>,
        context: &Arc<Context>,
        text: &str,
        initial_emotion: Option<&str>,
        generation: u64,
        whisper: bool,
        live_first: bool,
        t_tts0: std::time::Instant,
        recorded_timing: &Arc<AtomicBool>,
    ) -> Result<StreamChunkOutcome, String> {
        let (segments, _) = crate::sfx::parse_segments_with_default(text, initial_emotion);
        let mut ops = Vec::new();
        let mut streamed_any = false;
        let mut allow_live = live_first && segments.len() == 1;
        for seg in segments {
            if self.closed.load(Ordering::SeqCst) || self.generation.load(Ordering::SeqCst) != generation {
                return Ok(StreamChunkOutcome { ops: Vec::new(), streamed_any });
            }
            match seg {
                crate::sfx::Segment::Scene(scene) => {
                    let col = crate::sfx::scene_stage_color(&scene);
                    crate::avatar::record_stage_fx("scene", col, 1.8, 2200);
                    ops.push(StreamAudioOp::Scene(scene));
                }
                crate::sfx::Segment::AvatarAction(act) => {
                    crate::avatar::record_avatar_action(&act, "");
                }
                crate::sfx::Segment::LedColor(hex) => {
                    crate::avatar::record_stage_fx("led", &hex, 2.2, 1600);
                }
                crate::sfx::Segment::Sfx(name) => {
                    if let Some(col) = crate::sfx::sfx_stage_color(&name) {
                        crate::avatar::record_stage_fx(&name, col, 2.8, 750);
                    }
                    if let Some(pcm) = crate::sfx::generate_sfx(&name) {
                        ops.push(StreamAudioOp::Pcm {
                            samples: pcm,
                            led_color: crate::sfx::sfx_stage_color(&name),
                            emotion: crate::led::FaceEmotion::Neutral,
                        });
                    }
                }
                crate::sfx::Segment::Speech { text: seg_text, emotion, speaker } => {
                    let cleaned = clean_for_tts(&seg_text);
                    if !cleaned.chars().any(char::is_alphanumeric) {
                        continue;
                    }
                    let emo_ref = emotion.as_deref();
                    let (emo_speed, emo_gain) = emo_ref.map(crate::sfx::emotion_speed_gain).unwrap_or((1.0, 1.0));
                    let (spk_speed, spk_color) = speaker.as_deref().map(crate::sfx::speaker_style).unwrap_or((1.0, ""));
                    let led_color = emo_ref
                        .and_then(crate::sfx::emotion_led_color)
                        .or_else(|| (!spk_color.is_empty()).then_some(spk_color));
                    let sentences = split_sentences(&cleaned);
                    for s in sentences {
                        if self.closed.load(Ordering::SeqCst) || self.generation.load(Ordering::SeqCst) != generation {
                            return Ok(StreamChunkOutcome { ops: Vec::new(), streamed_any });
                        }
                        let face_emotion = resolve_face_emotion(emo_ref, &s, whisper);
                        let speed = (context.profile.tts_speed * emo_speed * spk_speed).clamp(0.75, 1.35);
                        let mul = if whisper || emo_ref == Some("whisper") { 0.35_f32 } else { emo_gain };
                        if allow_live {
                            allow_live = false;
                            match self
                                .try_live_first_fish(context, &s, emo_ref, speed, mul, generation, led_color, face_emotion, t_tts0, recorded_timing)
                                .await
                            {
                                Ok(true) => {
                                    streamed_any = true;
                                    continue;
                                }
                                Ok(false) => {}
                                Err(e) => {
                                    log::warn!("TTS live stream fallback for first chunk: {e}");
                                }
                            }
                        }
                        let mut samples = self.synthesize_one(context, &s, emo_ref).await?;
                        if (speed - 1.0).abs() > 0.02 {
                            samples = time_stretch_pcm(&samples, speed);
                        }
                        if (mul - 1.0).abs() > 0.02 {
                            for v in &mut samples {
                                *v = ((*v as f32) * mul).clamp(-32767.0, 32767.0) as i16;
                            }
                        }
                        ops.push(StreamAudioOp::Pcm { samples, led_color, emotion: face_emotion });
                    }
                }
            }
        }
        Ok(StreamChunkOutcome { ops, streamed_any })
    }

    async fn play_stream_ops(
        self: &Arc<Self>,
        context: &Arc<Context>,
        ops: Vec<StreamAudioOp>,
        generation: u64,
    ) -> Result<bool, String> {
        let mut played_pcm = false;
        for op in ops {
            if self.closed.load(Ordering::SeqCst) || self.generation.load(Ordering::SeqCst) != generation {
                return Ok(played_pcm);
            }
            match op {
                StreamAudioOp::Scene(scene) => {
                    if let Some(amb) = &context.tools.ambient {
                        let mapped = match scene.as_str() {
                            "tavern" | "fireplace" | "таверна" => Some("fireplace"),
                            "storm" | "rain" | "forest" | "шторм" | "лес" => Some("rain"),
                            "ocean" | "sea" | "океан" => Some("ocean"),
                            "noir" | "jazz" | "нуар" => Some("jazz"),
                            "chill" => Some("chill"),
                            _ => None,
                        };
                        if let Some(id) = mapped {
                            let _ = amb.start(id);
                        }
                    }
                }
                StreamAudioOp::Pcm { samples, led_color, emotion } => {
                    context.schedule_emotion(emotion, led_color, samples.len());
                    self.send_pcm_samples_ctx(Some(context), &samples, generation).await?;
                    played_pcm = true;
                }
            }
        }
        Ok(played_pcm)
    }

    /// Один постоянный WebSocket Fish Audio Live (`wss://api.fish.audio/v1/tts/live`, MessagePack) на весь ответ LLM:
    /// принимает уже прогретое в параллель с STT соединение (если оно готово) для нулевого overhead на TLS+WS.
    async fn try_fish_ws_stream(
        self: &Arc<Self>,
        context: &Arc<Context>,
        rx: mpsc::UnboundedReceiver<String>,
        generation: u64,
        whisper: bool,
        prewarmed: Option<PrewarmedFishWsHandle>,
        llm_ttft: Option<(std::time::Instant, Arc<AtomicBool>)>,
    ) -> Result<usize, (mpsc::UnboundedReceiver<String>, String)> {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;

        if whisper
            || (context.profile.tts_speed - 1.0).abs() > 0.02
            || context.profile.effective_tts_engine() != "fish-audio-tts"
        {
            if let Some(h) = prewarmed { h.abort(); }
            return Err((rx, "ws disabled for mode".into()));
        }
        // Через SOCKS5 VPN используем HTTP/2 reqwest (tokio-tungstenite ходит напрямую по TLS)
        if context.proxy.as_ref().is_some_and(|p| !matches!(p.route("plugins"), crate::vpn::Route::Direct)) {
            if let Some(h) = prewarmed { h.abort(); }
            return Err((rx, "proxy active".into()));
        }

        let ws = if let Some(h) = prewarmed {
            match tokio::time::timeout(Duration::from_secs(4), h).await {
                Ok(Ok(Ok(ws))) => ws,
                Ok(Ok(Err(e))) => return Err((rx, e)),
                Ok(Err(_)) => return Err((rx, "Fish WS prewarm cancelled".into())),
                Err(_) => return Err((rx, "Fish WS prewarm timeout".into())),
            }
        } else {
            let Some(h) = spawn_prewarm_fish_ws(context) else {
                return Err((rx, "no fish params".into()));
            };
            match tokio::time::timeout(Duration::from_secs(4), h).await {
                Ok(Ok(Ok(ws))) => ws,
                Ok(Ok(Err(e))) => return Err((rx, e)),
                Ok(Err(_)) => return Err((rx, "Fish WS connect cancelled".into())),
                Err(_) => return Err((rx, "Fish WS connect timeout".into())),
            }
        };

        let (mut ws_tx, mut ws_rx) = ws.split();

        let me = self.clone();
        let ctx = context.clone();
        let mut rx = rx;
        let sent_any_text = Arc::new(AtomicBool::new(false));
        let sent_any_w = sent_any_text.clone();
        let tts_start_slot: Arc<std::sync::Mutex<Option<std::time::Instant>>> = Arc::new(std::sync::Mutex::new(None));
        let tts_start_w = tts_start_slot.clone();
        struct DirectorBeat {
            emotion: crate::led::FaceEmotion,
            led_color: Option<String>,
            explicit_led: bool,
            avatar_action: Option<String>,
            sfx: Option<String>,
            scene: Option<String>,
        }
        let director_beats: Arc<std::sync::Mutex<std::collections::VecDeque<DirectorBeat>>> =
            Arc::new(std::sync::Mutex::new(std::collections::VecDeque::new()));
        let director_beats_w = director_beats.clone();
        let writer = tokio::spawn(async move {
            let mut buf = String::new();
            let mut full = String::new();
            let mut sent_first = false;
            let mut carried_emotion: Option<String> = None;
            let handle_chunk = |chunk: &str,
                                sent_first: &mut bool,
                                carried_emotion: &mut Option<String>|
             -> String {
                let (chunk_segs, next_emo) =
                    crate::sfx::parse_segments_with_default(chunk, carried_emotion.as_deref());
                *carried_emotion = next_emo;
                let mut spoken_parts: Vec<String> = Vec::new();
                let mut beat = DirectorBeat {
                    emotion: crate::led::FaceEmotion::Neutral,
                    led_color: None,
                    explicit_led: false,
                    avatar_action: None,
                    sfx: None,
                    scene: None,
                };
                let mut has_speech = false;
                for seg in chunk_segs {
                    match seg {
                        crate::sfx::Segment::Scene(scene) => {
                            beat.scene = Some(scene);
                        }
                        crate::sfx::Segment::Sfx(name) => {
                            if beat.sfx.is_none() {
                                beat.sfx = Some(name);
                            }
                        }
                        crate::sfx::Segment::AvatarAction(act) => {
                            if beat.avatar_action.is_none() {
                                beat.avatar_action = Some(act);
                            }
                        }
                        crate::sfx::Segment::LedColor(hex) => {
                            beat.led_color = Some(hex);
                            beat.explicit_led = true;
                        }
                        crate::sfx::Segment::Speech { text: seg_text, emotion, speaker } => {
                            let clean_seg = clean_for_tts(&seg_text);
                            if !clean_seg.chars().any(char::is_alphanumeric) {
                                continue;
                            }
                            if !has_speech {
                                let emo_ref = emotion.as_deref();
                                if beat.led_color.is_none() {
                                    beat.led_color = emo_ref
                                        .and_then(crate::sfx::emotion_led_color)
                                        .or_else(|| {
                                            speaker
                                                .as_deref()
                                                .map(|sp| crate::sfx::speaker_style(sp).1)
                                                .filter(|c| !c.is_empty())
                                        })
                                        .map(String::from);
                                }
                                beat.emotion = resolve_face_emotion(emo_ref, &clean_seg, whisper);
                                has_speech = true;
                            }
                            spoken_parts.push(clean_seg);
                        }
                    }
                }
                let joined = spoken_parts.join(" ");
                if !joined.is_empty() {
                    crate::sync_util::lock_or_recover(&director_beats_w).push_back(beat);
                    let msg = if *sent_first { format!(" {joined}") } else { joined };
                    *sent_first = true;
                    msg
                } else {
                    if let Some(ref sc) = beat.scene
                        && let Some(amb) = &ctx.tools.ambient
                    {
                        let mapped = match sc.as_str() {
                            "tavern" | "fireplace" | "таверна" => Some("fireplace"),
                            "storm" | "rain" | "forest" | "шторм" | "лес" => Some("rain"),
                            "ocean" | "sea" | "океан" => Some("ocean"),
                            "noir" | "jazz" | "нуар" => Some("jazz"),
                            "chill" => Some("chill"),
                            _ => None,
                        };
                        if let Some(id) = mapped {
                            let _ = amb.start(id);
                        }
                        crate::avatar::record_stage_fx("scene", crate::sfx::scene_stage_color(sc), 1.8, 2200);
                    }
                    if let Some(ref act) = beat.avatar_action {
                        crate::avatar::record_avatar_action(act, "");
                    }
                    if beat.explicit_led
                        && let Some(ref hex) = beat.led_color
                    {
                        crate::avatar::record_stage_fx("led", hex, 2.2, 1600);
                    }
                    String::new()
                }
            };
            while let Some(delta) = rx.recv().await {
                if me.closed.load(Ordering::SeqCst) || me.generation.load(Ordering::SeqCst) != generation {
                    break;
                }
                if let Some((t_l0, ref flag)) = llm_ttft
                    && !flag.swap(true, Ordering::SeqCst)
                {
                    me.dialog.set_timings(None, Some(t_l0.elapsed().as_millis() as u64), None);
                }
                buf.push_str(&delta);
                full.push_str(&delta);
                while let Some(chunk) = pop_ready_sentence(&mut buf, !sent_first) {
                    let shown = strip_web_citations(&crate::sfx::strip_tags(&full));
                    if !shown.is_empty() {
                        me.dialog.set_bot(&shown);
                    }
                    let text_msg = handle_chunk(&chunk, &mut sent_first, &mut carried_emotion);
                    if !text_msg.is_empty() {
                        {
                            let mut ts = tts_start_w.lock().unwrap();
                            if ts.is_none() {
                                *ts = Some(std::time::Instant::now());
                            }
                        }
                        if ws_tx.send(Message::Binary(crate::msgpack::encode_fish_text(&text_msg).into())).await.is_err() {
                            return;
                        }
                        if ws_tx.send(Message::Binary(crate::msgpack::encode_fish_flush().into())).await.is_err() {
                            return;
                        }
                        sent_any_w.store(true, Ordering::SeqCst);
                    }
                }
            }
            let shown = strip_web_citations(&crate::sfx::strip_tags(&full));
            if !shown.is_empty() {
                me.dialog.set_bot(&shown);
            }
            let rest_raw = buf.trim().to_string();
            if !rest_raw.is_empty() {
                let text_msg = handle_chunk(&rest_raw, &mut sent_first, &mut carried_emotion);
                if !text_msg.is_empty() {
                    {
                        let mut ts = tts_start_w.lock().unwrap();
                        if ts.is_none() {
                            *ts = Some(std::time::Instant::now());
                        }
                    }
                    let _ = ws_tx.send(Message::Binary(crate::msgpack::encode_fish_text(&text_msg).into())).await;
                    let _ = ws_tx.send(Message::Binary(crate::msgpack::encode_fish_flush().into())).await;
                    sent_any_w.store(true, Ordering::SeqCst);
                }
            }
            let _ = ws_tx.send(Message::Binary(crate::msgpack::encode_fish_stop().into())).await;
        });

        const PREBUFFER_SAMPLES: usize = 4800; // 200 мс анти-джиттер при 24 кГц
        let mut carry: Option<u8> = None;
        let mut pcm_buf: Vec<i16> = Vec::with_capacity(4800);
        let mut started_audio = false;
        let mut recorded_timing = false;

        while let Some(msg) = ws_rx.next().await {
            if self.closed.load(Ordering::SeqCst) || self.generation.load(Ordering::SeqCst) != generation {
                break;
            }
            match msg {
                Ok(Message::Binary(data)) => match crate::msgpack::decode_fish_event(&data) {
                    Some(crate::msgpack::FishWsEvent::Audio(bytes)) => {
                        let mut idx = 0usize;
                        if let Some(prev) = carry.take() {
                            if let Some(&b1) = bytes.first() {
                                pcm_buf.push(i16::from_le_bytes([prev, b1]));
                                idx = 1;
                            } else {
                                carry = Some(prev);
                            }
                        }
                        let rest = &bytes[idx..];
                        for pair in rest.chunks_exact(2) {
                            pcm_buf.push(i16::from_le_bytes([pair[0], pair[1]]));
                        }
                        if rest.len() % 2 == 1 {
                            carry = rest.last().copied();
                        }
                        let need = if started_audio { 1200 } else { PREBUFFER_SAMPLES };
                        if pcm_buf.len() >= need {
                            let next_beat = crate::sync_util::lock_or_recover(&director_beats).pop_front();
                            if let Some(beat) = next_beat {
                                if let Some(ref sc) = beat.scene {
                                    if let Some(amb) = &context.tools.ambient {
                                        let mapped = match sc.as_str() {
                                            "tavern" | "fireplace" | "таверна" => Some("fireplace"),
                                            "storm" | "rain" | "forest" | "шторм" | "лес" => Some("rain"),
                                            "ocean" | "sea" | "океан" => Some("ocean"),
                                            "noir" | "jazz" | "нуар" => Some("jazz"),
                                            "chill" => Some("chill"),
                                            _ => None,
                                        };
                                        if let Some(id) = mapped {
                                            let _ = amb.start(id);
                                        }
                                    }
                                    crate::avatar::record_stage_fx("scene", crate::sfx::scene_stage_color(sc), 1.8, 2200);
                                }
                                if let Some(ref sfx_name) = beat.sfx {
                                    if let Some(col) = crate::sfx::sfx_stage_color(sfx_name) {
                                        crate::avatar::record_stage_fx(sfx_name, col, 2.8, 750);
                                    }
                                    if !whisper && let Some(sfx_pcm) = crate::sfx::generate_sfx(sfx_name) {
                                        context.advance_silence(sfx_pcm.len());
                                        let _ = self.send_pcm_samples_ctx(Some(context), &sfx_pcm, generation).await;
                                    }
                                }
                                if let Some(ref act) = beat.avatar_action {
                                    crate::avatar::record_avatar_action(act, "");
                                }
                                if beat.explicit_led
                                    && let Some(ref hex) = beat.led_color
                                {
                                    crate::avatar::record_stage_fx("led", hex, 2.2, 1600);
                                }
                                context.schedule_emotion(beat.emotion, beat.led_color.as_deref(), pcm_buf.len());
                            } else if !started_audio {
                                context.schedule_emotion(crate::led::FaceEmotion::Neutral, None, pcm_buf.len());
                            } else {
                                context.advance_silence(pcm_buf.len());
                            }
                            started_audio = true;
                            if !recorded_timing {
                                recorded_timing = true;
                                if let Some(t0) = *tts_start_slot.lock().unwrap() {
                                    self.dialog.set_timings(None, None, Some(t0.elapsed().as_millis() as u64));
                                }
                            }
                            if self.send_pcm_samples_ctx(Some(context), &pcm_buf, generation).await.is_err() {
                                break;
                            }
                            pcm_buf.clear();
                        }
                    }
                    Some(crate::msgpack::FishWsEvent::Finish) => break,
                    _ => {}
                },
                Ok(Message::Close(_)) => break,
                Err(e) => {
                    log::warn!("Fish WS read error: {e}");
                    break;
                }
                _ => {}
            }
        }
        writer.abort();
        if !pcm_buf.is_empty() && !self.closed.load(Ordering::SeqCst) && self.generation.load(Ordering::SeqCst) == generation {
            let next_beat = crate::sync_util::lock_or_recover(&director_beats).pop_front();
            if let Some(beat) = next_beat {
                if let Some(ref sc) = beat.scene {
                    crate::avatar::record_stage_fx("scene", crate::sfx::scene_stage_color(sc), 1.8, 2200);
                }
                if let Some(ref sfx_name) = beat.sfx {
                    if let Some(col) = crate::sfx::sfx_stage_color(sfx_name) {
                        crate::avatar::record_stage_fx(sfx_name, col, 2.8, 750);
                    }
                    if !whisper && let Some(sfx_pcm) = crate::sfx::generate_sfx(sfx_name) {
                        context.advance_silence(sfx_pcm.len());
                        let _ = self.send_pcm_samples_ctx(Some(context), &sfx_pcm, generation).await;
                    }
                }
                if let Some(ref act) = beat.avatar_action {
                    crate::avatar::record_avatar_action(act, "");
                }
                if beat.explicit_led
                    && let Some(ref hex) = beat.led_color
                {
                    crate::avatar::record_stage_fx("led", hex, 2.2, 1600);
                }
                context.schedule_emotion(beat.emotion, beat.led_color.as_deref(), pcm_buf.len());
            } else if !started_audio {
                context.schedule_emotion(crate::led::FaceEmotion::Neutral, None, pcm_buf.len());
            } else {
                context.advance_silence(pcm_buf.len());
            }
            started_audio = true;
            if !recorded_timing {
                if let Some(t0) = *tts_start_slot.lock().unwrap() {
                    self.dialog.set_timings(None, None, Some(t0.elapsed().as_millis() as u64));
                }
            }
            let _ = self.send_pcm_samples_ctx(Some(context), &pcm_buf, generation).await;
        }
        if started_audio {
            let tail = vec![0i16; 5760]; // 240 мс хвост тишины для ALSA
            context.advance_silence(tail.len());
            let _ = self.send_pcm_samples(&tail, generation).await;
            Ok(1)
        } else {
            // Соединение открылось, но аудио не пришло (напр. сервер отклонил WS) —
            // вернём 0, чтобы `turn()` проговорил готовый ответ через обычный `self.speak()`.
            if sent_any_text.load(Ordering::SeqCst) {
                log::warn!("Fish WS завершился без аудио — перехожу на стандартную озвучку");
            }
            Ok(0)
        }
    }

    /// Потоковая озвучка по мере прихода предложений от LLM с конвейерным предсинтезом (до 2 фраз в параллель):
    /// при Fish Audio напрямую использует прогретый WebSocket Live, иначе первая фраза стримится по HTTP/2.
    async fn speak_stream_deltas(
        self: &Arc<Self>,
        context: &Arc<Context>,
        mut rx: mpsc::UnboundedReceiver<String>,
        generation: u64,
        whisper: bool,
        prewarmed: Option<PrewarmedFishWsHandle>,
        llm_ttft: Option<(std::time::Instant, Arc<AtomicBool>)>,
    ) -> Result<usize, String> {
        match self.try_fish_ws_stream(context, rx, generation, whisper, prewarmed, llm_ttft).await {
            Ok(spoken) => return Ok(spoken),
            Err((returned_rx, reason)) => {
                if !matches!(reason.as_str(), "ws disabled for mode" | "proxy active" | "no fish params") {
                    log::debug!("Fish WS fallback to HTTP/2 ({reason})");
                }
                rx = returned_rx;
            }
        }
        let mut buf = String::new();
        let mut full = String::new();
        let mut pending: std::collections::VecDeque<String> = std::collections::VecDeque::new();
        let mut in_flight: std::collections::VecDeque<tokio::task::JoinHandle<Result<StreamChunkOutcome, String>>> =
            std::collections::VecDeque::new();
        let mut rx_done = false;
        let mut spoken = 0usize;
        let mut queued_any = false;
        let mut live_attempted = false;
        let mut carried_emotion: Option<String> = None;
        let recorded_timing = Arc::new(AtomicBool::new(false));
        let t_tts0 = std::time::Instant::now();

        let abort_all = |q: &mut std::collections::VecDeque<tokio::task::JoinHandle<Result<StreamChunkOutcome, String>>>| {
            while let Some(h) = q.pop_front() {
                h.abort();
            }
        };

        loop {
            if self.closed.load(Ordering::SeqCst) || self.generation.load(Ordering::SeqCst) != generation {
                abort_all(&mut in_flight);
                return Ok(spoken);
            }
            while in_flight.len() < 3 {
                let Some(chunk) = pending.pop_front() else { break };
                let live_first = !live_attempted && in_flight.is_empty() && spoken == 0;
                live_attempted = true;
                let init_emo = carried_emotion.clone();
                let (_, next_emo) = crate::sfx::parse_segments_with_default(&chunk, init_emo.as_deref());
                carried_emotion = next_emo;
                let me = self.clone();
                let ctx = context.clone();
                let rec = recorded_timing.clone();
                in_flight.push_back(tokio::spawn(async move {
                    me.synth_stream_chunk_or_live(&ctx, &chunk, init_emo.as_deref(), generation, whisper, live_first, t_tts0, &rec).await
                }));
            }
            if rx_done && in_flight.is_empty() && pending.is_empty() {
                break;
            }
            if !in_flight.is_empty() && !rx_done {
                tokio::select! {
                    biased;
                    maybe_delta = rx.recv() => {
                        match maybe_delta {
                            Some(delta) => {
                                buf.push_str(&delta);
                                full.push_str(&delta);
                                while let Some(chunk) = pop_ready_sentence(&mut buf, !queued_any) {
                                    crate::tools::trigger_avatar_tags_in_text(&chunk);
                                    let shown = strip_web_citations(&crate::sfx::strip_tags(&full));
                                    if !shown.is_empty() {
                                        self.dialog.set_bot(&shown);
                                    }
                                    if has_speakable_chunk(&chunk) {
                                        queued_any = true;
                                        pending.push_back(chunk);
                                    }
                                }
                            }
                            None => {
                                rx_done = true;
                                let shown = strip_web_citations(&crate::sfx::strip_tags(&full));
                                if !shown.is_empty() {
                                    self.dialog.set_bot(&shown);
                                }
                                let rest = buf.trim().to_string();
                                buf.clear();
                                if !rest.is_empty() {
                                    crate::tools::trigger_avatar_tags_in_text(&rest);
                                }
                                if !rest.is_empty() && has_speakable_chunk(&rest) {
                                    queued_any = true;
                                    pending.push_back(rest);
                                }
                            }
                        }
                    }
                    res = in_flight.front_mut().unwrap() => {
                        let _ = in_flight.pop_front();
                        let outcome = match res {
                            Ok(Ok(outcome)) => outcome,
                            Ok(Err(e)) => {
                                abort_all(&mut in_flight);
                                return Err(e);
                            }
                            Err(_) => {
                                abort_all(&mut in_flight);
                                return Ok(spoken);
                            }
                        };
                        if !outcome.ops.is_empty() && !recorded_timing.swap(true, Ordering::SeqCst) {
                            self.dialog.set_timings(None, None, Some(t_tts0.elapsed().as_millis() as u64));
                        }
                        let played_ops = self.play_stream_ops(context, outcome.ops, generation).await?;
                        if outcome.streamed_any || played_ops {
                            spoken += 1;
                            let pause = vec![0i16; 3600]; // 150 мс пауза между фразами
                            context.advance_silence(pause.len());
                            let _ = self.send_pcm_samples(&pause, generation).await;
                        }
                    }
                }
            } else if !rx_done {
                match rx.recv().await {
                    Some(delta) => {
                        buf.push_str(&delta);
                        full.push_str(&delta);
                        while let Some(chunk) = pop_ready_sentence(&mut buf, !queued_any) {
                            let shown = strip_web_citations(&crate::sfx::strip_tags(&full));
                            if !shown.is_empty() {
                                self.dialog.set_bot(&shown);
                            }
                            if has_speakable_chunk(&chunk) {
                                queued_any = true;
                                pending.push_back(chunk);
                            }
                        }
                    }
                    None => {
                        rx_done = true;
                        let shown = strip_web_citations(&crate::sfx::strip_tags(&full));
                        if !shown.is_empty() {
                            self.dialog.set_bot(&shown);
                        }
                        let rest = buf.trim().to_string();
                        buf.clear();
                        if !rest.is_empty() && has_speakable_chunk(&rest) {
                            queued_any = true;
                            pending.push_back(rest);
                        }
                    }
                }
            } else if let Some(h) = in_flight.pop_front() {
                let outcome = match h.await {
                    Ok(Ok(outcome)) => outcome,
                    Ok(Err(e)) => {
                        abort_all(&mut in_flight);
                        return Err(e);
                    }
                    Err(_) => {
                        abort_all(&mut in_flight);
                        return Ok(spoken);
                    }
                };
                if !outcome.ops.is_empty() && !recorded_timing.swap(true, Ordering::SeqCst) {
                    self.dialog.set_timings(None, None, Some(t_tts0.elapsed().as_millis() as u64));
                }
                let played_ops = self.play_stream_ops(context, outcome.ops, generation).await?;
                if outcome.streamed_any || played_ops {
                    spoken += 1;
                    if !in_flight.is_empty() || !pending.is_empty() {
                        let pause = vec![0i16; 3600]; // 150 мс пауза между фразами
                        context.advance_silence(pause.len());
                        let _ = self.send_pcm_samples(&pause, generation).await;
                    }
                }
            }
        }
        if spoken > 0 {
            let tail = vec![0i16; 5760]; // 240 мс хвост тишины для ALSA
            context.advance_silence(tail.len());
            let _ = self.send_pcm_samples(&tail, generation).await;
        }
        Ok(spoken)
    }

    async fn speak(self: &Arc<Self>,context:&Arc<Context>,text:&str,generation:u64,whisper:bool)->Result<(),String>{
        self.speak_inner(context, text, generation, whisper, true).await
    }

    async fn speak_inner(self: &Arc<Self>,context:&Arc<Context>,text:&str,generation:u64,whisper:bool,add_tail:bool)->Result<(),String>{
        let segments = crate::sfx::parse_segments(text);
        if segments.is_empty() { return Ok(()); }
        let t_tts0 = std::time::Instant::now();
        let recorded_timing = AtomicBool::new(false);
        let mut used_live_first = false;

        for seg in segments {
            if self.closed.load(Ordering::SeqCst) || self.generation.load(Ordering::SeqCst) != generation {
                return Ok(());
            }
            match seg {
                crate::sfx::Segment::Scene(scene) => {
                    if let Some(amb) = &context.tools.ambient {
                        let mapped = match scene.as_str() {
                            "tavern" | "fireplace" | "таверна" => Some("fireplace"),
                            "storm" | "rain" | "forest" | "шторм" | "лес" => Some("rain"),
                            "ocean" | "sea" | "океан" => Some("ocean"),
                            "noir" | "jazz" | "нуар" => Some("jazz"),
                            "chill" => Some("chill"),
                            _ => None,
                        };
                        if let Some(id) = mapped {
                            let _ = amb.start(id);
                        }
                    }
                    crate::avatar::record_stage_fx("scene", crate::sfx::scene_stage_color(&scene), 1.8, 2200);
                }
                crate::sfx::Segment::AvatarAction(act) => {
                    crate::avatar::record_avatar_action(&act, "");
                }
                crate::sfx::Segment::LedColor(hex) => {
                    crate::avatar::record_stage_fx("led", &hex, 2.2, 1600);
                }
                crate::sfx::Segment::Sfx(name) => {
                    if let Some(col) = crate::sfx::sfx_stage_color(&name) {
                        crate::avatar::record_stage_fx(&name, col, 2.8, 750);
                    }
                    if let Some(pcm) = crate::sfx::generate_sfx(&name) {
                        context.advance_silence(pcm.len());
                        self.send_pcm_samples_ctx(Some(context), &pcm, generation).await?;
                    }
                }
                crate::sfx::Segment::Speech { text: seg_text, emotion, speaker } => {
                    let cleaned = clean_for_tts(&seg_text);
                    if !cleaned.chars().any(char::is_alphanumeric) { continue; }
                    let sentences = split_sentences(&cleaned);
                    if sentences.is_empty() { continue; }

                    let emo_ref = emotion.as_deref();
                    let (emo_speed, emo_gain) = emo_ref.map(crate::sfx::emotion_speed_gain).unwrap_or((1.0, 1.0));
                    let (spk_speed, spk_color) = speaker.as_deref().map(crate::sfx::speaker_style).unwrap_or((1.0, ""));
                    let led_color = emo_ref
                        .and_then(crate::sfx::emotion_led_color)
                        .or_else(|| (!spk_color.is_empty()).then_some(spk_color));

                    let emo_owned = emotion.clone();
                    let speed = (context.profile.tts_speed * emo_speed * spk_speed).clamp(0.75, 1.35);
                    let mul = if whisper || emo_ref == Some("whisper") { 0.35_f32 } else { emo_gain };
                    let mut start_idx = 0usize;
                    if !used_live_first {
                        used_live_first = true;
                        let first_face = resolve_face_emotion(emo_ref, &sentences[0], whisper);
                        let mut prefetch_next: Option<tokio::task::JoinHandle<Result<Vec<i16>, String>>> = if sentences.len() > 1 {
                            let me = self.clone();
                            let ctx = context.clone();
                            let s1 = sentences[1].clone();
                            let em = emo_owned.clone();
                            Some(tokio::spawn(async move { me.synthesize_one(&ctx, &s1, em.as_deref()).await }))
                        } else {
                            None
                        };
                        match self
                            .try_live_first_fish(context, &sentences[0], emo_ref, speed, mul, generation, led_color, first_face, t_tts0, &recorded_timing)
                            .await
                        {
                            Ok(true) => {
                                start_idx = 1;
                                if sentences.len() > 1 {
                                    let pause = vec![0i16; 2880];
                                    context.advance_silence(pause.len());
                                    let _ = self.send_pcm_samples(&pause, generation).await;
                                }
                            }
                            Ok(false) | Err(_) => {
                                if let Some(h) = prefetch_next.take() {
                                    h.abort();
                                }
                            }
                        }
                        if start_idx == 1 {
                            if let Some(h) = prefetch_next {
                                let mut next_fut = Some(h);
                                for i in 1..sentences.len() {
                                    if self.closed.load(Ordering::SeqCst) || self.generation.load(Ordering::SeqCst) != generation {
                                        if let Some(h) = next_fut.take() { h.abort(); }
                                        return Ok(());
                                    }
                                    let current_fut = next_fut.take().unwrap();
                                    let mut samples = match current_fut.await {
                                        Ok(Ok(s)) => s,
                                        Ok(Err(e)) => return Err(e),
                                        Err(_) => return Ok(()),
                                    };
                                    if (speed - 1.0).abs() > 0.02 {
                                        samples = time_stretch_pcm(&samples, speed);
                                    }
                                    if (mul - 1.0).abs() > 0.02 {
                                        for s in &mut samples {
                                            *s = ((*s as f32) * mul).clamp(-32767.0, 32767.0) as i16;
                                        }
                                    }
                                    if i + 1 < sentences.len() {
                                        let me = self.clone();
                                        let ctx = context.clone();
                                        let s_next = sentences[i + 1].clone();
                                        let em = emo_owned.clone();
                                        next_fut = Some(tokio::spawn(async move { me.synthesize_one(&ctx, &s_next, em.as_deref()).await }));
                                    }
                                    context.schedule_emotion(
                                        resolve_face_emotion(emo_ref, &sentences[i], whisper),
                                        led_color,
                                        samples.len(),
                                    );
                                    if let Err(e) = self.send_pcm_samples_ctx(Some(context), &samples, generation).await {
                                        if let Some(h) = next_fut.take() { h.abort(); }
                                        return Err(e);
                                    }
                                    if i + 1 < sentences.len() {
                                        let pause = vec![0i16; 2880];
                                        context.advance_silence(pause.len());
                                        let _ = self.send_pcm_samples(&pause, generation).await;
                                    }
                                }
                            }
                            continue;
                        }
                    }

                    let mut next_fut: Option<tokio::task::JoinHandle<Result<Vec<i16>, String>>> = {
                        let me = self.clone();
                        let ctx = context.clone();
                        let s0 = sentences[0].clone();
                        let em = emo_owned.clone();
                        Some(tokio::spawn(async move { me.synthesize_one(&ctx, &s0, em.as_deref()).await }))
                    };
                    for i in 0..sentences.len() {
                        if self.closed.load(Ordering::SeqCst) || self.generation.load(Ordering::SeqCst) != generation {
                            if let Some(h) = next_fut.take() { h.abort(); }
                            return Ok(());
                        }
                        let current_fut = next_fut.take().unwrap();
                        let mut samples = match current_fut.await {
                            Ok(Ok(s)) => s,
                            Ok(Err(e)) => return Err(e),
                            Err(_) => return Ok(()),
                        };
                        if (speed - 1.0).abs() > 0.02 {
                            samples = time_stretch_pcm(&samples, speed);
                        }
                        if (mul - 1.0).abs() > 0.02 {
                            for s in &mut samples {
                                *s = ((*s as f32) * mul).clamp(-32767.0, 32767.0) as i16;
                            }
                        }
                        if !recorded_timing.swap(true, Ordering::SeqCst) {
                            self.dialog.set_timings(None, None, Some(t_tts0.elapsed().as_millis() as u64));
                        }
                        if i + 1 < sentences.len() {
                            let me = self.clone();
                            let ctx = context.clone();
                            let s_next = sentences[i + 1].clone();
                            let em = emo_owned.clone();
                            next_fut = Some(tokio::spawn(async move { me.synthesize_one(&ctx, &s_next, em.as_deref()).await }));
                        }
                        context.schedule_emotion(
                            resolve_face_emotion(emo_ref, &sentences[i], whisper),
                            led_color,
                            samples.len(),
                        );
                        if let Err(e) = self.send_pcm_samples_ctx(Some(context), &samples, generation).await {
                            if let Some(h) = next_fut.take() { h.abort(); }
                            return Err(e);
                        }
                        if i + 1 < sentences.len() {
                            // Небольшая естественная пауза между предложениями (120 мс при 24 кГц)
                            let pause = vec![0i16; 2880];
                            context.advance_silence(pause.len());
                            let _ = self.send_pcm_samples(&pause, generation).await;
                        }
                    }
                }
            }
        }
        if add_tail {
            // Мягкий хвост тишины (240 мс при 24 кГц), чтобы ALSA не съедала последний слог
            let tail = vec![0i16; 5760];
            context.advance_silence(tail.len());
            let _ = self.send_pcm_samples(&tail, generation).await;
        }
        Ok(())
    }
}
impl Session for Classic {
    fn handles_commands(&self)->bool{true}
    fn feed(&self,pcm:&[i16]){if !self.closed.load(Ordering::SeqCst){let _=self.frames.try_send(pcm.to_vec());}}
    fn take_audio(&self)->Option<Receiver<Vec<i16>>>{self.audio.lock().unwrap().take()}
    fn rate(&self)->usize{24000}
    fn ready(&self,_:Duration)->Result<(),String>{Ok(())}
    fn say(&self,text:&str)->Result<(),String>{self.say.try_send(text.to_string()).map_err(|e|e.to_string())}
    fn close(&self){crate::speakervol::clear_dialog_baseline();self.closed.store(true,Ordering::SeqCst);self.stop.notify_one();}
    fn dialog(&self)->&Dialog{&self.dialog}
    fn interrupted(&self)->bool{self.interrupted.swap(false,Ordering::SeqCst)}
    fn interrupt_speech(&self){
        self.generation.fetch_add(1,Ordering::SeqCst);
        self.interrupted.store(true,Ordering::SeqCst);
    }
    fn last_failure(&self)->Option<crate::voice_error::VoiceFailure>{crate::sync_util::lock_or_recover(&self.last_failure).clone()}
}
const CAPTURE_PREROLL: usize = 9600; // 600 мс при 16 кГц

struct Capture {
    preroll: Vec<i16>,
    speech: Vec<i16>,
    silence: usize,
    voiced_samples: usize,
    speaking: bool,
    threshold: u16,
    silence_limit: usize,
    noise_avg: f32,
    vad: Box<earshot::Detector>,
    vad_buf: Vec<i16>,
    neural_prob: f32,
    neural_quiet_samples: usize,
}

fn should_barge_in(has_spoken: bool, speaking: bool, voiced_samples: usize, neural_prob: f32) -> bool {
    has_spoken && speaking && voiced_samples >= 6400 && neural_prob >= 0.55
}

impl Capture {
    fn new(threshold: i64, silence_ms: i64) -> Self {
        let th = threshold.clamp(100, 5000) as u16;
        let lim = (silence_ms.clamp(250, 3000) as usize) * 16; // 16 samples per ms at 16 kHz
        Self {
            preroll: Vec::new(),
            speech: Vec::new(),
            silence: 0,
            voiced_samples: 0,
            speaking: false,
            threshold: th,
            silence_limit: lim,
            noise_avg: 35.0,
            vad: earshot::Detector::default_boxed(),
            vad_buf: Vec::with_capacity(earshot::FRAME_SIZE * 2),
            neural_prob: 0.0,
            neural_quiet_samples: 0,
        }
    }

    fn eval_neural(&mut self, pcm: &[i16]) -> f32 {
        self.vad_buf.extend_from_slice(pcm);
        let mut max_p = 0.0f32;
        let mut ran = false;
        while self.vad_buf.len() >= earshot::FRAME_SIZE {
            let p = self.vad.predict(&self.vad_buf[..earshot::FRAME_SIZE]).as_f32();
            max_p = max_p.max(p);
            ran = true;
            self.vad_buf.drain(..earshot::FRAME_SIZE);
        }
        if ran {
            self.neural_prob = max_p;
        } else {
            self.neural_prob *= 0.85;
        }
        self.neural_prob
    }

    fn frame_metrics(pcm: &[i16]) -> (u16, f32, usize) {
        if pcm.is_empty() {
            return (0, 0.0, 0);
        }
        let mut peak = 0u16;
        let mut sum = 0u64;
        for &v in pcm {
            let a = v.unsigned_abs();
            peak = peak.max(a);
            sum += u64::from(a);
        }
        (peak, sum as f32 / pcm.len() as f32, pcm.len())
    }

    fn is_loud(&self, pcm: &[i16]) -> bool {
        let (peak, avg, len) = Self::frame_metrics(pcm);
        if len == 0 {
            return false;
        }
        let onset_peak = (self.threshold as f32 * 0.90).clamp(160.0, 2200.0).max(self.noise_avg * 4.2);
        let onset_avg = (self.noise_avg * 2.4).max((self.threshold as f32 * 0.22).clamp(42.0, 320.0));
        let voiced_cnt = pcm.iter().filter(|v| (v.unsigned_abs() as f32) > onset_avg * 1.4).count();
        (f32::from(peak) > onset_peak && voiced_cnt >= (len / 20).max(2))
            || (avg > onset_avg && voiced_cnt >= (len / 10).max(4))
    }

    fn is_continuing(&self, pcm: &[i16]) -> bool {
        let (peak, avg, len) = Self::frame_metrics(pcm);
        if len == 0 {
            return false;
        }
        let hold_peak = (self.threshold as f32 * 0.55).clamp(110.0, 1400.0).max(self.noise_avg * 2.8);
        let hold_avg = (self.noise_avg * 1.65).max((self.threshold as f32 * 0.14).clamp(28.0, 200.0));
        let voiced_cnt = pcm.iter().filter(|v| (v.unsigned_abs() as f32) > hold_avg * 1.3).count();
        (f32::from(peak) > hold_peak && voiced_cnt >= (len / 25).max(2))
            || (avg > hold_avg && voiced_cnt >= (len / 12).max(3))
    }

    fn is_neural_onset(&self, pcm: &[i16], neural: f32) -> bool {
        if neural >= 0.72 {
            let (peak, avg, len) = Self::frame_metrics(pcm);
            let soft_peak = (self.threshold as f32 * 0.42).clamp(90.0, 1300.0).max(self.noise_avg * 2.5);
            let soft_avg = (self.noise_avg * 1.55).max((self.threshold as f32 * 0.11).clamp(22.0, 210.0));
            len > 0 && (f32::from(peak) > soft_peak || avg > soft_avg)
        } else if neural >= 0.55 {
            let (peak, avg, len) = Self::frame_metrics(pcm);
            let soft_peak = (self.threshold as f32 * 0.65).clamp(130.0, 1600.0).max(self.noise_avg * 3.0);
            let soft_avg = (self.noise_avg * 1.8).max((self.threshold as f32 * 0.16).clamp(32.0, 260.0));
            len > 0 && (f32::from(peak) > soft_peak || avg > soft_avg)
        } else if neural >= 0.18 {
            self.is_loud(pcm)
        } else {
            // Если нейросеть видит не речь (фон/стук), требуем более явный сигнал
            let (peak, avg, len) = Self::frame_metrics(pcm);
            len > 0 && self.is_loud(pcm) && (f32::from(peak) > self.noise_avg * 6.0 || avg > self.noise_avg * 3.5)
        }
    }

    fn is_neural_continuing(&self, pcm: &[i16], neural: f32) -> bool {
        if neural >= 0.45 {
            let (peak, avg, len) = Self::frame_metrics(pcm);
            let hold_peak = (self.threshold as f32 * 0.36).clamp(70.0, 1100.0).max(self.noise_avg * 2.0);
            let hold_avg = (self.noise_avg * 1.35).max((self.threshold as f32 * 0.10).clamp(22.0, 160.0));
            len > 0 && (f32::from(peak) > hold_peak || avg > hold_avg)
        } else if neural >= 0.15 {
            self.is_continuing(pcm)
        } else {
            let (peak, _, len) = Self::frame_metrics(pcm);
            len > 0 && self.is_continuing(pcm) && f32::from(peak) > (self.threshold as f32 * 0.85).max(self.noise_avg * 4.5)
        }
    }

    fn effective_silence_limit(&self) -> usize {
        let base = if self.voiced_samples < 16000 * 12 / 10 {
            (self.silence_limit * 72 / 100).clamp(520 * 16, 780 * 16)
        } else {
            self.silence_limit
        };
        // Короткая чёткая команда (0.12–1.1 с, например «Стоп», «Пауза», «Дальше», «Прыгни») + полная тишина по earshot:
        // закрываем захват за 320 мс вместо 720 мс.
        if (1920..17600).contains(&self.voiced_samples) && self.neural_quiet_samples >= 320 * 16 {
            return 320 * 16;
        }
        // Для обычных фраз с подтверждённой тишиной (>= 440 мс) не тянем лишние 250–380 мс.
        if self.neural_quiet_samples >= 440 * 16 && self.voiced_samples >= 4800 {
            (base * 65 / 100).clamp(440 * 16, 600 * 16)
        } else {
            base
        }
    }

    fn feed(&mut self, pcm: &[i16]) -> Option<Vec<i16>> {
        let neural = self.eval_neural(pcm);
        if !self.speaking {
            let voiced = self.is_neural_onset(pcm, neural);
            if !voiced {
                let (_, avg, len) = Self::frame_metrics(pcm);
                if len > 0 && avg < self.noise_avg * 2.5 + 15.0 {
                    let alpha = if avg < self.noise_avg { 0.08 } else { 0.02 };
                    self.noise_avg = (self.noise_avg + (avg - self.noise_avg) * alpha).clamp(12.0, 260.0);
                }
                self.preroll.extend(pcm);
                if self.preroll.len() > CAPTURE_PREROLL {
                    self.preroll.drain(..self.preroll.len() - CAPTURE_PREROLL);
                }
                return None;
            }
            self.speaking = true;
            self.voiced_samples = 0;
            self.silence = 0;
            self.neural_quiet_samples = 0;
            self.speech = std::mem::take(&mut self.preroll);
        }
        let voiced = self.is_neural_continuing(pcm, neural);
        self.speech.extend(pcm);
        if voiced {
            self.silence = 0;
            self.neural_quiet_samples = 0;
            self.voiced_samples += pcm.len();
        } else {
            self.silence += pcm.len();
            if neural < 0.15 {
                self.neural_quiet_samples += pcm.len();
            } else {
                self.neural_quiet_samples = 0;
            }
        }
        if self.silence >= self.effective_silence_limit() || self.speech.len() >= 16000 * 45 {
            self.speaking = false;
            self.silence = 0;
            self.neural_quiet_samples = 0;
            let voiced_total = self.voiced_samples;
            self.voiced_samples = 0;
            let result = std::mem::take(&mut self.speech);
            // Требуем минимум 80 мс реальных речевых кадров, чтобы единичный щелчок не запускал thinking-chime и STT.
            if result.len() >= 3200 && voiced_total >= 1280 {
                return Some(result);
            }
        }
        None
    }
}

fn effective_tts_voice(p: &Profile) -> &str {
    if !p.tts_voice.is_empty() {
        p.tts_voice.as_str()
    } else if !p.voice.is_empty() {
        p.voice.as_str()
    } else if p.effective_tts_engine() == "openai" {
        "alloy"
    } else {
        ""
    }
}

fn fish_audio_params(context: &Context, voice: &str, model: &str) -> Option<(String, String, String)> {
    let api_key = context.host.plugin_setting_str("fish-audio-tts", "api_key").trim().to_string();
    if api_key.is_empty() {
        return None;
    }
    let ref_id = if !voice.is_empty() && voice != "default" {
        voice.trim().to_string()
    } else {
        context.host.plugin_setting_str("fish-audio-tts", "reference_id").trim().to_string()
    };
    if ref_id.is_empty() {
        return None;
    }
    let m = if !model.trim().is_empty() {
        model.trim().to_string()
    } else {
        let cfg = context.host.plugin_setting_str("fish-audio-tts", "model");
        if cfg.trim().is_empty() { "s2.1-pro".into() } else { cfg.trim().to_string() }
    };
    Some((api_key, ref_id, m))
}

type FishClientCache = Mutex<Option<(Option<(String, String, String)>, reqwest::Client)>>;
static FISH_CLIENT_CACHE: std::sync::LazyLock<FishClientCache> = std::sync::LazyLock::new(Mutex::default);

fn fish_http_client(proxy: Option<&crate::vpn::Proxy>) -> Result<reqwest::Client, String> {
    let tun_key = match proxy.map(|p| p.route("plugins")) {
        Some(crate::vpn::Route::Tunnel(t)) => Some((t.socks, t.user, t.pass)),
        Some(crate::vpn::Route::Blocked(why)) => return Err(why),
        Some(crate::vpn::Route::Direct) | None => None,
    };
    let mut cache = FISH_CLIENT_CACHE.lock().unwrap();
    if let Some((prev_key, client)) = cache.as_ref()
        && *prev_key == tun_key
    {
        return Ok(client.clone());
    }
    let mut builder = reqwest::Client::builder()
        .user_agent(crate::net::user_agent())
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(25))
        .tcp_keepalive(Some(Duration::from_secs(20)))
        .pool_idle_timeout(Some(Duration::from_secs(90)))
        .http2_keep_alive_interval(Some(Duration::from_secs(20)))
        .http2_keep_alive_while_idle(true);
    if let Some((ref socks, ref user, ref pass)) = tun_key {
        let p = reqwest::Proxy::all(format!("socks5h://{socks}"))
            .map_err(|e| e.to_string())?
            .basic_auth(user, pass);
        builder = builder.proxy(p);
    }
    let client = builder.build().map_err(|e| e.to_string())?;
    *cache = Some((tun_key, client.clone()));
    Ok(client)
}

async fn synth_fish_tts_direct(
    proxy: Option<&crate::vpn::Proxy>,
    api_key: &str,
    ref_id: &str,
    model: &str,
    text: &str,
) -> Result<Vec<i16>, String> {
    let client = fish_http_client(proxy)?;
    let payload = json!({
        "text": text,
        "reference_id": ref_id,
        "format": "pcm",
        "sample_rate": 24000,
        "latency": "balanced",
    });
    let resp = client
        .post("https://api.fish.audio/v1/tts")
        .bearer_auth(api_key)
        .header("Content-Type", "application/json")
        .header("model", model)
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("Fish Audio TTS: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Fish Audio TTS HTTP {}", resp.status().as_u16()));
    }
    let bytes = resp.bytes().await.map_err(|e| format!("Fish Audio body: {e}"))?;
    if bytes.is_empty() {
        return Err("Fish Audio вернул пустое аудио".into());
    }
    let even = bytes.len() & !1;
    Ok(bytes[..even].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect())
}

struct WsSttHandle {
    tx: mpsc::Sender<Vec<i16>>,
    rx: tokio::sync::oneshot::Receiver<Result<String, String>>,
}

fn spawn_ws_stt(context: &Context, initial_pcm: &[i16]) -> WsSttHandle {
    let (tx, mut pcm_rx) = mpsc::channel::<Vec<i16>>(256);
    let (res_tx, res_rx) = tokio::sync::oneshot::channel();
    let bilingual_tutor = context.tools.modes.as_ref().is_some_and(|m| {
        matches!(m.current(), crate::modes::SpecialMode::Tutor { bilingual: true, .. })
    });
    let stt_lang = if bilingual_tutor {
        "ru".to_string()
    } else if context.settings.language.trim().is_empty() || context.settings.language.trim() == "auto" {
        "ru".to_string()
    } else {
        context.settings.language.trim().to_string()
    };
    let stt_mdl = if bilingual_tutor {
        "whisper".to_string()
    } else if context.profile.stt_model.trim().is_empty() {
        "gigaam-v3".to_string()
    } else {
        context.profile.stt_model.trim().to_string()
    };
    let base = crate::tools::local_voice_url(&context.host);
    let ws_base = if let Some(rest) = base.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        format!("ws://{base}")
    };
    let url = format!("{}/ws/stt?model={stt_mdl}&lang={stt_lang}&rate=16000", ws_base.trim_end_matches('/'));
    let init = initial_pcm.to_vec();

    tokio::spawn(async move {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;

        let res = async {
            let (mut ws, _) = tokio::time::timeout(
                Duration::from_millis(1200),
                tokio_tungstenite::connect_async(&url),
            )
            .await
            .map_err(|_| "ws stt connect timeout".to_string())?
            .map_err(|e| format!("ws stt connect: {e}"))?;

            let to_bytes = |pcm: &[i16]| -> Vec<u8> {
                let mut b = Vec::with_capacity(pcm.len() * 2);
                for &s in pcm {
                    b.extend_from_slice(&s.to_le_bytes());
                }
                b
            };
            if !init.is_empty() {
                ws.send(Message::Binary(to_bytes(&init).into()))
                    .await
                    .map_err(|e| format!("ws stt send init: {e}"))?;
            }
            while let Some(chunk) = pcm_rx.recv().await {
                if !chunk.is_empty() {
                    ws.send(Message::Binary(to_bytes(&chunk).into()))
                        .await
                        .map_err(|e| format!("ws stt send: {e}"))?;
                }
            }
            ws.send(Message::Text("end".into()))
                .await
                .map_err(|e| format!("ws stt end: {e}"))?;
            while let Some(msg) = tokio::time::timeout(Duration::from_secs(6), ws.next())
                .await
                .map_err(|_| "ws stt reply timeout".to_string())?
            {
                match msg.map_err(|e| format!("ws stt recv: {e}"))? {
                    Message::Text(txt) => {
                        let v: serde_json::Value =
                            serde_json::from_str(txt.as_str()).map_err(|e| format!("ws stt json: {e}"))?;
                        if v["ok"].as_bool() == Some(false) {
                            return Err(v["error"].as_str().unwrap_or("ws stt error").to_string());
                        }
                        if let Some(t) = v["text"].as_str() {
                            return Ok(t.trim().to_string());
                        }
                    }
                    Message::Close(_) => break,
                    _ => {}
                }
            }
            Err("ws stt closed without transcript".into())
        }
        .await;
        let _ = res_tx.send(res);
    });

    WsSttHandle { tx, rx: res_rx }
}

async fn synth_local_qwen_direct(
    host: &Host,
    voice: &str,
    emotion: Option<&str>,
    text: &str,
) -> Result<Vec<i16>, String> {
    let srv = crate::tools::local_voice_url(host);
    let mut payload = json!({
        "text": text,
        "sample_rate": 24000,
    });
    if !voice.trim().is_empty() && voice != "default" {
        payload["voice"] = json!(voice.trim());
    }
    if let Some(emo) = emotion.filter(|e| !e.trim().is_empty()) {
        payload["emotion"] = json!(emo.trim());
    }
    let resp = crate::net::direct()
        .post(format!("{srv}/speak"))
        .json(&payload)
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .map_err(|e| format!("Local Qwen TTS: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Local Qwen TTS HTTP {}", resp.status().as_u16()));
    }
    let src_rate = resp
        .headers()
        .get("x-sample-rate")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|&r| matches!(r, 16000 | 24000 | 48000))
        .unwrap_or(24000);
    let bytes = resp.bytes().await.map_err(|e| format!("Local Qwen body: {e}"))?;
    if bytes.is_empty() {
        return Err("Local Qwen вернул пустое аудио".into());
    }
    let even = bytes.len() & !1;
    let samples: Vec<i16> = bytes[..even].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
    Ok(resample_pcm(&samples, src_rate, 24000))
}

async fn stt_local_whisper(host: &Host, wav_bytes: &[u8], lang: &str, model: &str) -> Result<String, String> {
    let lang_clean = if lang.trim().is_empty() || lang.trim() == "auto" { "ru" } else { lang.trim() };
    let boundary = format!("jarvis-stt-{}", crate::settings::rand_hex(8));
    let mp_body = crate::web::talk::build_audio_multipart(&boundary, "speech.wav", "audio/wav", lang_clean, wav_bytes);
    let m = model.trim();
    let url = if m.is_empty() {
        format!("{}/stt", crate::tools::local_voice_url(host))
    } else {
        format!("{}/stt?model={}", crate::tools::local_voice_url(host), m)
    };
    let resp = crate::net::direct()
        .post(&url)
        .header("Content-Type", format!("multipart/form-data; boundary={boundary}"))
        .body(mp_body)
        .timeout(Duration::from_secs(12))
        .send()
        .await
        .map_err(|e| format!("Local Whisper STT: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Local Whisper STT HTTP {}", resp.status().as_u16()));
    }
    let val: serde_json::Value = resp.json().await.map_err(|e| format!("Local Whisper JSON: {e}"))?;
    Ok(val["text"].as_str().unwrap_or("").trim().to_string())
}

fn is_bare_wake_phrase(text: &str, phrase: &str, profile_name: &str) -> bool {
    let norm = crate::fastcmd::norm_text(text);
    if norm.is_empty() {
        return false;
    }
    let mut words: Vec<&str> = norm.split_whitespace().collect();
    if words.len() > 3 {
        return false;
    }
    if words.len() >= 2 && matches!(words[0], "эй" | "слушай" | "ну" | "так") {
        words.remove(0);
    }
    if words.is_empty() {
        return false;
    }
    let joined = words.join(" ");
    let phrase_norm = crate::fastcmd::norm_text(phrase);
    let name_norm = crate::fastcmd::norm_text(profile_name);
    if (!phrase_norm.is_empty() && joined == phrase_norm)
        || (!name_norm.is_empty() && joined == name_norm)
        || (words.len() == 1 && crate::fastcmd::is_clipped_wake_word(words[0], phrase, profile_name))
    {
        return true;
    }
    matches!(
        joined.as_str(),
        "джарвис" | "jarvis" | "аянами" | "рюк" | "джарис" | "чарвис" | "жарвис" | "дервис" | "ярвис"
    )
}

fn is_intro_filler(text: &str) -> bool {
    let norm = crate::fastcmd::norm_text(text);
    let words: Vec<&str> = norm.split_whitespace().collect();
    if words.is_empty() || words.len() > 3 {
        return false;
    }
    matches!(
        words.join(" ").as_str(),
        "так"
            | "ну"
            | "вот"
            | "слушай"
            | "эм"
            | "ээ"
            | "эээ"
            | "аа"
            | "ааа"
            | "мм"
            | "ммм"
            | "короче"
            | "знаешь"
            | "кстати"
            | "подожди"
            | "секунду"
            | "минутку"
            | "так ну"
            | "ну вот"
            | "так вот"
            | "слушай а"
            | "знаешь что"
            | "подожди секунду"
            | "ну короче"
            | "так короче"
            | "слушай ну"
            | "так ну вот"
            | "ну вот смотри"
            | "слушай ну вот"
    )
}

pub(crate) fn fast_weather_query(text: &str) -> Option<String> {
    let n = crate::fastcmd::norm_text(text);
    let bare = crate::fastcmd::strip_lead(&n);
    let bare = bare.strip_prefix("пожалуйста ").unwrap_or(&bare);
    let bare = bare.strip_suffix(" пожалуйста").unwrap_or(bare);
    let words: Vec<&str> = bare.split_whitespace().collect();
    if words.is_empty() || words.len() > 7 {
        return None;
    }
    if !(bare.contains("погод") || bare.contains("градус") || bare.contains("температур")) {
        return None;
    }
    for bad in [
        "завтра", "послезавтра", "выходн", "недел", "месяц", "прогноз", "будет",
        "понедельник", "вторник", "сред", "четверг", "пятниц", "суббот", "воскресен",
        "одевать", "надеть", "зонт", "дома", "комнат", "спальн", "кухн",
        "процессор", "видеокарт", "воды", "тела",
    ] {
        if bare.contains(bad) {
            return None;
        }
    }
    if let Some((_, tail)) = bare.split_once(" в ") {
        let city_words: Vec<&str> = tail
            .split_whitespace()
            .filter(|w| !matches!(*w, "сейчас" | "сегодня" | "городе" | "этом" | "этой" | "моем"))
            .collect();
        if !city_words.is_empty() && city_words.len() <= 2 {
            return Some(city_words.join(" "));
        }
    }
    Some(String::new())
}

pub(crate) fn clean_weather_for_tts(raw: &str) -> String {
    raw.replace(['↘', '↗', '→', '←', '↑', '↓', '↖', '↙'], "")
        .replace("km/h", "км/ч")
        .replace("m/s", "м/с")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
/// Звуковой отклик «услышал, думаю» по выбранной теме (24 кГц PCM16).
pub fn thinking_chime_for(theme: &str) -> Vec<i16> {
    let rate = 24000.0_f32;
    match theme {
        "scifi" => {
            // Футуристичный двухнотный гармонический аккорд в духе Джарвиса (~160 мс)
            let total = (rate * 0.16) as usize;
            let mut out = Vec::with_capacity(total);
            for i in 0..total {
                let t = i as f32 / rate;
                let p = i as f32 / total as f32;
                let env = (std::f32::consts::PI * p).sin().powf(0.8);
                let f1 = if p < 0.45 { 587.33 } else { 880.0 };
                let f2 = if p < 0.45 { 880.0 } else { 1174.66 };
                let s = ((2.0 * std::f32::consts::PI * f1 * t).sin() * 0.65
                    + (2.0 * std::f32::consts::PI * f2 * t).sin() * 0.35)
                    * env
                    * 2600.0;
                out.push(s as i16);
            }
            out
        }
        "retro" => {
            // Короткий 8-битный чиптюн-блип (~100 мс)
            let total = (rate * 0.10) as usize;
            let mut out = Vec::with_capacity(total);
            for i in 0..total {
                let t = i as f32 / rate;
                let p = i as f32 / total as f32;
                let freq = if p < 0.5 { 784.0 } else { 1046.5 };
                let sq = if (2.0 * std::f32::consts::PI * freq * t).sin() >= 0.0 { 1.0 } else { -1.0 };
                let env = (1.0 - p).max(0.0);
                out.push((sq * env * 1400.0) as i16);
            }
            out
        }
        "minimal" => {
            // Едва слышный мягкий акустический клик (~45 мс)
            let total = (rate * 0.045) as usize;
            let mut out = Vec::with_capacity(total);
            for i in 0..total {
                let t = i as f32 / rate;
                let p = i as f32 / total as f32;
                let env = (std::f32::consts::PI * p).sin() * (1.0 - p);
                let s = (2.0 * std::f32::consts::PI * 950.0 * t).sin() * env * 1800.0;
                out.push(s as i16);
            }
            out
        }
        _ => {
            // "soft" — тёплый плавный тон (~110 мс)
            let total = (rate * 0.11) as usize;
            let mut out = Vec::with_capacity(total);
            for i in 0..total {
                let t = i as f32 / rate;
                let env = (std::f32::consts::PI * i as f32 / total as f32).sin();
                let freq = 620.0 + 140.0 * (i as f32 / total as f32);
                let s = (2.0 * std::f32::consts::PI * freq * t).sin() * env * 2400.0;
                out.push(s as i16);
            }
            out
        }
    }
}

/// Изменение темпа речи без искажения высоты голоса (Overlap-Add с окном Хэннинга, 24 кГц).
fn time_stretch_pcm(samples: &[i16], speed: f64) -> Vec<i16> {
    let win = 600usize; // 25 мс при 24 кГц
    if samples.len() < win * 2 {
        return samples.to_vec();
    }
    let hop_out = win / 2;
    let hop_in = ((hop_out as f64) * speed).round().max(1.0) as usize;
    let frames = (samples.len().saturating_sub(win)) / hop_in + 1;
    let out_len = (frames.saturating_sub(1)) * hop_out + win;
    let mut acc = vec![0.0_f32; out_len];
    let mut norm = vec![0.0_f32; out_len];
    let window: Vec<f32> = (0..win)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / win as f32).cos())
        .collect();

    for f in 0..frames {
        let in_pos = f * hop_in;
        let out_pos = f * hop_out;
        if in_pos + win > samples.len() || out_pos + win > out_len {
            break;
        }
        for i in 0..win {
            let w = window[i];
            acc[out_pos + i] += samples[in_pos + i] as f32 * w;
            norm[out_pos + i] += w;
        }
    }
    acc.iter()
        .zip(norm.iter())
        .map(|(&v, &n)| {
            let s = if n > 1e-4 { v / n } else { v };
            s.clamp(-32767.0, 32767.0) as i16
        })
        .collect()
}
/// Проверяет, похожа ли строка на домен или URL (например `ghibli.jp`, `ru.wikipedia.org`, `https://...`).
fn looks_like_domain_or_url(s: &str) -> bool {
    let t = s.trim();
    if t.is_empty() || t.chars().any(char::is_whitespace) {
        return false;
    }
    let low = t.to_ascii_lowercase();
    if low.starts_with("http://") || low.starts_with("https://") || low.starts_with("www.") {
        return true;
    }
    let host = t.split(['/', '?', '#']).next().unwrap_or(t);
    if !host.contains('.') {
        return false;
    }
    let parts: Vec<&str> = host.split('.').collect();
    if parts.len() < 2 || parts.iter().any(|p| p.is_empty()) {
        return false;
    }
    let tld = parts.last().copied().unwrap_or("");
    let tld_low = tld.to_lowercase();
    let valid_cyrillic_tld = matches!(tld_low.as_str(), "рф" | "бел" | "укр" | "сайт" | "онлайн");
    if host.is_ascii() {
        let valid_tld = (2..=10).contains(&tld.len()) && tld.bytes().all(|b| b.is_ascii_alphabetic());
        let valid_labels = parts.iter().all(|p| {
            p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        });
        let has_lower = host.bytes().any(|b| b.is_ascii_lowercase());
        valid_tld && valid_labels && has_lower
    } else {
        valid_cyrillic_tld
            && parts.iter().all(|p| p.chars().all(|c| c.is_alphanumeric() || c == '-'))
    }
}

/// Проверяет, состоит ли содержимое `(...)` исключительно из ссылок-источников (например `([ghibli.jp](https://...))`).
fn is_citation_group(inner: &str) -> bool {
    let mut found_link = false;
    let mut i = 0;
    let bytes = inner.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'[' {
            if let Some(close_b) = inner[i + 1..].find(']') {
                let mid = i + 1 + close_b;
                if bytes.get(mid + 1) == Some(&b'(') {
                    if let Some(close_p) = inner[mid + 2..].find(')') {
                        let url = inner[mid + 2..mid + 2 + close_p].trim();
                        if url.starts_with("http://") || url.starts_with("https://") {
                            found_link = true;
                            i = mid + 2 + close_p + 1;
                            continue;
                        }
                    }
                }
            }
        }
        if inner[i..].starts_with("http://") || inner[i..].starts_with("https://") {
            found_link = true;
            while i < bytes.len() && !inner[i..].chars().next().unwrap().is_whitespace() && bytes[i] != b',' && bytes[i] != b';' {
                i += inner[i..].chars().next().unwrap().len_utf8();
            }
            continue;
        }
        let ch = inner[i..].chars().next().unwrap();
        if matches!(ch, ' ' | '\t' | '\n' | '\r' | ',' | ';' | '/' | '|' | '•' | '·' | '-' | '–' | '—') {
            i += ch.len_utf8();
            continue;
        }
        return false;
    }
    found_link
}

/// Удаляет веб-цитаты OpenAI/Grok вроде `([ghibli.jp](https://...))`, `[[1]](https://...)` и маркеры `【4:0†source】`,
/// чтобы они не портили чат и не зачитывались вслух.
pub(crate) fn strip_web_citations(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // Маркеры цитирования OpenAI вида 【4:0†source】
        if input[i..].starts_with('【') {
            if let Some(end_off) = input[i..].find('】') {
                let after = i + end_off + '】'.len_utf8();
                let next_ch = input[after..].chars().next();
                if out.ends_with(' ') && next_ch.is_none_or(|c| c.is_whitespace() || matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | '…' | ')' | '»')) {
                    out.pop();
                }
                i = after;
                continue;
            }
        }
        // Группы ссылок-источников в скобках: ([ghibli.jp](https://...)) или ([a.ru](https://...), [b.ru](https://...))
        if bytes[i] == b'(' {
            let mut depth = 0usize;
            let mut j = i;
            let mut matched_close: Option<usize> = None;
            while j < bytes.len() {
                if bytes[j] == b'(' {
                    depth += 1;
                    j += 1;
                } else if bytes[j] == b')' {
                    depth -= 1;
                    if depth == 0 {
                        matched_close = Some(j);
                        break;
                    }
                    j += 1;
                } else {
                    j += input[j..].chars().next().unwrap().len_utf8();
                }
            }
            if let Some(close_idx) = matched_close {
                let inner = &input[i + 1..close_idx];
                if is_citation_group(inner) {
                    let after = close_idx + 1;
                    let next_ch = input[after..].chars().next();
                    if out.ends_with(' ') && next_ch.is_none_or(|c| c.is_whitespace() || matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | '…' | ')' | '»')) {
                        out.pop();
                    }
                    i = after;
                    continue;
                }
            }
        }
        // Двойные сноски Grok вида [[1]](https://...) или [[источник]](https://...)
        if input[i..].starts_with("[[") {
            if let Some(close_bb) = input[i + 2..].find("]]") {
                let mid = i + 2 + close_bb;
                if bytes.get(mid + 2) == Some(&b'(') {
                    if let Some(close_p) = input[mid + 3..].find(')') {
                        let url = input[mid + 3..mid + 3 + close_p].trim();
                        if url.starts_with("http://") || url.starts_with("https://") {
                            let after = mid + 3 + close_p + 1;
                            let next_ch = input[after..].chars().next();
                            if out.ends_with(' ')
                                && next_ch.is_none_or(|c| c.is_whitespace() || matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | '…' | ')' | '»' | '['))
                            {
                                out.pop();
                            }
                            i = after;
                            continue;
                        }
                    }
                }
            }
        }
        // Markdown-ссылки [label](http...) без внешних скобок
        if bytes[i] == b'[' {
            if let Some(close_b) = input[i + 1..].find(']') {
                let mid = i + 1 + close_b;
                if bytes.get(mid + 1) == Some(&b'(') {
                    if let Some(close_p) = input[mid + 2..].find(')') {
                        let label = &input[i + 1..mid];
                        let url = input[mid + 2..mid + 2 + close_p].trim();
                        if url.starts_with("http://") || url.starts_with("https://") {
                            let after = mid + 2 + close_p + 1;
                            let is_num_ref = !label.trim().is_empty()
                                && label.trim().chars().all(|c| c.is_ascii_digit() || matches!(c, ',' | ' ' | '-'));
                            if looks_like_domain_or_url(label) || is_num_ref {
                                let next_ch = input[after..].chars().next();
                                if out.ends_with(' ') && next_ch.is_none_or(|c| c.is_whitespace() || matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | '…' | ')' | '»')) {
                                    out.pop();
                                }
                            } else {
                                // Обычную текстовую ссылку оставляем целиком, чтобы (url) не съелось отдельно
                                out.push_str(&input[i..after]);
                            }
                            i = after;
                            continue;
                        }
                    }
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out.trim().to_string()
}

/// Есть ли в фрагменте реальный произносимый текст или SFX/сцена (а не только цитата/пунктуация).
fn has_speakable_chunk(chunk: &str) -> bool {
    for seg in crate::sfx::parse_segments(chunk) {
        match seg {
            crate::sfx::Segment::Scene(_) | crate::sfx::Segment::Sfx(_) | crate::sfx::Segment::AvatarAction(_) | crate::sfx::Segment::LedColor(_) => return true,
            crate::sfx::Segment::Speech { text, .. } => {
                if clean_for_tts(&text).chars().any(char::is_alphanumeric) {
                    return true;
                }
            }
        }
    }
    false
}

/// Очистка ответа от Markdown, ссылок, цитат, кода и эмодзи перед отправкой в TTS.
fn clean_for_tts(input: &str) -> String {
    // 0. Убираем веб-цитаты OpenAI ([ghibli.jp](https://...)) и маркеры 【...】
    let cited = strip_web_citations(input);

    // 1. Убираем fenced code blocks ```...```
    let mut no_code = String::with_capacity(cited.len());
    let mut rest = cited.as_str();
    while let Some(start) = rest.find("```") {
        no_code.push_str(&rest[..start]);
        let after = &rest[start + 3..];
        if let Some(end) = after.find("```") {
            rest = &after[end + 3..];
        } else {
            rest = "";
            break;
        }
    }
    no_code.push_str(rest);

    // 2. Превращаем markdown-ссылки [текст](url) -> текст (а доменные ссылки вроде [ghibli.jp](...) удаляем)
    let mut no_links = String::with_capacity(no_code.len());
    let bytes = no_code.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'[' {
            if let Some(close_b) = no_code[i + 1..].find(']') {
                let mid = i + 1 + close_b;
                if no_code.as_bytes().get(mid + 1) == Some(&b'(') {
                    if let Some(close_p) = no_code[mid + 2..].find(')') {
                        let label = no_code[i + 1..mid].trim();
                        if !label.is_empty() && !looks_like_domain_or_url(label) {
                            no_links.push_str(label);
                        }
                        i = mid + 2 + close_p + 1;
                        continue;
                    }
                }
            }
        }
        let ch = no_code[i..].chars().next().unwrap();
        no_links.push(ch);
        i += ch.len_utf8();
    }

    // 3. Убираем голые URL/домены и markdown-разметку по строкам
    let mut lines_out = Vec::new();
    for raw_line in no_links.lines() {
        let mut line = raw_line.trim();
        // Убираем заголовки ### и маркеры списков (- , * , • )
        line = line.trim_start_matches('#').trim_start();
        if let Some(stripped) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")).or_else(|| line.strip_prefix("• ")) {
            line = stripped.trim_start();
        }
        let mut words = Vec::new();
        for w in line.split_whitespace() {
            let wl = w.trim_matches(|c: char| matches!(c, '(' | ')' | '<' | '>' | '[' | ']' | '"' | '\'' | ',' | '.' | ';' | ':'));
            if wl.is_empty() && w.chars().all(|c| matches!(c, '(' | ')' | '[' | ']')) {
                continue;
            }
            if looks_like_domain_or_url(wl) {
                continue;
            }
            words.push(w);
        }
        let joined = words.join(" ");
        if !joined.is_empty() {
            lines_out.push(joined);
        }
    }
    let joined = lines_out.join("\n").replace("()", "");

    // 4. Убираем символы форматирования и эмодзи/пиктограммы
    let mut out = String::with_capacity(joined.len());
    let mut prev_space = false;
    for ch in joined.chars() {
        if matches!(ch, '*' | '_' | '`' | '~' | '|') {
            continue;
        }
        let cp = ch as u32;
        let is_emoji = (0x1F300..=0x1FAFF).contains(&cp)
            || (0x2600..=0x27BF).contains(&cp)
            || (0xFE00..=0xFE0F).contains(&cp)
            || cp == 0x200D
            || cp == 0x20E3;
        if is_emoji {
            continue;
        }
        if ch == ' ' || ch == '\t' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    let trimmed = out.trim().to_string();
    if !trimmed.chars().any(char::is_alphanumeric) {
        String::new()
    } else {
        trimmed
    }
}

use crate::tts::{tts_cache_get, tts_cache_key, tts_cache_put};

enum StreamAudioOp {
    Scene(String),
    Pcm {
        samples: Vec<i16>,
        led_color: Option<&'static str>,
        emotion: crate::led::FaceEmotion,
    },
}

fn resolve_face_emotion(emo_tag: Option<&str>, sentence: &str, whisper: bool) -> crate::led::FaceEmotion {
    if whisper {
        return crate::led::FaceEmotion::Whisper;
    }
    emo_tag
        .and_then(crate::led::FaceEmotion::from_tag)
        .unwrap_or_else(|| crate::led::FaceEmotion::infer(sentence, false))
}

pub(crate) fn is_poisoned_history_answer(a: &str) -> bool {
    let low = a.to_lowercase();
    low.contains("в колонке")
        || low.contains("корпусе колонки")
        || low.contains("застрял в колонке")
        || low.contains("[play_music:")
        || low.contains("[music_control:")
}

/// Возвращает true для коротких приветствий, благодарностей и прямых запросов мимики/эмоций,
/// чтобы не перегружать облачный LLM списком из 22 JSON-инструментов и отвечать быстрее.
fn is_pure_social_or_face_turn(command: &str) -> bool {
    let trimmed = command.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 55 {
        return false;
    }
    let low = trimmed.to_lowercase().replace('ё', "е");
    const ACTION_KEYWORDS: &[&str] = &[
        "включи", "выключи", "поставь", "найди", "сколько", "погод", "таймер", "будильник",
        "громк", "тише", "музык", "песн", "заметк", "список", "экран", "телеграм", "напомни",
        "запомни", "сценари", "режим", "игр", "книг", "новост", "курс", "доллар",
        "запусти", "открой", "закрой", "удали", "убери", "отмени", "измени", "обнови",
        "сохрани", "запиши", "прочитай", "почитай", "подкаст", "урок", "блиц", "диджей",
        "вайб", "переключ", "позови", "останови", "стоп", "фокус", "помодоро", "брифинг",
        "сводк", "спор", "поспорь", "камин", "дожд", "океан", "радио", "шум", "поищи",
        "погугл", "отправь", "скинь", "пришли", "вспомни", "забудь", "глав", "цитат",
        "лайк", "трек", "следующ", "предыдущ", "пауз", "продолж",
    ];
    if ACTION_KEYWORDS.iter().any(|k| low.contains(k)) {
        return false;
    }
    const SOCIAL_OR_FACE: &[&str] = &[
        "привет", "здравствуй", "доброе утро", "добрый вечер", "добрый день", "как дела",
        "как ты", "что делаешь", "спасибо", "благодарю", "молодец", "умница", "улыбн",
        "улыба", "подмиг", "хмур", "нахмур", "эмоци", "глазк", "бров", "удив", "злиш",
        "покажи эмоц", "какие эмоц", "покажи удивлен", "покажи груст", "покажи злост",
        "сострой рожиц", "сострой глазк", "у тебя есть лицо", "кто ты",
    ];
    SOCIAL_OR_FACE.iter().any(|k| low.contains(k))
}

/// Возвращает true для одиночных команд на движение/жест 3D-аватара без каких-либо команд
/// колонке, музыке, таймерам или поиску — чтобы не грузить LLM 22 схемами инструментов и отвечать быстрее.
pub(crate) fn is_pure_avatar_gesture_turn(command: &str) -> bool {
    let trimmed = command.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 80 {
        return false;
    }
    if crate::tools::detect_avatar_action_from_user(trimmed).is_none() {
        return false;
    }
    let low = trimmed.to_lowercase().replace('ё', "е");
    const NON_GESTURE_KEYWORDS: &[&str] = &[
        "включи", "выключи", "поставь", "найди", "сколько", "погод", "таймер", "будильник",
        "громк", "тише", "музык", "песн", "заметк", "список", "экран", "телеграм", "напомни",
        "запомни", "сценари", "режим", "игр", "книг", "новост", "курс", "доллар",
        "запусти", "открой", "закрой", "удали", "убери", "отмени", "измени", "обнови",
        "сохрани", "запиши", "прочитай", "почитай", "подкаст", "урок", "блиц", "диджей",
        "вайб", "переключ", "позови", "останови", "стоп", "фокус", "помодоро", "брифинг",
        "сводк", "спор", "поспорь", "камин", "дожд", "океан", "радио", "шум", "поищи",
        "погугл", "отправь", "скинь", "пришли", "вспомни", "забудь", "глав", "цитат",
        "лайк", "трек", "плейлист", "следующ", "предыдущ", "пауз", "продолж", "свет", "ламп",
        "пылесос", "кондиц", "плюс", "заодно",
    ];
    !NON_GESTURE_KEYWORDS.iter().any(|k| low.contains(k))
}

struct StreamChunkOutcome {
    ops: Vec<StreamAudioOp>,
    streamed_any: bool,
}

/// Вырезает из потокового буфера первое законченное предложение или (для самого первого фрагмента)
/// первую естественную фразу, чтобы TTS начал говорить максимально быстро.
fn pop_ready_sentence(buf: &mut String, is_first: bool) -> Option<String> {
    let min_sentence = if is_first { 5 } else { 24 };
    let min_clause = if is_first { 18 } else { 160 };
    let mut chars = buf.char_indices().peekable();
    let mut char_count = 0usize;
    let mut cut_at: Option<usize> = None;
    while let Some((idx, c)) = chars.next() {
        char_count += 1;
        let next_ws = chars.peek().is_some_and(|&(_, n)| n.is_whitespace());
        if matches!(c, '.' | '!' | '?' | '…' | '\n') && next_ws && char_count >= min_sentence {
            let end = idx + c.len_utf8();
            let prefix = buf[..end].trim();
            let is_abbrev = c == '.' && (
                prefix.ends_with(" т.д.")
                    || prefix.ends_with(" т.п.")
                    || prefix.ends_with(" др.")
                    || prefix.ends_with(" ул.")
                    || prefix.ends_with(" г.")
            );
            // Не обрываем незакрытый тег [emotion]/[sfx:...] и незакрытую скобку (цитату/ссылку)
            let open_br = prefix.matches('[').count();
            let close_br = prefix.matches(']').count();
            let open_par = prefix.matches('(').count();
            let close_par = prefix.matches(')').count();
            if !is_abbrev && open_br == close_br && open_par == close_par {
                cut_at = Some(end);
                break;
            }
        }
        if char_count >= min_clause && matches!(c, ',' | ';' | '—' | ':') && next_ws {
            let end = idx + c.len_utf8();
            let prefix = buf[..end].trim();
            if prefix.matches('[').count() == prefix.matches(']').count()
                && prefix.matches('(').count() == prefix.matches(')').count()
            {
                cut_at = Some(end);
                break;
            }
        }
    }
    let end = cut_at?;
    let head = buf[..end].trim().to_string();
    let rest = buf[end..].trim_start().to_string();
    *buf = rest;
    if head.is_empty() { None } else { Some(head) }
}

fn split_sentences(text: &str) -> Vec<String> {
    let mut raw = Vec::new();
    let mut cur = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        cur.push(c);
        let is_end = matches!(c, '.' | '!' | '?' | '…' | '\n');
        let next_sep = chars.peek().is_none_or(|n| n.is_whitespace());
        if is_end && next_sep {
            let trimmed = cur.trim();
            // Не разрываем на частых сокращениях вроде «т.д.», «г.», «ул.»
            let is_abbrev = c == '.' && (
                trimmed.ends_with(" т.д.")
                    || trimmed.ends_with(" т.п.")
                    || trimmed.ends_with(" др.")
                    || trimmed.ends_with(" ул.")
                    || trimmed.ends_with(" г.")
            );
            if !is_abbrev && !trimmed.is_empty() {
                raw.push(trimmed.to_string());
                cur.clear();
            }
        }
    }
    let tail = cur.trim().to_string();
    if !tail.is_empty() {
        raw.push(tail);
    }
    // Аккуратно делим сверхдлинные предложения (> 260 симв.) по запятой/точке с запятой, чтобы TTS не задыхался
    let mut sized: Vec<String> = Vec::new();
    for s in raw {
        if s.chars().count() <= 260 {
            sized.push(s);
            continue;
        }
        let mut rest = s.as_str();
        while rest.chars().count() > 260 {
            let cut_byte = rest
                .char_indices()
                .take(260)
                .filter(|&(_, ch)| matches!(ch, ';' | ',' | '—' | ':'))
                .map(|(idx, ch)| idx + ch.len_utf8())
                .last()
                .filter(|&b| b > 80)
                .or_else(|| {
                    rest.char_indices()
                        .take(260)
                        .filter(|&(_, ch)| ch.is_whitespace())
                        .map(|(idx, _)| idx)
                        .last()
                })
                .unwrap_or_else(|| rest.char_indices().nth(260).map(|(i, _)| i).unwrap_or(rest.len()));
            let part = rest[..cut_byte].trim();
            if !part.is_empty() {
                sized.push(part.to_string());
            }
            rest = rest[cut_byte..].trim();
        }
        if !rest.is_empty() {
            sized.push(rest.to_string());
        }
    }
    // Merge very short fragments (< 35 chars) both forward and backward so short tails like «Спокойной ночи.» aren't isolated
    let mut out: Vec<String> = Vec::new();
    for s in sized {
        if let Some(last) = out.last_mut() {
            let last_len = last.chars().count();
            let s_len = s.chars().count();
            if last_len < 35 || (s_len < 35 && last_len + 1 + s_len <= 240) {
                last.push(' ');
                last.push_str(&s);
                continue;
            }
        }
        out.push(s);
    }
    out
}
fn resample_pcm(samples:&[i16],from_rate:usize,to_rate:usize)->Vec<i16>{
    jarvis_dsp::audio::resample_pcm_fir(samples, from_rate, to_rate)
}
fn wav(pcm:&[i16])->Vec<u8>{
    let size=(pcm.len()*2) as u32;let mut out=Vec::with_capacity(size as usize+44);out.extend(b"RIFF");out.extend((size+36).to_le_bytes());out.extend(b"WAVEfmt ");out.extend(16u32.to_le_bytes());out.extend(1u16.to_le_bytes());out.extend(1u16.to_le_bytes());out.extend(16000u32.to_le_bytes());out.extend(32000u32.to_le_bytes());out.extend(2u16.to_le_bytes());out.extend(16u16.to_le_bytes());out.extend(b"data");out.extend(size.to_le_bytes());out.extend(pcm.iter().flat_map(|p|p.to_le_bytes()));out
}
#[cfg(test)]mod tests{use super::*;#[test]fn speech_capture_is_bounded_and_wav_has_real_lengths(){let mut capture=Capture::new(600,700);for _ in 0..30{assert!(capture.feed(&[0;1600]).is_none());}assert_eq!(capture.preroll.len(),CAPTURE_PREROLL);assert!(capture.feed(&[2000;3200]).is_none());let data=capture.feed(&[0;11200]).unwrap();assert!(!capture.speaking);let encoded=wav(&data);assert_eq!(&encoded[..4],b"RIFF");assert_eq!(encoded.len(),44+data.len()*2);}
    #[test]
    fn adaptive_capture_detects_quiet_speech_and_ignores_single_spike() {
        let mut capture = Capture::new(380, 850);
        let quiet_room: Vec<i16> = (0..320).map(|i| if i % 2 == 0 { 20 } else { -20 }).collect();
        for _ in 0..40 {
            assert!(capture.feed(&quiet_room).is_none());
        }
        let mut spike = quiet_room.clone();
        spike[40] = 4500;
        assert!(!capture.is_loud(&spike));
        let soft_voice: Vec<i16> = (0..320)
            .map(|i| ((i as f32 * std::f32::consts::TAU * 190.0 / 16000.0).sin() * 210.0) as i16)
            .collect();
        assert!(capture.is_loud(&soft_voice));
        assert!(capture.feed(&soft_voice).is_none());
        assert!(capture.speaking);
    }

    #[test]
    fn neural_onset_accepts_quiet_speech_and_rejects_room_noise() {
        let capture = Capture::new(380, 1000);
        let quiet_speech: Vec<i16> = (0..320)
            .map(|i| ((i as f32 * std::f32::consts::TAU * 190.0 / 16000.0).sin() * 165.0) as i16)
            .collect();
        let room_noise: Vec<i16> = (0..320).map(|i| if i % 2 == 0 { 25 } else { -25 }).collect();
        assert!(capture.is_neural_onset(&quiet_speech, 0.85));
        assert!(!capture.is_neural_onset(&room_noise, 0.85));
    }
    #[test]
    fn capture_rejects_short_click_and_keeps_comfortable_pause_window() {
        let mut capture = Capture::new(280, 1000);
        // Для короткой фразы при vad_silence_ms=1000 даём 720 мс паузы (а при подтверждённой тишине earshot закрываем быстрее)
        assert_eq!(capture.effective_silence_limit(), 720 * 16);
        let click: Vec<i16> = (0..320)
            .map(|i| ((i as f32 * std::f32::consts::TAU * 250.0 / 16000.0).sin() * 900.0) as i16)
            .collect();
        // Единичный 20-мс щелчок (320 сэмплов < 1280) после тишины должен отбрасываться без запуска STT
        assert!(capture.feed(&click).is_none());
        assert!(capture.speaking);
        assert!(capture.feed(&vec![0i16; 900 * 16]).is_none());
        assert!(!capture.speaking);
    }
    #[test]
    fn pop_ready_sentence_avoids_chopping_short_first_comma_clause() {
        let mut buf = String::from("Да, конечно, сегодня вечером будет тепло. ");
        // Не режет на короткой 25-символьной запятой — ждёт конца естественного предложения
        assert_eq!(
            pop_ready_sentence(&mut buf, true).as_deref(),
            Some("Да, конечно, сегодня вечером будет тепло.")
        );
    }
    #[test]
    fn bare_wake_phrase_and_filler_and_weather_detection() {
        assert!(is_bare_wake_phrase("Джарвис.", "Джарвис", "Аянами"));
        assert!(is_bare_wake_phrase("Слушай, Аянами!", "Джарвис", "Аянами"));
        assert!(!is_bare_wake_phrase("Привет, Джарвис!", "Джарвис", "Аянами"));
        assert!(!is_bare_wake_phrase("Джарвис, включи камин", "Джарвис", "Аянами"));

        assert!(is_intro_filler("Так, ну вот."));
        assert!(is_intro_filler("Слушай..."));
        assert!(!is_intro_filler("Что мне сегодня посмотреть?"));
        assert!(!is_intro_filler("Привет!"));

        assert_eq!(fast_weather_query("Какая сейчас погода?"), Some(String::new()));
        assert_eq!(fast_weather_query("погода в Казани"), Some("казани".into()));
        assert_eq!(fast_weather_query("какая погода будет завтра"), None);
        assert_eq!(fast_weather_query("температура дома"), None);
    }
    #[test]
    fn soft_barge_in_requires_duration_and_neural_voice() {
        assert!(!should_barge_in(false, true, 6400, 0.90));
        assert!(!should_barge_in(true, false, 6400, 0.90));
        assert!(!should_barge_in(true, true, 4800, 0.90)); // <400ms («угу»/щелчок/остаточное эхо)
        assert!(!should_barge_in(true, true, 6400, 0.45)); // ниже порога уверенности при открытом микрофоне
        assert!(should_barge_in(true, true, 6400, 0.55));
    }
    #[test]fn resamples_16k_24k_and_48k_to_24k(){
        let s16:Vec<i16>=(0..1600).map(|i|(i*10) as i16).collect();
        let r16=resample_pcm(&s16,16000,24000);assert_eq!(r16.len(),2400);assert!(r16[0].abs()<=20);assert!((r16[150]-1000).abs()<=2);
        let s24=vec![123i16;2400];assert_eq!(resample_pcm(&s24,24000,24000),s24);
        let s48:Vec<i16>=(0..4800).map(|i|(i*5) as i16).collect();
        let r48=resample_pcm(&s48,48000,24000);assert_eq!(r48.len(),2400);assert!((r48[10]-100).abs()<=2);
    }
    #[test]
    fn strips_web_citations_and_prevents_stream_gibberish() {
        let raw = "Может, «Ведьмину службу доставки» Миядзаки? Уютное аниме для тихого вечера. ([ghibli.jp](https://www.ghibli.jp/works/majo/?utm_source=openai))";
        let expected = "Может, «Ведьмину службу доставки» Миядзаки? Уютное аниме для тихого вечера.";
        assert_eq!(strip_web_citations(raw), expected);
        assert_eq!(clean_for_tts(raw), expected);
        assert_eq!(clean_for_tts("([ghibli.jp](https://www.ghibli.jp/works/majo/?utm_source=openai))"), "");
        assert!(!has_speakable_chunk("([ghibli.jp](https://www.ghibli.jp/works/majo/?utm_source=openai))"));
        assert_eq!(
            clean_for_tts("Посмотри [эту статью](https://example.com/a) ([site1.ru](https://site1.ru), [site2.org](https://site2.org))."),
            "Посмотри эту статью."
        );
        assert_eq!(
            strip_web_citations("Последняя стабильная версия Python — 3.15.2. [[1]](https://www.python.org/downloads/latest/)"),
            "Последняя стабильная версия Python — 3.15.2."
        );
        assert_eq!(
            clean_for_tts("Версия 3.15.2.[[1]](https://a.example)[[2]](https://b.example)"),
            "Версия 3.15.2."
        );
        // Потоковая нарезка не отдаёт цитату в озвучку и не режет внутри скобок
        let mut buf = String::from(raw);
        let mut spoken = Vec::new();
        while let Some(chunk) = pop_ready_sentence(&mut buf, spoken.is_empty()) {
            if has_speakable_chunk(&chunk) {
                spoken.push(clean_for_tts(&chunk));
            }
        }
        if !buf.trim().is_empty() && has_speakable_chunk(buf.trim()) {
            spoken.push(clean_for_tts(buf.trim()));
        }
        assert_eq!(spoken, vec![
            "Может, «Ведьмину службу доставки» Миядзаки?",
            "Уютное аниме для тихого вечера.",
        ]);
        // Первый длинный список режется рано на двоеточии, чтобы TTS начал говорить сразу
        let mut list_buf = String::from("Хай… вот несколько отличных вариантов на выбор: первый фильм, второй фильм и третий фильм.");
        let first_part = pop_ready_sentence(&mut list_buf, true).unwrap();
        assert_eq!(first_part, "Хай… вот несколько отличных вариантов на выбор:");
        // Dialog::set_bot не дублирует ответ при многократном обновлении
        let journal = Arc::new(Journal::default());
        let dialog = Dialog::new(journal.clone(), "classic", "gpt");
        dialog.on_user("Посоветуй аниме");
        dialog.set_bot("Может, «Ведьмину службу доставки» Миядзаки? Уют");
        dialog.set_bot(expected);
        dialog.set_bot(expected);
        let items = journal.items(5);
        assert_eq!(items.last().unwrap().answer, expected);
    }
    #[test]
    fn pure_social_and_face_turns_skip_tools_unless_action_requested() {
        assert!(is_pure_social_or_face_turn("Привет!"));
        assert!(is_pure_social_or_face_turn("Улыбнись, пожалуйста"));
        assert!(is_pure_social_or_face_turn("Покажи какие эмоции умеешь"));
        assert!(is_pure_social_or_face_turn("А ты вообще улыбаешься?"));
        assert!(is_pure_social_or_face_turn("Как ты хмуришься?"));
        assert!(is_pure_social_or_face_turn("Что-то я брови у тебя не вижу"));
        assert!(!is_pure_social_or_face_turn("Привет, включи музыку"));
        assert!(!is_pure_social_or_face_turn("Какая сейчас погода?"));
        assert!(!is_pure_social_or_face_turn("Поставь таймер на 5 минут"));
        assert!(!is_pure_social_or_face_turn("Привет, запусти урок"));
        assert!(!is_pure_social_or_face_turn("Привет, удали заметку"));
        assert!(!is_pure_social_or_face_turn("Спасибо, отмени таймер"));
        assert!(!is_pure_social_or_face_turn("Привет, включи подкаст"));
        assert!(!is_pure_social_or_face_turn("Доброе утро, сделай брифинг"));
        assert!(!is_pure_social_or_face_turn("Привет, перейди к 3 главе"));
        assert!(!is_pure_social_or_face_turn("Привет, включи диджея"));
        assert!(!is_pure_social_or_face_turn("Привет, отправь в телеграм"));
    }

    #[cfg(feature="lua")]
    #[tokio::test]
    async fn classic_pipeline_runs_lua_stt_llm_with_history_and_tts(){
        let dir=std::env::temp_dir().join(format!("jarvis-classic-lua-{}",crate::settings::rand_hex(6)));
        for (id,provides,src) in [
            ("my-stt","stt",r#"local n=0;return {transcribe=function(req) n=n+1;assert(req.rate==16000 and req.model=='whisper-x');return {text='вопрос '..n} end}"#),
            ("my-llm","llm",r#"return {chat=function(req) assert(req.model=='custom-m');if #req.messages==2 then return 'ответ 1' end;assert(#req.messages==4 and req.messages[2].content=='вопрос 1' and req.messages[3].content=='ответ 1');return 'ответ 2' end}"#),
            ("my-tts","tts",r#"return {speak=function(req) return {audio='AQABAA==',rate=16000} end}"#),
        ]{
            let pdir=dir.join("plugins").join(id);std::fs::create_dir_all(&pdir).unwrap();
            std::fs::write(pdir.join("plugin.json"),json!({"id":id,"name":id,"version":"1","kind":"lua","category":"assistant","main":"main.lua","provides":[provides]}).to_string()).unwrap();
            std::fs::write(pdir.join("main.lua"),src).unwrap();
        }
        let host=Host::new(dir.clone(),crate::plugins::Hooks::default());host.load().await;
        let store=crate::settings::Store::open(dir.join("settings.json")).unwrap();
        let tools=Arc::new(Tools::new(host.clone(),store));
        let journal=Arc::new(Journal::default());
        let profile=Profile{mode:"classic".into(),engine:"classic".into(),stt_engine:"my-stt".into(),stt_model:"whisper-x".into(),llm_engine:"my-llm".into(),llm_model:"custom-m".into(),tts_engine:"my-tts".into(),tts_voice:"v1".into(),..Default::default()};
        let sess=Classic::open(&tokio::runtime::Handle::current(),host.clone(),tools.clone(),journal.clone(),Settings::default(),profile.clone(),"inst".into(),"Джарвис".into());
        let rx=sess.take_audio().unwrap();
        let ctx=Arc::new(Context{host:host.clone(),tools,settings:Settings::default(),profile,instructions:"inst".into(),phrase:"Джарвис".into(),history:Arc::new(Mutex::new(Vec::new())),gemini_pool:None,proxy:None,pending_user_text:Arc::new(Mutex::default()),active_turn_pcm:Arc::new(Mutex::default()),has_spoken_turn:Arc::new(AtomicBool::new(false)),play_cursor:Arc::new(Mutex::default())});
        let recv_speech = || loop {
            let chunk = rx.recv_timeout(Duration::from_secs(2)).unwrap();
            if chunk.iter().any(|&v| v != 0) {
                return chunk;
            }
        };
        sess.turn(&ctx,vec![0;3200],0,None).await.unwrap();
        let chime1=recv_speech();assert_eq!(chime1.len(),3840);
        let pcm1=recv_speech();assert_eq!(pcm1.len(),3);
        sess.turn(&ctx,vec![0;3200],0,None).await.unwrap();
        let chime2=recv_speech();assert_eq!(chime2.len(),3840);
        let pcm2=recv_speech();assert_eq!(pcm2.len(),3);
        let items=journal.items(10);assert!(items.iter().any(|t|t.answer=="ответ 2"));
        sess.close();host.stop_all().await;std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pure_avatar_gesture_turn_skips_tools_only_for_standalone_gestures() {
        assert!(is_pure_avatar_gesture_turn("Прыгни"));
        assert!(is_pure_avatar_gesture_turn("Потанцуй."));
        assert!(is_pure_avatar_gesture_turn("А можешь сесть? Сядь."));
        assert!(is_pure_avatar_gesture_turn("Сделай кувырок"));
        assert!(is_pure_avatar_gesture_turn("Покажи отжимания"));
        assert!(is_pure_avatar_gesture_turn("Покажи, как ты дерёшься."));
        // Open-ended move request goes to LLM with full tools
        assert!(!is_pure_social_or_face_turn("Покажи какие-нибудь классные движения"));
        assert!(!is_pure_avatar_gesture_turn("Покажи какие-нибудь классные движения"));
        // Compound commands & non-gesture requests MUST keep full tools
        assert!(!is_pure_avatar_gesture_turn("включи музыку и прыгни"));
        assert!(!is_pure_avatar_gesture_turn("станцуй и поставь таймер на 5 минут"));
        assert!(!is_pure_avatar_gesture_turn("поставь таймер и сядь"));
        assert!(!is_pure_avatar_gesture_turn("включи музыку"));
        assert!(!is_pure_avatar_gesture_turn("какая погода сегодня"));
        assert!(!is_pure_avatar_gesture_turn("не прыгай"));
        assert!(is_poisoned_history_answer("Я застрял в колонке, но могу помахать."));
        assert!(is_poisoned_history_answer("Давай [play_music: \"волна энергия\"]"));
        assert!(!is_poisoned_history_answer("Смотри, вот так я уклоняюсь от удара."));
        let mut early = String::from("Смотри внимательно, как я это делаю прямо сейчас.");
        assert_eq!(pop_ready_sentence(&mut early, true).as_deref(), Some("Смотри внимательно,"));
    }
}
