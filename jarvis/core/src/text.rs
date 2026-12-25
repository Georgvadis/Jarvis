use super::*;
use crate::modes::{ModeManager, SpecialMode};

impl Engine {
    pub async fn text_turn(self: Arc<Self>, text: String, speak: bool) {
        let _ = self.ask_text(text, speak).await;
    }

    pub async fn ask_text(self: Arc<Self>, text: String, speak: bool) -> Result<String, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("Пустой запрос".into());
        }
        let phrase = self.listener.phrase();
        let active_name = self.store.with(|s| s.active_profile().name.clone());
        let command = crate::turn_router::normalize_user_command(text, &phrase, &active_name);
        let command = command.as_str();
        self.tools.begin_user_turn();
        crate::turn_router::pretrigger_avatar_gesture(command, Some(&self.leds));
        if fastcmd::is_stop(command) {
            self.tools.stop_all_activities(Some(&self), true);
            let e = self.clone();
            let all = !self.talking() && fastcmd::is_stop_all(command);
            let _ = tokio::task::spawn_blocking(move || {
                if all {
                    e.stop("написали стоп")
                } else {
                    e.end_chat("написали стоп")
                }
            })
            .await;
            let stop_prof = self.store.with(|s| s.active_profile().name.clone());
            self.journal.note_with_profile("стоп", &stop_prof, text, "");
            return Ok("Остановил.".into());
        }
        let profile_names: Vec<(String, String)> = self
            .store
            .with(|s| s.profiles.iter().map(|p| (p.id.clone(), p.name.clone())).collect());
        let mut command_owned: Option<String> = None;
        if profile_names.len() > 1
            && let Some((target_id, tail)) = fastcmd::addressed_profile(command, &profile_names)
        {
            let current_id = self.store.with(|s| s.active.clone());
            if target_id != current_id {
                let _ = self.switch_active_profile_silent(&target_id);
            }
            if !tail.is_empty() {
                command_owned = Some(tail);
            }
        }
        let command = command_owned.as_deref().unwrap_or(command);
        let s = self.store.get();
        let p = s.active_profile();
        let model = crate::llm::resolved_llm_model(&s, &p);
        let id = self.journal.new_turn("текст", &model);
        self.journal.update(id, |t| {
            t.profile = p.name.clone();
            t.text = text.into();
            t.live = true;
        });
        let epoch = self.speech_epoch.load(Ordering::SeqCst);
        let is_bedtime = ModeManager::is_bedtime_command(command);
        let active_mode = self.tools.modes.as_ref().map(|m| m.current()).unwrap_or_default();
        let work = async {
            if s.profiles.len() > 1
                && let Some(target) = fastcmd::profile_switch_target(command)
            {
                let answer = match self.tools.switch_profile(&target) {
                    Ok(answer) | Err(answer) => answer,
                };
                return Ok(answer);
            }
            if let Some(modes) = &self.tools.modes
                && let SpecialMode::Tutor { course_id, lesson_idx, .. } = modes.current()
                && let Some(send_tg) = crate::turn_router::tutor_exit_request(command)
            {
                let history = modes.history();
                modes.reset(self.tools.ambient.as_deref());
                if let Some(courses) = self.tools.courses.clone() {
                    crate::tools::spawn_finish_tutor_lesson(
                        Arc::clone(&self),
                        courses,
                        course_id,
                        lesson_idx,
                        history,
                        send_tg,
                    );
                }
                return Ok(if send_tg {
                    "Отлично поработали! Сохраняю итоги урока и отправляю конспект в Telegram.".into()
                } else {
                    "Отлично поработали! Сохраняю конспект урока и новые карточки.".into()
                });
            }
            if let Some(modes) = &self.tools.modes
                && let Some(ans) = modes.try_command(command, self.tools.ambient.as_deref())
            {
                return Ok(ans);
            }
            if active_mode.is_game()
                && let Some(games) = &self.tools.games
                && let Some(ans) = games.handle_turn(&self, command).await
            {
                return Ok(ans);
            }
            if let Some(question) = fastcmd::clarification(command) {
                return Ok(question.into());
            }
            if !is_bedtime && active_mode == SpecialMode::Normal && !crate::turn_router::is_compound_command(command) {
                if let Some(answer) = self.tools.fast_local(command).await {
                    return Ok(answer);
                }
                if let Some(answer) = self.host.command(command).await {
                    return Ok(answer);
                }
                if let Some(answer) = self.music.control(&self.host, command).await {
                    return Ok(answer);
                }
                if let Some(direct) = crate::music::parse_direct_music_request(command) {
                    let has_yt = self.host.provider("youtube").is_ok();
                    let use_ym = s.use_home("yandexmusic");
                    let res = match direct {
                        crate::music::PlayDirect::Liked { shuffle } if has_yt => {
                            self.tools.stop_audio_for_standalone_music();
                            Some(self.music.play_liked(&self.host, shuffle, false).await)
                        }
                        crate::music::PlayDirect::Playlist { query, shuffle } if has_yt => {
                            self.tools.stop_audio_for_standalone_music();
                            let mut r = self.music.play_playlist(&self.host, &query, shuffle, false).await;
                            if r.starts_with("Не получилось:") && !r.contains("операция отменена") && use_ym {
                                let cmd = crate::tools::format_yandex_music_cmd(&query);
                                if let Ok(Ok(())) = tokio::task::spawn_blocking(move || alice::text(&cmd, true)).await {
                                    r = format!("В YouTube Music не нашлось, поэтому включил в Яндекс Музыке: {query}.");
                                }
                            }
                            Some(r)
                        }
                        crate::music::PlayDirect::Wave { mood, fresh } if has_yt => {
                            self.tools.stop_audio_for_standalone_music();
                            let mut r = self.music.play_wave(&self.host, &mood, fresh, false).await;
                            if r.starts_with("Не получилось:") && !r.contains("операция отменена") && use_ym {
                                let ym_q = if mood.is_empty() {
                                    "моя волна"
                                } else if mood == "other" {
                                    "другую музыку"
                                } else {
                                    mood.as_str()
                                };
                                let cmd = crate::tools::format_yandex_music_cmd(ym_q);
                                if let Ok(Ok(())) = tokio::task::spawn_blocking(move || alice::text(&cmd, true)).await {
                                    r = if mood.is_empty() || mood == "other" {
                                        "YouTube Music не ответил, поэтому включил Яндекс Музыку.".into()
                                    } else {
                                        format!("YouTube Music не ответил, поэтому включил в Яндекс Музыке: {ym_q}.")
                                    };
                                }
                            }
                            Some(r)
                        }
                        crate::music::PlayDirect::Wave { mood, .. } if use_ym && mood.is_empty() => {
                            self.tools.stop_audio_for_standalone_music();
                            let _ = self.music.call(&self.host, "stop", serde_json::Value::Null).await;
                            Some(match tokio::task::spawn_blocking(move || alice::text("включи мою волну", true)).await {
                                Ok(Ok(())) => crate::tools::format_yandex_music_reply("моя волна"),
                                Ok(Err(e)) => format!("Не получилось: {e}"),
                                Err(e) => format!("Не получилось: {e}"),
                            })
                        }
                        crate::music::PlayDirect::Yandex { query } if use_ym => {
                            self.tools.stop_audio_for_standalone_music();
                            let _ = self.music.call(&self.host, "stop", serde_json::Value::Null).await;
                            let cmd = crate::tools::format_yandex_music_cmd(&query);
                            Some(match tokio::task::spawn_blocking(move || alice::text(&cmd, true)).await {
                                Ok(Ok(())) => crate::tools::format_yandex_music_reply(&query),
                                Ok(Err(e)) => format!("Не получилось: {e}"),
                                Err(e) => format!("Не получилось: {e}"),
                            })
                        }
                        crate::music::PlayDirect::Queue { query } if has_yt => {
                            Some(self.music.play(&self.host, &query, true).await)
                        }
                        crate::music::PlayDirect::Track { query } if has_yt => {
                            self.tools.stop_audio_for_standalone_music();
                            let mut r = self.music.play(&self.host, &query, false).await;
                            if r.starts_with("Не получилось:") && !r.contains("операция отменена") && use_ym {
                                let cmd = crate::tools::format_yandex_music_cmd(&query);
                                if let Ok(Ok(())) = tokio::task::spawn_blocking(move || alice::text(&cmd, true)).await {
                                    r = format!("В YouTube Music не нашлось, поэтому включил в Яндекс Музыке: {query}.");
                                }
                            }
                            Some(r)
                        }
                        _ => None,
                    };
                    if let Some(answer) = res {
                        return Ok(answer);
                    }
                }
                if let Some(answer) = self.tools.ha_vacuum(command).await {
                    return Ok(answer);
                }
                if let Some(answer) = self.tools.smartlife_fast(command).await {
                    return Ok(answer);
                }
                if let Some(city_q) = crate::classic_voice::fast_weather_query(command) {
                    let city_arg = if city_q.is_empty() { s.city.as_str() } else { city_q.as_str() };
                    if let Ok(raw_weather) = crate::briefing::fetch_weather_fast(city_arg, &s.timezone).await {
                        return Ok(crate::classic_voice::clean_weather_for_tts(&raw_weather));
                    }
                }
                let has_youtube = self.host.provider("youtube").is_ok();
                if s.use_home("alice")
                    && let Some(command) = fastcmd::alice_skill_for_ex(command, s.use_home("yandexmusic"), has_youtube)
                {
                    let answer = format!("Передал Алисе: {command}");
                    tokio::task::spawn_blocking(move || alice::text(&command, false))
                        .await
                        .map_err(|e| e.to_string())??;
                    return Ok(answer);
                }
                if let Some(answer) = self.tools.fast(command).await {
                    return Ok(answer);
                }
            }
            if is_bedtime && let Some(amb) = &self.tools.ambient {
                let _ = amb.start_async("ocean").await;
                amb.set_sleep(crate::turn_router::BEDTIME_SLEEP_MIN);
            }
            let (context, defs) = if matches!(active_mode, SpecialMode::Normal | SpecialMode::Chat) {
                self.tools.prepare_for(command).await
            } else {
                (String::new(), Vec::new())
            };
            let whisper_hint = crate::turn_router::build_turn_hints(
                is_bedtime,
                false,
                s.expressive_mode,
                p.has_3d_avatar(),
                s.is_night(),
            );
            let base_rules = format!("{}{}", rules::TEXT_RULES, rules::BACKEND_RULES);
            let instructions = ModeManager::build_prompt(
                &active_mode,
                &self.instructions(&s, &p),
                &base_rules,
                &context,
                &whisper_hint,
            );
            if active_mode == SpecialMode::Normal {
                let mut recent_history: Vec<crate::llm::Turn> = Vec::new();
                if let Some(mem) = &self.tools.memory {
                    for t in mem.recent_turns_for(6, &p.name) {
                        let u = t.user.trim();
                        let a = t.bot.trim();
                        if !u.is_empty() && !a.is_empty() && !crate::classic_voice::is_poisoned_history_answer(a) {
                            recent_history.push(crate::llm::Turn { role: "user", content: u.to_owned() });
                            recent_history.push(crate::llm::Turn { role: "assistant", content: a.to_owned() });
                        }
                    }
                }
                let llm_provider = p.effective_llm_engine();
                let use_gemini_stream = llm_provider == "gemini"
                    || (llm_provider.is_empty() && (!s.gemini_key.is_empty() || !s.gemini_keys.is_empty()));
                if use_gemini_stream {
                    let (delta_tx, mut delta_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
                    let journal_s = self.journal.clone();
                    let consumer = tokio::spawn(async move {
                        let mut full = String::new();
                        let mut last_flush = std::time::Instant::now() - Duration::from_secs(1);
                        while let Some(delta) = delta_rx.recv().await {
                            crate::avatar::trigger_avatar_tags_in_text(&delta);
                            full.push_str(&delta);
                            if last_flush.elapsed() >= Duration::from_millis(120) {
                                let cleaned = crate::classic_voice::strip_web_citations(&crate::sfx::strip_tags(&full));
                                if !cleaned.is_empty() {
                                    journal_s.update(id, |t| t.answer = cleaned);
                                }
                                last_flush = std::time::Instant::now();
                            }
                        }
                        if !full.is_empty() {
                            let cleaned = crate::classic_voice::strip_web_citations(&crate::sfx::strip_tags(&full));
                            if !cleaned.is_empty() {
                                journal_s.update(id, |t| t.answer = cleaned);
                            }
                        }
                    });
                    match crate::llm::ask_gemini_stream(
                        &s,
                        &p,
                        Some(&self.proxy),
                        &instructions,
                        &recent_history,
                        text,
                        &self.tools,
                        &defs,
                        Some(&self.gemini_pool),
                        delta_tx,
                    )
                    .await
                    {
                        Ok(reply) => {
                            let _ = consumer.await;
                            Ok(reply.text)
                        }
                        Err(err) => {
                            consumer.abort();
                            log::debug!("web chat Gemini stream fallback ({err})");
                            crate::llm::ask_with_history_detail_pool(
                                &self.host,
                                &s,
                                &p,
                                &instructions,
                                &recent_history,
                                text,
                                &self.tools,
                                defs,
                                Some(&self.gemini_pool),
                            )
                            .await
                            .map(|r| r.text)
                        }
                    }
                } else {
                    crate::llm::ask_with_history_detail_pool(
                        &self.host,
                        &s,
                        &p,
                        &instructions,
                        &recent_history,
                        text,
                        &self.tools,
                        defs,
                        Some(&self.gemini_pool),
                    )
                    .await
                    .map(|r| r.text)
                }
            } else {
                let history = self
                    .tools
                    .modes
                    .as_ref()
                    .map(|m| m.history())
                    .unwrap_or_default();
                let reply = crate::llm::ask_with_history_detail_pool(
                    &self.host,
                    &s,
                    &p,
                    &instructions,
                    &history,
                    text,
                    &self.tools,
                    defs,
                    Some(&self.gemini_pool),
                )
                .await?;
                if let Some(modes) = &self.tools.modes {
                    modes.push_turn(text, &reply.text);
                }
                Ok(reply.text)
            }
        };
        let result = tokio::select! {
            value=tokio::time::timeout(Duration::from_secs(150),work)=>value.unwrap_or_else(|_|Err("Запрос не завершился за 150 с".into())),
            _=async{
                loop {
                    let wait = self.speech_notify.notified();
                    if self.speech_epoch.load(Ordering::SeqCst) != epoch { break; }
                    wait.await;
                }
            }=>Err("Запрос отменён".into()),
        };
        if let Ok(ref ans) = result {
            crate::tools::trigger_avatar_tags_in_text(ans);
        }
        let display_result = result
            .as_ref()
            .map(|ans| crate::classic_voice::strip_web_citations(&crate::sfx::strip_tags(ans)))
            .map_err(|e| e.clone());
        self.journal.update(id, |t| {
            t.live = false;
            match &display_result {
                Ok(answer) => t.answer = answer.clone(),
                Err(error) => t.error = error.clone(),
            }
        });
        self.journal.remember(id);
        if speak && self.speech_epoch.load(Ordering::SeqCst) == epoch {
            if let Ok(ref answer) = result {
                let ans = answer.clone();
                let eng = self.clone();
                let _ = tokio::task::spawn_blocking(move || eng.say_text_whisper(&ans, is_bedtime)).await;
            }
        }
        display_result
    }
}
