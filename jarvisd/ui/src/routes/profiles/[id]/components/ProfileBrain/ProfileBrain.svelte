<script>
  import { untrack } from "svelte";
  import { api, icon, tip } from "#helpers/core.js";
  import { S } from "#state/panelState.js";
  import { isChatGptSubscription, supportsReasoningEffort } from "../profileDraft.js";
  import { brainOptions, modelKind, sttModelKind } from "./options.js";
  import { aliasModel, shortEngine, shortProvider } from "./aliases.js";

  const effortLabels = { none: "Выкл", low: "Низк.", medium: "Сред.", high: "Выс." };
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
  let openSat = $state("llm");
  let lastLiveEngine = $state(untrack(() => profile.engine !== "classic" ? profile.engine : (engines.find((e) => e.id !== "classic")?.id || "")));
  let hasClassic = $derived(engines.some((e) => e.id === "classic"));
  let liveEngines = $derived(engines.filter((e) => e.id !== "classic"));
  let effectiveProvider = $derived(classic ? (resolvedProvider || llmKey || "chatgpt") : profile.engine);

  $effect(() => {
    if (profile.engine && profile.engine !== "classic") {
      lastLiveEngine = profile.engine;
    }
  });

  function stepIdle(delta) {
    const next = Math.max(2, Math.min(60, Number(idle || 15) + delta));
    if (next === Number(idle)) return;
    idle = next;
    onchange();
  }

  function findLabel(list, id) {
    return list?.find(([k]) => k === id)?.[1] || "";
  }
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

<section class="ot-root" aria-label="Интеллект ассистента">
  {#if engines.length}
    <div class="ot-bar">
      {#if hasClassic && liveEngines.length}
        <div class="ot-mode-pills" id="p-engine" role="group" aria-label="Голосовой режим">
          <button type="button" class="ot-mode-btn" class:on={classic} data-engine="classic" aria-pressed={classic}
            onclick={() => !classic && onedit({ engine: "classic" })}>
            {@html icon("layers")}<span>Пайплайн</span>
          </button>
          <button type="button" class="ot-mode-btn" class:on={!classic} data-engine={lastLiveEngine} aria-pressed={!classic}
            onclick={() => classic && lastLiveEngine && onedit({ engine: lastLiveEngine })}>
            {@html icon("bolt")}<span>Живой</span>
          </button>
        </div>
      {:else}
        <div id="p-engine"></div>
      {/if}

      <div class="ot-bar-icons">
        <button type="button" id="p-web" class="ot-icon-pill" class:on={profile.web_search}
          title={profile.web_search ? "Поиск в интернете включён" : "Поиск в интернете выключен"}
          aria-label="Поиск в интернете" aria-pressed={profile.web_search}
          onclick={() => onedit({ web_search: !profile.web_search })}>
          {@html icon("globe")}
          {#if profile.web_search}<span class="ot-live-dot" aria-hidden="true"></span>{/if}
        </button>

        <div class="ot-stepper" title="Тишина до закрытия разговора">
          <span class="ot-step-ic" aria-hidden="true">{@html icon("clock")}</span>
          <button type="button" aria-label="Меньше времени тишины" onclick={() => stepIdle(-5)}>−</button>
          <span class="ot-step-val">{idle || 15}с</span>
          <input id="p-idle" type="number" min="2" max="60" step="1" class="sr-only" bind:value={idle} oninput={onchange} aria-label="Конец разговора, с">
          <button type="button" aria-label="Больше времени тишины" onclick={() => stepIdle(5)}>+</button>
        </div>
      </div>
    </div>
  {:else}
    <p class="note" id="p-no-engine">Установите и включите голосовой плагин в <a href="/connections/plugins">«Подключениях»</a>.</p>
  {/if}

  {#if engineReady && classic}
    <div class="ot-chain">
      <!-- 01 · STT -->
      <div class="ot-sat" class:open={openSat === "stt"} class:dim={openSat && openSat !== "stt"}>
        <button type="button" class="ot-sat-head" aria-expanded={openSat === "stt"}
          onclick={() => { openSat = openSat === "stt" ? "" : "stt"; }}>
          <span class="ot-icon-orb" aria-hidden="true">{@html icon("mic")}</span>
          <span class="ot-sat-meta">
            <span class="ot-sat-kicker">01 · Слух</span>
            <b title={draft.stt[sttKind] || "По умолчанию"}>{aliasModel(draft.stt[sttKind], findLabel(models.stt[sttKind], draft.stt[sttKind]))}</b>
          </span>
          <span class="ot-sat-tag">{shortProvider(profile.stt_engine, findLabel(providers.stt, profile.stt_engine))}</span>
          <span class="ot-sat-chev" aria-hidden="true">{@html icon("chevronDown")}</span>
        </button>

        {#if openSat === "stt"}
          <div class="ot-ribbon">
            <div class="ot-pills" role="group" aria-label="Провайдер STT">
              {#each providers.stt as [id, label] (id)}
                <button type="button" class="ot-pill" class:on={profile.stt_engine === id} title={label}
                  onclick={() => onedit({ stt_engine: id })}>
                  {shortProvider(id, label)}
                </button>
              {/each}
            </div>
            {#if sttKind === "custom"}
              <input id="p-stt-model-custom" type="text" maxlength="160" bind:value={draft.stt.custom} oninput={onchange}
                placeholder="Модель STT (по умолчанию)" autocomplete="off">
            {:else}
              <div class="ot-models" id="p-stt-engine">
                {#each models.stt[sttKind] || [] as [id, label] (id)}
                  <button type="button" class="ot-model-btn" class:on={draft.stt[sttKind] === id} title={label}
                    onclick={() => { draft.stt[sttKind] = id; onchange(); }}>
                    <span>{aliasModel(id, label)}</span>
                    {#if draft.stt[sttKind] === id}<span class="ot-ok-dot" aria-hidden="true"></span>{/if}
                  </button>
                {/each}
              </div>
            {/if}
          </div>
        {/if}
      </div>

      <div class="ot-wire" aria-hidden="true"></div>

      <!-- 02 · LLM -->
      <div class="ot-sat" class:open={openSat === "llm"} class:dim={openSat && openSat !== "llm"}>
        <button type="button" class="ot-sat-head" aria-expanded={openSat === "llm"}
          onclick={() => { openSat = openSat === "llm" ? "" : "llm"; }}>
          <span class="ot-icon-orb" aria-hidden="true">{@html icon("brain")}</span>
          <span class="ot-sat-meta">
            <span class="ot-sat-kicker">02 · Мысль</span>
            <b title={currentLlmModel || "Авто"}>{aliasModel(currentLlmModel, selectOptions.find((m) => m.id === currentLlmModel)?.name)}</b>
          </span>
          <span class="ot-sat-tag">{shortProvider(llmKey || resolvedProvider, findLabel(providers.llm, llmKey))}</span>
          <span class="ot-sat-chev" aria-hidden="true">{@html icon("chevronDown")}</span>
        </button>

        {#if openSat === "llm"}
          <div class="ot-ribbon" id="p-llm-model-box">
            <div class="ot-ribbon-top">
              <div class="ot-pills" role="group" aria-label="Провайдер LLM">
                {#each providers.llm as [id, label] (id)}
                  <button type="button" class="ot-pill" class:on={profile.llm_engine === id} title={label}
                    onclick={() => { customInputOpen = false; onedit({ llm_engine: id }); }}>
                    {shortProvider(id, label)}
                  </button>
                {/each}
              </div>
              <div class="ot-ribbon-actions">
                {#if selectOptions.length > 0}
                  <button type="button" class="ot-mini-ic" title={customInputOpen ? "Список моделей" : "Ввести ID вручную"}
                    aria-label={customInputOpen ? "Список моделей" : "Ввести ID вручную"}
                    onclick={() => { customInputOpen = !customInputOpen; }}>
                    {@html icon(customInputOpen ? "list" : "edit")}
                  </button>
                {/if}
                <button type="button" class="ot-mini-ic" title="Обновить список моделей"
                  aria-label="Обновить список моделей" disabled={modelsLoading}
                  onclick={() => void loadProviderModels(llmKey, true)}>
                  {@html icon("refresh")}
                </button>
              </div>
            </div>

            {#if selectOptions.length > 0 && !customInputOpen}
              <div class="ot-models" id="p-llm-engine">
                {#each selectOptions as item (item.id)}
                  <button type="button" class="ot-model-btn" class:on={currentLlmModel === item.id}
                    title={item.name && item.name !== item.id ? `${item.name} (${item.id})` : item.id}
                    onclick={() => {
                      llmModelsByProvider = { ...llmModelsByProvider, [llmKey]: item.id };
                      if (effectiveProvider === "chatgpt" || effectiveProvider === "openai") {
                        changeBackend(item.id);
                      } else {
                        onchange();
                      }
                    }}>
                    <span>{aliasModel(item.id, item.name)}</span>
                    {#if currentLlmModel === item.id}<span class="ot-ok-dot" aria-hidden="true"></span>{/if}
                  </button>
                {/each}
              </div>
            {:else}
              <input id="p-llm-model-custom" type="text" maxlength="160"
                value={currentLlmModel}
                oninput={(e) => {
                  llmModelsByProvider = { ...llmModelsByProvider, [llmKey]: e.currentTarget.value };
                  onchange();
                }}
                placeholder={llmPlaceholders[effectiveProvider] || "model-id"} autocomplete="off">
            {/if}

            {#if modelsLoading}
              <small class="ot-status">Обновляю…</small>
            {:else if modelsError}
              <small class="err">{modelsError}</small>
            {/if}

            {#if openAiModel}
              <div class="ot-sub-controls" id="p-openai-model-box">
                <div class="ot-pills" id="p-effort" role="group" aria-label="Глубина размышлений">
                  {#each efforts as option (option)}
                    <button type="button" class="ot-pill" data-v={option} class:on={option === effort} aria-pressed={option === effort}
                      onclick={() => { if (effort !== option) { effort = option; onchange(); } }}>
                      {effortLabels[option] || option}
                    </button>
                  {/each}
                </div>
                <button type="button" id="p-priority" class="ot-icon-pill" class:on={profile.priority}
                  title="Приоритетная быстрая очередь OpenAI" aria-label="Приоритет OpenAI" aria-pressed={profile.priority}
                  onclick={() => onedit({ priority: !profile.priority })}>
                  {@html icon("bolt")}
                </button>
              </div>
            {/if}
          </div>
        {/if}
      </div>

      <div class="ot-wire" aria-hidden="true"></div>

      <!-- 03 · TTS -->
      <div class="ot-sat" class:open={openSat === "tts"} class:dim={openSat && openSat !== "tts"}>
        <button type="button" class="ot-sat-head" aria-expanded={openSat === "tts"}
          onclick={() => { openSat = openSat === "tts" ? "" : "tts"; }}>
          <span class="ot-icon-orb" aria-hidden="true">{@html icon("voice")}</span>
          <span class="ot-sat-meta">
            <span class="ot-sat-kicker">03 · Речь</span>
            <b title={draft.tts[ttsKind] || "По умолчанию"}>{aliasModel(draft.tts[ttsKind], findLabel(models.tts[ttsKind], draft.tts[ttsKind]))}</b>
          </span>
          <span class="ot-sat-tag">{shortProvider(profile.tts_engine, findLabel(providers.tts, profile.tts_engine))}</span>
          <span class="ot-sat-chev" aria-hidden="true">{@html icon("chevronDown")}</span>
        </button>

        {#if openSat === "tts"}
          <div class="ot-ribbon">
            <div class="ot-pills" role="group" aria-label="Провайдер TTS">
              {#each providers.tts as [id, label] (id)}
                <button type="button" class="ot-pill" class:on={profile.tts_engine === id} title={label}
                  onclick={() => onedit({ tts_engine: id })}>
                  {shortProvider(id, label)}
                </button>
              {/each}
            </div>
            {#if ttsKind === "custom"}
              <input id="p-tts-model-custom" type="text" maxlength="160" bind:value={draft.tts.custom} oninput={onchange}
                placeholder="Модель TTS (по умолчанию)" autocomplete="off">
            {:else}
              <div class="ot-models" id="p-tts-engine">
                {#each models.tts[ttsKind] || [] as [id, label] (id)}
                  <button type="button" class="ot-model-btn" class:on={draft.tts[ttsKind] === id} title={label}
                    onclick={() => { draft.tts[ttsKind] = id; onchange(); }}>
                    <span>{aliasModel(id, label)}</span>
                    {#if draft.tts[ttsKind] === id}<span class="ot-ok-dot" aria-hidden="true"></span>{/if}
                  </button>
                {/each}
              </div>
            {/if}

            <div class="ot-fallback">
              <span class="ot-fb-ic" title="Резервный TTS" aria-hidden="true">{@html icon("shield")}</span>
              <div class="ot-pills" role="group" aria-label="Резервный TTS">
                <button type="button" class="ot-pill" class:on={!profile.tts_fallback_engine}
                  onclick={() => onedit({ tts_fallback_engine: "" })}>Выкл</button>
                {#each providers.tts as [id, label] (id)}
                  <button type="button" class="ot-pill" class:on={profile.tts_fallback_engine === id} title={label}
                    onclick={() => onedit({ tts_fallback_engine: id })}>
                    {shortProvider(id, label)}
                  </button>
                {/each}
              </div>
            </div>
          </div>
        {/if}
      </div>
    </div>
  {:else if engineReady && !classic}
    <div class="ot-live">
      <div class="ot-pills" role="group" aria-label="Живой движок">
        {#each liveEngines as { id, name, description } (id)}
          <button type="button" class="ot-pill" class:on={profile.engine === id} data-engine={id} title={description}
            aria-pressed={profile.engine === id} onclick={() => profile.engine !== id && onedit({ engine: id })}>
            {shortEngine(id, name)}
          </button>
        {/each}
      </div>

      {#if profile.engine === "eleven_realtime"}
        <div class="ot-models">
          {#each models.realtime as [id, label] (id)}
            <button type="button" class="ot-model-btn" class:on={draft.realtime === id} title={label}
              onclick={() => { draft.realtime = id; onchange(); }}>
              <span>{aliasModel(id, label)}</span>
              {#if draft.realtime === id}<span class="ot-ok-dot" aria-hidden="true"></span>{/if}
            </button>
          {/each}
        </div>
      {:else if profile.engine === "gemini"}
        <div class="gm-list" id="p-gmodels" role="group" aria-label="Модели Gemini">
          {#each models.geminiInfo as item (item.id)}
            {@const idx = (draft.geminiModels || []).indexOf(item.id)}
            {@const checked = idx >= 0}
            {@const sole = checked && (draft.geminiModels || []).length <= 1}
            {@const poolInfo = geminiPoolById[item.id]}
            {@const stCls = !poolInfo || !poolInfo.total_keys ? "" : poolInfo.free_keys === poolInfo.total_keys ? "ok" : poolInfo.free_keys > 0 ? "warn" : "bad"}
            <label class={["sw hu gm-item", { on: checked }]} title={item.note || item.id}>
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
                  {aliasModel(item.id, item.name)}
                  {#if idx === 0}<span class="gm-tag primary">1</span>
                  {:else if idx > 0}<span class="gm-tag">#{idx + 1}</span>{/if}
                  {#if poolInfo && poolInfo.total_keys > 0}
                    <span class={["gm-st", stCls]}>{poolInfo.label}</span>
                  {/if}
                </b>
              </span>
            </label>
          {/each}
        </div>
      {/if}

      {#if openAiModel}
        <div class="ot-sub-controls" id="p-openai-model-box">
          {#if showLiveBackendPicker}
            <div class="ot-models">
              {#each models.backend as [id, label] (id)}
                <button type="button" class="ot-model-btn" class:on={draft.backend === id} title={label}
                  onclick={() => changeBackend(id)}>
                  <span>{aliasModel(id, label)}</span>
                  {#if draft.backend === id}<span class="ot-ok-dot" aria-hidden="true"></span>{/if}
                </button>
              {/each}
            </div>
          {/if}
          <div class="ot-pills" id="p-effort" role="group" aria-label="Глубина размышлений">
            {#each efforts as option (option)}
              <button type="button" class="ot-pill" data-v={option} class:on={option === effort} aria-pressed={option === effort}
                onclick={() => { if (effort !== option) { effort = option; onchange(); } }}>
                {effortLabels[option] || option}
              </button>
            {/each}
          </div>
        </div>
      {/if}

      {#if providers.text.length}
        <div class="ot-fallback">
          <span class="ot-fb-ic" title="Текстовая модель из плагина" aria-hidden="true">{@html icon("brain")}</span>
          <div class="ot-pills">
            <button type="button" class="ot-pill" class:on={!profile.llm_plugin} onclick={() => onedit({ llm_plugin: "" })}>Авто</button>
            {#each providers.text as [id, label] (id)}
              <button type="button" class="ot-pill" class:on={profile.llm_plugin === id} title={label}
                onclick={() => onedit({ llm_plugin: id })}>{shortProvider(id, label)}</button>
            {/each}
          </div>
        </div>
      {/if}
    </div>
  {/if}

  {#if engineReady && ttsProvider === "elevenlabs"}
    <div class="ot-el-bar" id="p-el-voices-bar">
      <button class="ot-pill" id="p-el-refresh" type="button" onclick={onrefreshvoices}>
        {@html icon("refresh")} ElevenLabs
      </button>
    </div>
  {/if}
</section>
