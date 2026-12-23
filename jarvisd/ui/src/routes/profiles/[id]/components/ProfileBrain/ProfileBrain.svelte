<script>
  import { untrack } from "svelte";
  import { api, icon, tip } from "#helpers/core.js";
  import { S } from "#state/panelState.js";
  import { isChatGptSubscription, supportsReasoningEffort } from "../profileDraft.js";
  import { brainOptions, modelKind, sttModelKind } from "./options.js";

  const effortLabels = { none: "не думать", low: "немного", medium: "средне", high: "долго" };
  const llmPlaceholders = {
    gemini: "gemini-3.6-flash",
    grok: "grok-4.7",
    openai: "gpt-4.1-mini",
    ollama: "gemma4-26b-a4b:latest",
  };
  const providerLabels = {
    chatgpt: "ChatGPT",
    openai: "OpenAI",
    gemini: "Gemini",
    grok: "Grok",
    ollama: "Локальный ИИ",
  };
  let { initial, profile, engines, ttsProvider, engineReady, onedit, onchange, onrefreshvoices } = $props();
  const original = untrack(() => initial);
  const { providers, models, initial: defaults } = brainOptions(S, original);
  let draft = $state(defaults);
  let idle = $state(original.idle_s);
  let effort = $state(availableEffort(defaults.backend, original.effort));
  let classic = $derived(profile.engine === "classic");
  let llmKey = $derived(profile.llm_engine || "");
  let llmModelsByProvider = $state(untrack(() => ({
    [original.llm_engine || ""]: isChatGptSubscription(original.llm_engine) ? defaults.backend : (original.llm_model || ""),
  })));
  let fetchedModels = $state([]);
  let resolvedProvider = $state("");
  let modelsLoading = $state(false);
  let modelsError = $state("");
  let customInputOpen = $state(false);
  let modelsNonce = $state(0);
  let effectiveProvider = $derived(classic ? (resolvedProvider || llmKey || "chatgpt") : profile.engine);
  let openAiModel = $derived(
    profile.engine === "openai" || profile.engine === "chatgpt" || (classic && supportsReasoningEffort(effectiveProvider))
  );
  let showLiveBackendPicker = $derived(profile.engine === "openai" || profile.engine === "chatgpt");
  let sttKind = $derived(sttModelKind(profile.stt_engine));
  let ttsKind = $derived(modelKind(profile.tts_engine));
  let efforts = $derived(effortsFor(classic ? (llmModelsByProvider[llmKey] || draft.backend) : draft.backend));
  let geminiPoolById = $derived(
    Object.fromEntries((S.gemini_pool?.models || []).map((m) => [m.id, m]))
  );
  let currentLlmModel = $derived(llmModelsByProvider[llmKey] ?? "");
  function isModelCompatible(provId, modelId) {
    if (!modelId) return false;
    return (
      (provId === "gemini" && (modelId.startsWith("gemini-") || modelId.startsWith("gemma-"))) ||
      (provId === "grok" && modelId.startsWith("grok-")) ||
      (provId === "chatgpt" && models.backend.some(([id]) => id === modelId)) ||
      (provId === "openai" && !modelId.startsWith("gemini-") && !modelId.startsWith("grok-") && !models.backend.some(([id]) => id === modelId)) ||
      !["gemini", "grok", "chatgpt", "openai"].includes(provId)
    );
  }

  let selectOptions = $derived.by(() => {
    const list = [...fetchedModels];
    const cur = currentLlmModel.trim();
    if (cur && list.length && !list.some((m) => m.id === cur) && isModelCompatible(effectiveProvider, cur)) {
      list.unshift({ id: cur, name: cur });
    }
    return list;
  });

  async function loadProviderModels(prov, refresh = false, signal = undefined) {
    modelsLoading = true;
    modelsError = "";
    try {
      const res = await api("GET", `/api/llm/models?provider=${encodeURIComponent(prov)}&refresh=${refresh ? "1" : "0"}`, undefined, { signal });
      if (signal?.aborted) return;
      const eff = res?.provider || prov || "";
      const list = Array.isArray(res?.models) ? res.models : [];
      resolvedProvider = eff;
      fetchedModels = list;
      modelsError = res?.error || "";
      const cur = (llmModelsByProvider[prov] ?? "").trim();
      if (list.length > 0) {
        const curValid = cur && (list.some((m) => m.id === cur) || isModelCompatible(eff, cur));
        if (!curValid) {
          llmModelsByProvider = { ...llmModelsByProvider, [prov]: list[0].id };
          if (eff === "chatgpt" || eff === "openai") {
            draft.backend = list[0].id;
            effort = availableEffort(list[0].id, effort);
          }
        } else if ((eff === "chatgpt" || eff === "openai") && cur !== draft.backend) {
          draft.backend = cur;
          effort = availableEffort(cur, effort);
        }
        customInputOpen = false;
      } else {
        customInputOpen = true;
      }
    } catch (e) {
      if (!signal?.aborted) {
        modelsError = e?.message || "Не удалось загрузить модели";
        fetchedModels = [];
        customInputOpen = true;
      }
    } finally {
      if (!signal?.aborted) modelsLoading = false;
    }
  }

  $effect(() => {
    if (!classic || !engineReady) return;
    const prov = llmKey;
    void modelsNonce;
    const ctrl = new AbortController();
    void loadProviderModels(prov, false, ctrl.signal);
    return () => ctrl.abort();
  });

  function effortsFor(model) {
    return S.model_efforts?.[model] || S.efforts || [];
  }

  function availableEffort(model, current) {
    const allowed = effortsFor(model);
    if (allowed.includes(current)) return current;
    return allowed.includes("low") ? "low" : allowed[0] || "low";
  }

  function changeBackend(value) {
    draft.backend = value;
    effort = availableEffort(value, effort);
    onchange();
  }

  function toggleGeminiModel(id, checked) {
    const order = models.geminiInfo.map((m) => m.id);
    const current = new Set(draft.geminiModels || []);
    if (checked) {
      current.add(id);
    } else if (current.size > 1) {
      current.delete(id);
    } else {
      return;
    }
    const next = order.filter((m) => current.has(m));
    for (const m of current) {
      if (!next.includes(m)) next.push(m);
    }
    draft.geminiModels = next;
    draft.gemini = next[0] || draft.gemini;
    onchange();
  }

  export function getValues() {
    const geminiModels = draft.geminiModels?.length ? [...draft.geminiModels] : (draft.gemini ? [draft.gemini] : []);
    const llmModel = (llmModelsByProvider[llmKey] ?? "").trim();
    return {
      backend: draft.backend, stt: draft.stt[sttKind].trim(), tts: draft.tts[ttsKind].trim(),
      customLlm: llmModel, llmModel, resolvedProvider: effectiveProvider,
      live: profile.engine === "gemini" ? (geminiModels[0] || "") : profile.engine === "eleven_realtime" ? draft.realtime : "",
      geminiModels,
      idle: Number(idle), effort,
    };
  }

  export function updateIdle(value) {
    idle = value;
  }
</script>

{#snippet options(items)}
  {#each items as [id, label] (id)}
    <option value={id}>{label}</option>
  {/each}
{/snippet}

{#snippet stageModel(stage, label, kind, items)}
  {@const id = `p-${stage}-model-${kind === "elevenlabs" ? "el" : kind === "openai" ? "oa" : "custom"}`}
  <div class="f">
    <label for={id}>{label}</label>
    {#if kind === "custom"}
      <input {id} type="text" maxlength="160" bind:value={draft[stage].custom} oninput={onchange}
        placeholder="По умолчанию плагина" autocomplete="off">
    {:else}
      <select {id} bind:value={draft[stage][kind]} onchange={onchange}>
        {@render options(items)}
      </select>
    {/if}
  </div>
{/snippet}

<section class="card bento-card">
  <h2>{@html icon("cpu")} Мозг и пайплайн</h2>
  <div class="studio-stack">
    {#if engines.length}
      <div class="br-engines" id="p-engine" role="group" aria-label="Голосовой режим">
        {#each engines as { id, name, description } (id)}
          <button class="br-engine" class:on={profile.engine === id} data-engine={id} type="button"
            aria-pressed={profile.engine === id} onclick={() => profile.engine !== id && onedit({ engine: id })}>
            <div class="br-engine-top">
              <b>{name}</b>
              <span class="br-dot" class:on={profile.engine === id} aria-hidden="true"></span>
            </div>
            <small>{description}</small>
          </button>
        {/each}
      </div>
    {:else}
      <p class="note" id="p-no-engine">Установите и включите голосовой плагин в <a href="/connections/plugins">«Подключениях»</a>.</p>
    {/if}

    {#if engineReady && classic}
      <div class="br-chain">
        <div class="br-stage">
          <div class="br-stage-head">
            <span class="br-badge">01</span>
            <span class="br-stage-title">Слух · STT</span>
          </div>
          <div class="br-stage-grid">
            <div class="f">
              <label for="p-stt-engine">Движок</label>
              <select id="p-stt-engine" value={profile.stt_engine} onchange={(e) => onedit({ stt_engine: e.currentTarget.value })}>
                {@render options(providers.stt)}
              </select>
            </div>
            {@render stageModel("stt", "Модель", sttKind, models.stt[sttKind])}
          </div>
        </div>

        <div class="br-stage">
          <div class="br-stage-head">
            <span class="br-badge">02</span>
            <span class="br-stage-title">Мысль · LLM</span>
          </div>
          <div class="br-stage-grid">
            <div class="f">
              <label for="p-llm-engine">Провайдер</label>
              <select id="p-llm-engine" value={profile.llm_engine} onchange={(e) => {
                const next = e.currentTarget.value;
                customInputOpen = false;
                onedit({ llm_engine: next });
              }}>
                {@render options(providers.llm)}
              </select>
            </div>
            <div class="f" id="p-llm-model-box">
              <label for="p-llm-model-select">
                Модель
                {#if llmKey === "" && resolvedProvider}
                  <small class="muted">({providerLabels[resolvedProvider] || resolvedProvider})</small>
                {/if}
              </label>
              <div class="row" style="gap: 6px; align-items: center;">
                {#if selectOptions.length > 0 && !customInputOpen}
                  <select id="p-llm-model-select" style="flex: 1; min-width: 0;" value={currentLlmModel} onchange={(e) => {
                    const val = e.currentTarget.value;
                    if (val === "__custom__") {
                      customInputOpen = true;
                      return;
                    }
                    llmModelsByProvider = { ...llmModelsByProvider, [llmKey]: val };
                    if (effectiveProvider === "chatgpt" || effectiveProvider === "openai") {
                      changeBackend(val);
                    } else {
                      onchange();
                    }
                  }}>
                    {#each selectOptions as item (item.id)}
                      <option value={item.id}>{item.name && item.name !== item.id ? `${item.name} (${item.id})` : item.id}</option>
                    {/each}
                    <option value="__custom__">Другая модель…</option>
                  </select>
                {:else}
                  <input id="p-llm-model-custom" style="flex: 1; min-width: 0;" type="text" maxlength="160"
                    value={currentLlmModel}
                    oninput={(e) => {
                      llmModelsByProvider = { ...llmModelsByProvider, [llmKey]: e.currentTarget.value };
                      onchange();
                    }}
                    placeholder={llmPlaceholders[effectiveProvider] || "deepseek/deepseek-chat-v3-0324"} autocomplete="off">
                  {#if selectOptions.length > 0}
                    <button type="button" class="ib" aria-label="Список моделей" onclick={() => { customInputOpen = false; }}>
                      {@html icon("list")}
                    </button>
                  {/if}
                {/if}
                <button type="button" class="ib" aria-label="Обновить список моделей" disabled={modelsLoading}
                  onclick={() => void loadProviderModels(llmKey, true)}>
                  {@html icon("refresh")}
                </button>
              </div>
              {#if modelsLoading}
                <small>Загружаю список моделей…</small>
              {:else if modelsError}
                <small class="err">{modelsError}</small>
              {/if}
            </div>
          </div>
        </div>

        <div class="br-stage">
          <div class="br-stage-head">
            <span class="br-badge">03</span>
            <span class="br-stage-title">Речь · TTS</span>
          </div>
          <div class="br-stage-grid">
            <div class="f">
              <label for="p-tts-engine">Озвучка</label>
              <select id="p-tts-engine" value={profile.tts_engine} onchange={(e) => onedit({ tts_engine: e.currentTarget.value })}>
                {@render options(providers.tts)}
              </select>
            </div>
            {@render stageModel("tts", "Модель", ttsKind, models.tts[ttsKind])}
          </div>
          <div class="br-fallback-row">
            <label for="p-tts-fallback">Резервный TTS {@html tip("Если основной провайдер не ответит, озвучка автоматически переключится на резервный.")}</label>
            <select id="p-tts-fallback" value={profile.tts_fallback_engine || ""} onchange={(e) => onedit({ tts_fallback_engine: e.currentTarget.value })}>
              <option value="">Выключен</option>
              {@render options(providers.tts)}
            </select>
          </div>
        </div>
      </div>
    {:else if engineReady && profile.engine === "eleven_realtime"}
      <div class="eng"><div class="f half">
        <label for="p-eleven-rtmodel">Разговорная модель</label>
        <select id="p-eleven-rtmodel" bind:value={draft.realtime} onchange={onchange}>
          {@render options(models.realtime)}
        </select>
      </div></div>
    {:else if engineReady && profile.engine === "gemini"}
      <div class="eng"><div class="f">
        <span class="lbl">Модели Gemini {@html tip("Отметьте одну или несколько моделей. Джарвис начнёт с первой отмеченной; если на ней кончится лимит на всех ключах, сам перейдёт на следующую отмеченную. Неотмеченные модели не используются.")}</span>
        <div class="gm-list" id="p-gmodels" role="group" aria-label="Модели Gemini">
          {#each models.geminiInfo as item (item.id)}
            {@const idx = (draft.geminiModels || []).indexOf(item.id)}
            {@const checked = idx >= 0}
            {@const sole = checked && (draft.geminiModels || []).length <= 1}
            {@const poolInfo = geminiPoolById[item.id]}
            {@const stCls = !poolInfo || !poolInfo.total_keys ? "" : poolInfo.free_keys === poolInfo.total_keys ? "ok" : poolInfo.free_keys > 0 ? "warn" : "bad"}
            <label class={["sw hu gm-item", { on: checked }]}>
              <input type="checkbox" {checked} disabled={sole}
                onchange={(event) => {
                  const input = event.currentTarget;
                  const next = input.checked;
                  input.checked = checked;
                  toggleGeminiModel(item.id, next);
                }}>
              <span class="tr"></span>
              <span class="hu-t">
                <b>
                  {item.name}
                  {#if idx === 0}<span class="gm-tag primary">основная</span>
                  {:else if idx > 0}<span class="gm-tag">резерв #{idx}</span>{/if}
                  {#if poolInfo && poolInfo.total_keys > 0}
                    <span class={["gm-st", stCls]}>{poolInfo.label}</span>
                  {/if}
                </b>
                {#if item.note}<small>{item.note}</small>{/if}
              </span>
            </label>
          {/each}
        </div>
      </div></div>
    {/if}

    {#if engineReady && openAiModel}
      <div id="p-openai-model-box">
        {#if showLiveBackendPicker}
          <div class="f half">
            <label for="p-model">Текстовая модель {@html tip("Чем умнее модель, тем дольше она думает. Для голосового помощника обычно хватает самой быстрой.")}</label>
            <select id="p-model" value={draft.backend} onchange={(e) => changeBackend(e.currentTarget.value)}>
              {@render options(models.backend)}
            </select>
          </div>
        {/if}
        <div class="f">
          <span class="lbl">Сколько думать {@html tip("Доступные уровни зависят от выбранной текстовой модели: не все модели поддерживают «не думать». Немного — быстрее, средне и долго — для сложных вопросов.")}</span>
          <div class="seg" id="p-effort" role="group" aria-label="Сколько думать">
            {#each efforts as option (option)}
              <button type="button" data-v={option} class:on={option === effort} aria-pressed={option === effort}
                onclick={() => { if (effort !== option) { effort = option; onchange(); } }}>{effortLabels[option] || option}</button>
            {/each}
          </div>
        </div>
        <label class="sw">
          <input type="checkbox" id="p-priority" checked={profile.priority} onchange={(e) => onedit({ priority: e.currentTarget.checked })}>
          <span class="tr"></span>Приоритет {@html tip("Запросы обрабатываются в быстрой очереди OpenAI: ответ быстрее, но стоит дороже.")}
        </label>
      </div>
    {/if}
    {#if engineReady && !classic && providers.text.length}
      <div class="f">
        <label for="p-llm-plugin">Текстовая модель из плагина</label>
        <select id="p-llm-plugin" value={profile.llm_plugin || ""} onchange={(e) => onedit({ llm_plugin: e.currentTarget.value })}>
          <option value="">По настройкам ассистента</option>
          {@render options(providers.text)}
        </select>
        <small>Используется в переписке и при ответе голосовому плагину.</small>
      </div>
    {/if}
    {#if engineReady && ttsProvider === "elevenlabs"}
      <div id="p-el-voices-bar">
        <p class="note">Голос выбирается ниже из вашего аккаунта ElevenLabs.</p>
        <button class="btn" id="p-el-refresh" type="button" onclick={onrefreshvoices}>Обновить голоса ElevenLabs</button>
      </div>
    {/if}
    <div class="br-footer">
      <label class="sw br-web-sw">
        <input type="checkbox" id="p-web" checked={profile.web_search} onchange={(e) => onedit({ web_search: e.currentTarget.checked })}>
        <span class="tr"></span>Поиск в интернете {@html tip("Для погоды, новостей, курсов и всего свежего. Без него Джарвис знает только то, чему его научили.")}
      </label>
      <div class="br-idle">
        <label for="p-idle">Тишина, с {@html tip("Если вы оба молчите столько секунд, разговор закрывается и колонка снова ждёт «Джарвис». Пока разговор открыт, звать по имени не нужно.")}</label>
        <input type="number" id="p-idle" min="2" max="60" step="1" bind:value={idle} oninput={onchange}>
      </div>
    </div>
  </div>
</section>
