<script>
  import { onMount, untrack } from "svelte";
  import { goto } from "$app/navigation";
  import AssistantsNav from "#components/Shell/AssistantsNav.svelte";
  import AvatarModel3D from "#components/AvatarOrb3D/AvatarModel3D.svelte";
  import { onAvatar3DChange, resolveAvatar3DMeta } from "#helpers/avatar3d.js";
  import { api, icon, setDirty, toast } from "#helpers/core.js";
  import { refreshRoute, reload, S } from "#state/panelState.js";
  import { profilePath } from "#helpers/paths.js";
  import { createProfile, profilePayload } from "./profileDraft.js";
  import { availableEngines } from "./ProfileBrain/options.js";
  import ProfileBasics from "./ProfileBasics/ProfileBasics.svelte";
  import ProfileBrain from "./ProfileBrain/ProfileBrain.svelte";
  import ProfileLighting from "./ProfileLighting/ProfileLighting.svelte";
  import ProfileVoice from "./ProfileVoice/ProfileVoice.svelte";

  let { base, isNew } = $props();
  const initial = createProfile(untrack(() => base), S);
  const active = initial.id === S.active;
  const engines = availableEngines();
  const controller = new AbortController();
  const { signal } = controller;
  let profile = $state({ ...initial, led: { ...initial.led } });
  let savedName = $state(initial.name);
  let promptText = $state(untrack(() => (S.prompts || []).find((p) => p.id === initial.prompt)?.text || ""));
  let promptEdited = $state(false);
  let dirty = $state(false);
  let working = $state("");
  let confirmDelete = $state(false);
  let openNode = $state(isNew ? "persona" : "");
  let revision = 0;
  let basics = $state();
  let brain = $state();
  let voice = $state();
  let avatar3dTick = $state(0);
  let previewFailed = $state(false);
  let preview3d = $derived.by(() => {
    void avatar3dTick;
    return resolveAvatar3DMeta(profile);
  });

  onMount(() => {
    return onAvatar3DChange((pid) => {
      if (!pid || pid === profile.id) {
        previewFailed = false;
        avatar3dTick += 1;
      }
    });
  });
  let ttsProvider = $derived(profile.engine === "classic" ? profile.tts_engine : profile.engine === "eleven_realtime" ? "elevenlabs" : profile.engine);
  let engineReady = $derived(engines.some(({ id }) => id === profile.engine));
  let initialLetter = $derived((profile.name || "?").trim()[0] || "?");
  let arcTagline = $derived.by(() => {
    const raw = (profile.tagline || "").trim();
    if (!raw) return "";
    return raw.length > 38 ? raw.slice(0, 37).trimEnd() + "…" : raw;
  });
  let llmSummary = $derived.by(() => {
    if (profile.engine === "classic") {
      const map = { ollama: "Локальный ИИ", openai: "OpenAI", chatgpt: "ChatGPT", gemini: "Google Gemini", grok: "xAI Grok" };
      const k = profile.llm_engine || profile.llm_plugin || "";
      return map[k] || k || "Авто";
    }
    return ({ openai: "GPT-Live", live: "GPT-Live", gemini: "Gemini Live", chatgpt: "ChatGPT Live", grok: "Grok Voice", eleven_realtime: "ElevenLabs Live" })[profile.engine] || "Голосовой движок";
  });
  let voiceSummary = $derived(`${profile.volume ?? 85}% · ${Number(profile.tts_speed || 1).toFixed(1)}x`);
  let ledEnabled = $derived(S.settings.led?.enabled !== false);
  let wingSide = $derived(openNode === "persona" || openNode === "voice" ? "left" : openNode ? "right" : "");
  const NODE_TITLES = {
    persona: "Образ и характер",
    brain: "Интеллект",
    voice: "Голос",
    lighting: "Подсветка",
  };
  const NODE_ICONS = {
    persona: "sparkles",
    brain: "cpu",
    voice: "voice",
    lighting: "sun",
  };
  const NODE_ORDER = ["persona", "brain", "voice", "lighting"];

  onMount(() => () => controller.abort());

  $effect(() => {
    const section = voice;
    const engine = profile.engine;
    const provider = ttsProvider;
    const ready = engineReady;
    if (section) untrack(() => section.configure(engine, provider, ready, engines.length > 0));
  });

  function mark() {
    revision++;
    dirty = true;
    setDirty(true);
  }

  function clearDirty() {
    dirty = false;
    setDirty(false);
  }

  function edit(changes, edited = true) {
    Object.assign(profile, changes);
    if (edited) mark();
  }

  function editLighting(changes) {
    Object.assign(profile.led, changes);
    mark();
  }

  function editPromptText(nextText) {
    promptText = nextText;
    promptEdited = true;
    mark();
  }

  function previewModels(engine) {
    const models = brain.getValues();
    if (engine === "classic") return { mode: "classic", tts_engine: profile.tts_engine, tts_model: models.tts };
    return { tts_model: "", live_model: models.live };
  }

  async function run(action, task) {
    if (working) return;
    working = action;
    try {
      await task();
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      working = "";
    }
  }

  function save() {
    return run("save", async () => {
      const trimmedName = profile.name.trim();
      const trimmedPrompt = promptText.trim();
      if (!trimmedName) throw new Error("Укажите имя ассистента");
      // Сначала валидируем профиль (profilePayload может бросить ошибку), чтобы не создавать висячий промпт.
      const draftPayload = profilePayload($state.snapshot(profile), brain.getValues());
      if (trimmedPrompt && (promptEdited || isNew)) {
        const sharedByOther = Boolean(
          profile.prompt && (S.profiles || []).some((item) => item.id !== profile.id && item.prompt === profile.prompt),
        );
        const promptExists = Boolean(profile.prompt && (S.prompts || []).some((item) => item.id === profile.prompt));
        const targetPromptId = !isNew && promptExists && !sharedByOther ? profile.prompt : "";
        const res = await api("PUT", "/api/prompt", {
          id: targetPromptId,
          name: trimmedName,
          text: trimmedPrompt,
        }, { signal });
        if (res?.id) {
          profile.prompt = res.id;
          draftPayload.prompt = res.id;
        }
      }
      const payload = draftPayload;
      const savedRevision = revision;
      const { id } = await api("PUT", "/api/profile", payload, { signal });
      await reload();
      if (signal.aborted) return;
      promptEdited = false;
      toast("Сохранено");
      if (isNew) {
        clearDirty();
        await goto(profilePath(id));
        return;
      }
      const stored = S.profiles.find((item) => item.id === id);
      const unchanged = revision === savedRevision;
      if (stored) {
        savedName = stored.name;
        basics?.updateSavedName(stored.name, unchanged);
      }
      if (unchanged) {
        if (stored) {
          profile.name = stored.name;
          brain.updateIdle(stored.idle_s);
        }
        clearDirty();
      }
    });
  }

  function activate() {
    return run("activate", async () => {
      await api("POST", "/api/active", { id: profile.id }, { signal });
      await reload();
      if (signal.aborted) return;
      toast(`Теперь отвечает «${profile.name}»`);
      refreshRoute();
    });
  }

  function remove() {
    confirmDelete = false;
    return run("delete", async () => {
      await api("DELETE", "/api/profile?id=" + encodeURIComponent(profile.id), undefined, { signal });
      await reload();
      if (signal.aborted) return;
      clearDirty();
      toast("Удалено");
      await goto("/", { replaceState: true });
    });
  }
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape" && openNode && !isNew) openNode = ""; }} />

<AssistantsNav current={isNew ? "p:new" : "p:" + initial.id} />

<div class="forge-layout" class:editing={Boolean(openNode)} class:side-left={wingSide === "left"} class:side-right={wingSide === "right"}>
  <svg class="ot-fan-rays right" class:show={wingSide === "right"} viewBox="0 0 1120 620" preserveAspectRatio="none" aria-hidden="true">
    {#if openNode === "brain"}
      <path d="M 330 310 C 390 310, 392 175, 446 175" class="ot-ray-live" />
      <path d="M 330 310 C 385 310, 398 290, 446 290" class="ot-ray-live ot-ray-strong" />
      <path d="M 330 310 C 390 310, 392 405, 446 405" class="ot-ray-live" />
    {:else}
      <path d="M 330 310 C 385 310, 405 310, 456 310" class="ot-ray-live ot-ray-strong" />
    {/if}
  </svg>
  <svg class="ot-fan-rays left" class:show={wingSide === "left"} viewBox="0 0 1120 620" preserveAspectRatio="none" aria-hidden="true">
    <path d="M 790 310 C 735 310, 715 310, 664 310" class="ot-ray-live ot-ray-strong" />
  </svg>
  <section class="forge-stage" aria-label="Сборка ассистента">
    <svg class="forge-rays" viewBox="0 0 760 520" preserveAspectRatio="none" aria-hidden="true">
      <line x1="380" y1="260" x2="128" y2="108" stroke="rgba(217,155,112,0.28)" stroke-dasharray="4 6" />
      <line x1="380" y1="260" x2="632" y2="108" stroke="rgba(217,155,112,0.28)" stroke-dasharray="4 6" />
      <line x1="380" y1="260" x2="128" y2="412" stroke="rgba(217,155,112,0.28)" stroke-dasharray="4 6" />
      <line x1="380" y1="260" x2="632" y2="412" stroke="rgba(217,155,112,0.28)" stroke-dasharray="4 6" />
    </svg>

    <div class="forge-orb-core">
      <div class="forge-sphere-wrap" class:interactive={!isNew && Boolean(openNode) && !preview3d?.enabled}>
        {#if arcTagline}
          <svg class="forge-astrolabe-svg" viewBox="0 0 232 232" aria-hidden="true">
            <defs>
              <path id="forge-tagline-arc" d="M 18,116 A 98,98 0 1,1 214,116" />
            </defs>
            <text class="forge-astrolabe-text">
              <textPath href="#forge-tagline-arc" startOffset="50%" text-anchor="middle">{arcTagline.toUpperCase()}</textPath>
            </text>
          </svg>
        {/if}
        {#if preview3d?.enabled && !previewFailed}
          <div id="pav" class="persona-orb-stage persona-stage-3d" class:active={active}>
            <span class="persona-orb-ring" aria-hidden="true"></span>
            <div class="forge-stage-3d">
              {#key `${profile.id}:${preview3d.url || ""}:${preview3d.updatedAt || 0}`}
                <AvatarModel3D
                  {profile}
                  orbState="idle"
                  size={240}
                  meta={preview3d}
                  roam={false}
                  onerror={() => { previewFailed = true; }}
                />
              {/key}
            </div>
          </div>
        {:else}
          <span id="pav" class="persona-orb-stage" class:active={active}>
            <span class="persona-orb-ring" aria-hidden="true"></span>
            <span class={"persona-orb-sphere c" + (profile.color || 1)}>
              {#if profile.avatar}
                <img class="persona-cover-img" src={profile.avatar} alt={profile.name || savedName} />
              {:else}
                <span class="persona-monogram" aria-hidden="true">{initialLetter}</span>
              {/if}
              <span class="orb3d-glass-dome" aria-hidden="true"></span>
            </span>
          </span>
        {/if}
        {#if !isNew && openNode && !(preview3d?.enabled && !previewFailed)}
          <button type="button" class="forge-sphere-hit" title="Ко всем аспектам"
            aria-label="Вернуться ко всем аспектам" onclick={() => { openNode = ""; }}></button>
        {/if}
      </div>

      <div class="forge-orb-below">
        <div class="forge-identity">
          <h1>{profile.name || (isNew ? "Новый ассистент" : savedName)}</h1>
          <p class="forge-status">
            {#if isNew}
              <span>Профиль ассистента</span>
            {:else if active}
              <span class="sdot ok"></span><span>Активен</span>
            {:else}
              <span>Не активен</span>
            {/if}
          </p>
          {#if !isNew}
            <span class="forge-hint" class:hidden-fade={Boolean(openNode)} aria-hidden={Boolean(openNode)}>Нажми на любой узел вокруг сферы</span>
          {/if}
        </div>

        <div class="forge-orbit-dock" class:show={Boolean(openNode)} role="navigation" aria-label="Переключение аспектов" aria-hidden={!openNode}>
          {#if !isNew}
            <button type="button" class="forge-dock-btn" tabindex={openNode ? 0 : -1} title="Все аспекты" aria-label="Все аспекты" onclick={() => { openNode = ""; }}>
              {@html icon("left")}
            </button>
          {/if}
          {#each NODE_ORDER as nodeKey (nodeKey)}
            <button type="button" class="forge-dock-btn" tabindex={openNode ? 0 : -1} class:on={openNode === nodeKey}
              title={NODE_TITLES[nodeKey]} aria-label={NODE_TITLES[nodeKey]} aria-pressed={openNode === nodeKey}
              onclick={() => { openNode = nodeKey; }}>
              {@html icon(NODE_ICONS[nodeKey])}
            </button>
          {/each}
        </div>

        {#if !isNew && !active}
          <div class="forge-actions">
            <button class="btn sm" type="button" id="p-activate" disabled={Boolean(working)} onclick={activate}
              data-tip="Этот ассистент будет отвечать на «Джарвис»">{@html icon("check")}Сделать активным</button>
            {#if confirmDelete}
              <div class="inline-confirm" role="alert">
                <span>Удалить «{profile.name}»?</span>
                <button class="btn danger sm" type="button" id="p-del-confirm" disabled={Boolean(working)} onclick={remove}>
                  {@html icon("check")}Удалить
                </button>
                <button class="btn ghost sm" type="button" disabled={Boolean(working)} onclick={() => { confirmDelete = false; }}>
                  {@html icon("x")}Отмена
                </button>
              </div>
            {:else}
              <button class="btn sm ghost danger" type="button" id="p-del" disabled={Boolean(working)} onclick={() => { confirmDelete = true; }}>{@html icon("trash")}Удалить</button>
            {/if}
          </div>
        {/if}
      </div>
    </div>

    <div class="forge-nodes-list" role="tablist" aria-label="Аспекты ассистента">
      <button type="button" role="tab" aria-selected={openNode === "persona"} class="forge-node n-tl" class:on={openNode === "persona"} onclick={() => { openNode = openNode === "persona" && !isNew ? "" : "persona"; }}>
        <span class="forge-node-ic">{@html icon("sparkles")}</span>
        <span class="forge-node-txt"><b>Образ и характер</b><small>{profile.tagline || "Имя, фото, промпт"}</small></span>
      </button>
      <button type="button" role="tab" aria-selected={openNode === "brain"} class="forge-node n-tr" class:on={openNode === "brain"} onclick={() => { openNode = openNode === "brain" && !isNew ? "" : "brain"; }}>
        <span class="forge-node-ic">{@html icon("cpu")}</span>
        <span class="forge-node-txt"><b>Интеллект</b><small>{llmSummary}</small></span>
      </button>
      <button type="button" role="tab" aria-selected={openNode === "voice"} class="forge-node n-bl" class:on={openNode === "voice"} onclick={() => { openNode = openNode === "voice" && !isNew ? "" : "voice"; }}>
        <span class="forge-node-ic">{@html icon("voice")}</span>
        <span class="forge-node-txt"><b>Голос</b><small>{voiceSummary}</small></span>
      </button>
      <button type="button" role="tab" aria-selected={openNode === "lighting"} class="forge-node n-br" class:on={openNode === "lighting"} onclick={() => { openNode = openNode === "lighting" && !isNew ? "" : "lighting"; }}>
        <span class="forge-node-ic">{@html icon("sun")}</span>
        <span class="forge-node-txt">
          <b>Подсветка</b>
          <small class="forge-led-sub">
            {#if ledEnabled && profile.led?.color}
              <span class="forge-led-dot" style:background={profile.led.color} style:box-shadow={`0 0 6px ${profile.led.color}`}></span>
            {/if}
            <span>{ledEnabled ? "LED-кольцо" : "Выкл"}</span>
          </small>
        </span>
      </button>
    </div>
  </section>

  <button
    type="button"
    class="forge-backdrop"
    class:show={Boolean(openNode) && !isNew}
    aria-label="Закрыть панель"
    onclick={() => { openNode = ""; }}
  ></button>

  <aside class="forge-wing left" class:open={wingSide === "left"} aria-hidden={wingSide !== "left"} aria-label={wingSide === "left" ? NODE_TITLES[openNode] : "Редактор"}>
    <header class="forge-wing-head">
      <div class="forge-wing-title">
        <span class="forge-wing-ic">{@html icon(openNode === "voice" ? "voice" : "sparkles")}</span>
        <h2>{openNode === "voice" ? NODE_TITLES.voice : NODE_TITLES.persona}</h2>
      </div>
      {#if !isNew}
        <button type="button" class="ib" aria-label="Свернуть панель" title="Ко всем аспектам" onclick={() => { openNode = ""; }}>
          {@html icon("x")}
        </button>
      {/if}
    </header>
    <div class="forge-wing-body">
      <div class:hidden={openNode !== "persona"}>
        <ProfileBasics bind:this={basics} initial={{
          id: initial.id,
          name: initial.name,
          tagline: initial.tagline,
          avatar: initial.avatar,
          avatar_3d_url: initial.avatar_3d_url || "",
          avatar_3d_frame: initial.avatar_3d_frame || "",
          avatar_3d_toon: initial.avatar_3d_toon !== false,
          avatar_3d_roam: initial.avatar_3d_roam !== false,
          color: initial.color,
          prompt: initial.prompt,
          wake_profile: initial.wake_profile || "",
          reply_style: initial.reply_style || "",
        }} {promptText} onedit={edit} onprompt={editPromptText} />
      </div>
      <div class:hidden={openNode !== "voice"}>
        <ProfileVoice bind:this={voice} initial={{
          voice: initial.voice, ttsVoice: initial.tts_voice,
          ttsProvider: initial.engine === "eleven_realtime" ? "elevenlabs" : initial.tts_engine,
          volume: initial.volume,
          ttsSpeed: initial.tts_speed || 1.0,
        }} onedit={edit} {previewModels} />
      </div>
    </div>
  </aside>

  <aside class="forge-wing right" class:open={wingSide === "right"} aria-hidden={wingSide !== "right"} aria-label={wingSide === "right" ? NODE_TITLES[openNode] : "Редактор"}>
    <header class="forge-wing-head">
      <div class="forge-wing-title">
        <span class="forge-wing-ic">{@html icon(openNode === "lighting" ? "sun" : "cpu")}</span>
        <h2>{openNode === "lighting" ? NODE_TITLES.lighting : NODE_TITLES.brain}</h2>
      </div>
      {#if !isNew}
        <button type="button" class="ib" aria-label="Свернуть панель" title="Ко всем аспектам" onclick={() => { openNode = ""; }}>
          {@html icon("x")}
        </button>
      {/if}
    </header>
    <div class="forge-wing-body">
      <div class:hidden={openNode !== "brain"}>
        <ProfileBrain bind:this={brain} {initial} {profile} {engines} {ttsProvider} {engineReady}
          onedit={edit} onchange={mark} onrefreshvoices={() => voice?.refreshEleven()} />
      </div>
      <div class:hidden={openNode !== "lighting"}>
        <ProfileLighting initial={initial.led} previewAvailable={Boolean(S.speaker.leds)}
          globallyEnabled={S.settings.led?.enabled !== false} onedit={editLighting} />
      </div>
    </div>
  </aside>
</div>

{#if dirty || isNew}
  <div class="savebar savebar-pill" role="region" aria-label="Сохранение изменений">
    {#if dirty && !isNew}
      <span class="savebar-dot" aria-hidden="true"></span>
      <span class="dirty" id="dirty">Есть изменения</span>
    {/if}
    <button class="btn sm primary" type="button" id="p-save" disabled={Boolean(working)} onclick={save}>
      {@html icon(isNew ? "plus" : "save")}{isNew ? "Создать" : "Сохранить"}
    </button>
  </div>
{/if}

<style>
  .persona-stage-3d {
    position: relative;
    width: 280px;
    height: 340px;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .persona-stage-3d .persona-orb-ring {
    width: 210px;
    height: 210px;
    top: 44%;
    left: 50%;
    transform: translate(-50%, -50%);
    opacity: 0.65;
  }
  .forge-stage-3d {
    position: relative;
    z-index: 3;
    width: 280px;
    height: 340px;
    overflow: hidden;
    -webkit-mask-image: linear-gradient(to bottom, #000 0%, #000 84%, transparent 100%);
    mask-image: linear-gradient(to bottom, #000 0%, #000 84%, transparent 100%);
  }
</style>
