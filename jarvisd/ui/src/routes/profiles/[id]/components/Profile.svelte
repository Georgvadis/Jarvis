<script>
  import { onMount, untrack } from "svelte";
  import { goto } from "$app/navigation";
  import AvatarModel3D from "#components/AvatarOrb3D/AvatarModel3D.svelte";
  import { onAvatar3DChange, resolveAvatar3DMeta } from "#helpers/avatar3d.js";
  import { api, icon, setDirty, toast } from "#helpers/core.js";
  import { refreshRoute, reload, S } from "#state/panelState.js";
  import { profilePath } from "#helpers/paths.js";
  import { createProfile, profilePayload } from "./profileDraft.js";
  import { availableEngines } from "./ProfileBrain/options.js";
  import ProfileBasics from "./ProfileBasics/ProfileBasics.svelte";
  import Profile3D from "./Profile3D/Profile3D.svelte";
  import ProfileBrain from "./ProfileBrain/ProfileBrain.svelte";
  import ProfileLighting from "./ProfileLighting/ProfileLighting.svelte";
  import ProfileVoice from "./ProfileVoice/ProfileVoice.svelte";

  const COLOR_RGB = {
    1: "217 155 112",
    2: "148 214 176",
    3: "226 184 109",
    4: "235 158 150",
    5: "156 196 242",
    6: "192 174 236",
  };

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
  let activeTab = $state("persona"); // persona | model | voice | brain | lighting
  let camFrame = $state(untrack(() => initial.avatar_3d_frame || resolveAvatar3DMeta(initial)?.frame || "waist")); // portrait | waist | full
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

  let ttsProvider = $derived(
    profile.engine === "classic"
      ? profile.tts_engine
      : profile.engine === "eleven_realtime"
        ? "elevenlabs"
        : profile.engine
  );
  let engineReady = $derived(engines.some(({ id }) => id === profile.engine));
  let initialLetter = $derived(((profile.name || "?").trim()[0] || "?").toUpperCase());
  let ledEnabled = $derived(S.settings.led?.enabled !== false);
  let ledHex = $derived.by(() => {
    const raw = String(profile.led?.color || "").trim();
    return /^#[a-f\d]{6}$/i.test(raw) ? raw : "";
  });
  let heroRgb = $derived.by(() => {
    if (ledHex) {
      const n = parseInt(ledHex.slice(1), 16);
      return `${(n >> 16) & 255} ${(n >> 8) & 255} ${n & 255}`;
    }
    return COLOR_RGB[Number(profile.color || 1)] || COLOR_RGB[1];
  });
  let roleLine = $derived((profile.tagline || "").trim());

  onMount(() => {
    const off = onAvatar3DChange((pid) => {
      if (!pid || pid === profile.id) {
        previewFailed = false;
        avatar3dTick += 1;
      }
    });
    return () => {
      off();
      controller.abort();
    };
  });

  $effect(() => {
    const section = voice;
    const engine = profile.engine;
    const provider = ttsProvider;
    const ready = engineReady;
    if (section) untrack(() => section.configure(engine, provider, ready, engines.length > 0));
  });

  function selectTab(tab) {
    activeTab = tab;
    if (tab === "voice") camFrame = "portrait";
    else if (tab === "brain") camFrame = "waist";
    else if (tab === "model" && profile.avatar_3d_frame) camFrame = profile.avatar_3d_frame;
  }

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
      await goto("/assistants", { replaceState: true });
    });
  }
</script>

<div class="game-studio" style:--hero-rgb={heroRgb}>
  <!-- Левая сцена: живой 3D-персонаж или портрет с наездом камеры и LED-кольцом -->
  <section class="gs-stage" aria-label="Предпросмотр персонажа">
    <div class="gs-rim-glow" aria-hidden="true"></div>

    <div class="gs-rig" class:frame-head={camFrame === "portrait"} class:frame-waist={camFrame === "waist"} class:frame-full={camFrame === "full"}>
      {#if preview3d?.enabled && !previewFailed}
        <div class="gs-model-wrap">
          {#key `${profile.id}:${preview3d.url || ""}:${preview3d.updatedAt || 0}`}
            <AvatarModel3D
              {profile}
              orbState="idle"
              size={520}
              meta={{ ...preview3d, frame: camFrame }}
              roam={false}
              fullStage={true}
              onerror={() => { previewFailed = true; }}
            />
          {/key}
        </div>
      {:else}
        <div class="gs-portrait">
          {#if profile.avatar}
            <img class="gs-portrait-img" src={profile.avatar} alt={profile.name || savedName} />
          {:else}
            <span class="gs-portrait-mono" aria-hidden="true">{initialLetter}</span>
          {/if}
        </div>
      {/if}
    </div>

    <div class="gs-cam-bar" role="group" aria-label="Ракурс камеры">
      <button type="button" class="gs-cam-btn" class:on={camFrame === "portrait"} onclick={() => { camFrame = "portrait"; }}>Лицо</button>
      <button type="button" class="gs-cam-btn" class:on={camFrame === "waist"} onclick={() => { camFrame = "waist"; }}>Пояс</button>
      <button type="button" class="gs-cam-btn" class:on={camFrame === "full"} onclick={() => { camFrame = "full"; }}>Рост</button>
    </div>
  </section>

  <!-- Правая колонка: минималистичный инспектор снаряжения персонажа -->
  <aside class="gs-inspector" aria-label="Настройка ассистента">
    <header class="gs-head">
      <div class="gs-head-top">
        <a class="gs-back" href="/assistants">← Все ассистенты</a>
        {#if !isNew}
          {#if confirmDelete}
            <div class="gs-confirm" role="alert">
              <span>Удалить?</span>
              <button type="button" class="gs-act-link danger" id="p-del-confirm" disabled={Boolean(working)} onclick={remove}>Да</button>
              <button type="button" class="gs-act-link" disabled={Boolean(working)} onclick={() => { confirmDelete = false; }}>Нет</button>
            </div>
          {:else}
            <button type="button" class="gs-act-link danger" id="p-del" disabled={Boolean(working)} onclick={() => { confirmDelete = true; }}>Удалить</button>
          {/if}
        {/if}
      </div>

      <div class="gs-title-row">
        <input
          id="p-name"
          class="gs-name-input"
          type="text"
          maxlength="40"
          value={profile.name}
          placeholder={isNew ? "Новый герой" : "Имя персонажа"}
          aria-label="Имя ассистента"
          oninput={(e) => edit("name", e.currentTarget.value)}
        />
        {#if !isNew}
          {#if active}
            <span class="gs-active-pill"><span class="gs-dot" aria-hidden="true"></span>Активен</span>
          {:else}
            <button type="button" class="gs-act-link primary" id="p-activate" disabled={Boolean(working)} onclick={activate}>
              Активировать
            </button>
          {/if}
        {/if}
      </div>
      <input
        id="p-tagline"
        class="gs-role-input"
        type="text"
        maxlength="120"
        value={profile.tagline || ""}
        placeholder="Роль · откуда персонаж"
        aria-label="Короткое описание"
        oninput={(e) => edit("tagline", e.currentTarget.value)}
      />
    </header>

    <nav class="gs-tabs" role="tablist" aria-label="Разделы настройки">
      <button type="button" role="tab" aria-selected={activeTab === "persona"} class="gs-tab" class:on={activeTab === "persona"} onclick={() => selectTab("persona")}>Личность</button>
      <button type="button" role="tab" aria-selected={activeTab === "model"} class="gs-tab" class:on={activeTab === "model"} onclick={() => selectTab("model")}>3D</button>
      <button type="button" role="tab" aria-selected={activeTab === "voice"} class="gs-tab" class:on={activeTab === "voice"} onclick={() => selectTab("voice")}>Голос</button>
      <button type="button" role="tab" aria-selected={activeTab === "brain"} class="gs-tab" class:on={activeTab === "brain"} onclick={() => selectTab("brain")}>Разум</button>
      <button type="button" role="tab" aria-selected={activeTab === "lighting"} class="gs-tab" class:on={activeTab === "lighting"} onclick={() => selectTab("lighting")}>Свет</button>
    </nav>

    <div class="gs-body thin-scroll">
      <div class:hidden={activeTab !== "persona"}>
        <ProfileBasics bind:this={basics} initial={{
          id: initial.id,
          name: initial.name,
          tagline: initial.tagline,
          avatar: initial.avatar,
          color: initial.color,
          prompt: initial.prompt,
          wake_profile: initial.wake_profile || "",
          reply_style: initial.reply_style || "",
        }} {promptText} onedit={edit} onprompt={editPromptText} />
      </div>
      <div class:hidden={activeTab !== "model"}>
        {#if initial.id || profile.id}
          <Profile3D
            initial={{
              id: profile.id || initial.id,
              avatar_3d_url: profile.avatar_3d_url || "",
              avatar_3d_frame: profile.avatar_3d_frame || "",
              avatar_3d_toon: profile.avatar_3d_toon !== false,
              avatar_3d_roam: profile.avatar_3d_roam !== false,
            }}
            onedit={edit}
            onFrameChange={(frame) => { camFrame = frame; }}
          />
        {:else}
          <p class="gs-empty-note">Сначала сохраните персонажа, чтобы загрузить 3D-модель.</p>
        {/if}
      </div>
      <div class:hidden={activeTab !== "voice"}>
        <ProfileVoice bind:this={voice} initial={{
          voice: initial.voice, ttsVoice: initial.tts_voice,
          ttsProvider: initial.engine === "eleven_realtime" ? "elevenlabs" : initial.tts_engine,
          volume: initial.volume,
          ttsSpeed: initial.tts_speed || 1.0,
        }} onedit={edit} {previewModels} />
      </div>
      <div class:hidden={activeTab !== "brain"}>
        <ProfileBrain bind:this={brain} {initial} {profile} {engines} {ttsProvider} {engineReady}
          onedit={edit} onchange={mark} onrefreshvoices={() => voice?.refreshEleven()} />
      </div>
      <div class:hidden={activeTab !== "lighting"}>
        <ProfileLighting initial={initial.led} previewAvailable={Boolean(S.speaker.leds)}
          globallyEnabled={S.settings.led?.enabled !== false} onedit={editLighting} />
      </div>
    </div>

    <footer class="gs-footer" role="region" aria-label="Сохранение изменений">
      <span class="gs-dirty-wrap">
        {#if dirty && !isNew}
          <span class="gs-dot" aria-hidden="true"></span>
          <span id="dirty">Есть изменения</span>
        {/if}
      </span>
      <button class="gs-save-btn" type="button" id="p-save" disabled={Boolean(working) || (!dirty && !isNew)} onclick={save}>
        {@html icon(isNew ? "plus" : "save")}
        <span>{isNew ? "Создать" : "Сохранить"}</span>
      </button>
    </footer>
  </aside>
</div>

<style>
  .game-studio {
    position: fixed;
    inset: 0;
    display: grid;
    grid-template-columns: 1fr min(440px, 44vw);
    overflow: hidden;
    background: var(--bg-window);
    color: var(--fg-primary);
  }

  /* Left: Turntable character stage */
  .gs-stage {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    overflow: hidden;
    user-select: none;
  }
  .gs-rim-glow {
    position: absolute;
    inset: 0;
    pointer-events: none;
    background:
      radial-gradient(560px 540px at 50% 44%, rgba(var(--hero-rgb) / 0.16) 0%, transparent 66%),
      radial-gradient(660px 220px at 50% 80%, rgba(var(--hero-rgb) / 0.18) 0%, transparent 72%);
    transition: background 420ms cubic-bezier(0.22, 1, 0.36, 1);
  }

  .gs-rig {
    position: relative;
    width: 100%;
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    transition: transform 420ms cubic-bezier(0.22, 1, 0.36, 1);
    z-index: 4;
  }
  .gs-model-wrap {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .gs-model-wrap :global(.avatar3d-stage),
  .gs-model-wrap :global(canvas) {
    width: 100% !important;
    height: 100% !important;
    max-width: none !important;
    max-height: none !important;
  }
  .gs-portrait {
    position: relative;
    width: min(280px, 34vw);
    aspect-ratio: 3 / 4;
    border-radius: 14px;
    overflow: hidden;
    display: grid;
    place-items: center;
    background:
      radial-gradient(circle at 30% 22%, rgba(var(--hero-rgb) / 0.65) 0%, transparent 56%),
      linear-gradient(160deg, rgba(var(--hero-rgb) / 0.24) 0%, rgba(20, 18, 16, 0.94) 88%);
    box-shadow:
      0 28px 68px -24px rgba(0, 0, 0, 0.72),
      0 0 0 1px rgba(var(--hero-rgb) / 0.34);
    transition: transform 420ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  .gs-rig.frame-head .gs-portrait { transform: scale(1.16) translateY(10px); }
  .gs-rig.frame-waist .gs-portrait { transform: scale(1.06) translateY(4px); }
  .gs-portrait-img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  .gs-portrait-mono {
    font-size: 76px;
    font-weight: 300;
    letter-spacing: -0.04em;
    color: rgba(255, 252, 247, 0.92);
  }

  .gs-cam-bar {
    position: absolute;
    bottom: 26px;
    left: 50%;
    transform: translateX(-50%);
    display: flex;
    align-items: center;
    gap: 26px;
    z-index: 10;
  }
  .gs-cam-btn {
    position: relative;
    border: 0;
    background: transparent;
    padding: 4px 2px 6px;
    font-size: 11.5px;
    font-weight: 500;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--fg-muted);
    outline: none;
    cursor: pointer;
    transition: color 160ms ease;
  }
  .gs-cam-btn:hover,
  .gs-cam-btn.on { color: var(--fg-primary); }
  .gs-cam-btn:focus-visible {
    color: var(--fg-primary);
    box-shadow: 0 2px 0 rgb(var(--hero-rgb));
  }
  .gs-cam-btn.on::after {
    content: "";
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 1.5px;
    background: rgb(var(--hero-rgb));
  }

  /* Right: Minimal Loadout Inspector */
  .gs-inspector {
    display: flex;
    flex-direction: column;
    min-height: 0;
    min-width: 0;
    padding: 22px 32px 18px;
    border-left: 1px solid var(--glass-sep);
    background: rgba(20, 18, 16, 0.90);
    -webkit-backdrop-filter: blur(18px);
    backdrop-filter: blur(18px);
    z-index: 20;
  }
  :global(:root[data-theme="light"]) .gs-inspector {
    background: rgba(248, 246, 240, 0.94);
  }

  .gs-head {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-bottom: 18px;
  }
  .gs-head-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 10px;
  }
  .gs-back {
    font-size: 13px;
    color: var(--fg-secondary);
    text-decoration: none;
    transition: color 150ms ease;
  }
  .gs-back:hover { color: var(--fg-primary); }
  .gs-confirm {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    font-size: 12.5px;
    color: var(--fg-secondary);
  }

  .gs-title-row {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 12px;
  }
  .gs-name-input {
    flex: 1;
    min-width: 0;
    width: 100%;
    border: 0 !important;
    border-bottom: 1px solid transparent !important;
    border-radius: 0 !important;
    background: transparent !important;
    box-shadow: none !important;
    padding: 0 0 2px !important;
    font-size: 28px;
    font-weight: 600;
    letter-spacing: -0.025em;
    line-height: 1.15;
    color: var(--fg-primary);
    outline: none;
    transition: border-color 160ms ease;
  }
  .gs-name-input:hover { border-bottom-color: var(--glass-sep) !important; }
  .gs-name-input:focus { border-bottom-color: rgb(var(--hero-rgb)) !important; }
  .gs-role-input {
    width: 100%;
    border: 0 !important;
    border-bottom: 1px solid transparent !important;
    border-radius: 0 !important;
    background: transparent !important;
    box-shadow: none !important;
    padding: 0 0 4px !important;
    font-size: 14px;
    color: var(--fg-secondary);
    outline: none;
    transition: border-color 160ms ease, color 160ms ease;
  }
  .gs-role-input::placeholder { color: var(--fg-muted); }
  .gs-role-input:hover { border-bottom-color: var(--glass-sep) !important; }
  .gs-role-input:focus {
    border-bottom-color: rgb(var(--hero-rgb)) !important;
    color: var(--fg-primary);
  }
  .gs-empty-note {
    margin: 0;
    padding: 12px 0;
    font-size: 13.5px;
    line-height: 1.5;
    color: var(--fg-muted);
  }
  .gs-active-pill {
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    font-weight: 500;
    color: var(--fg-secondary);
    white-space: nowrap;
  }
  .gs-dot {
    width: 6px;
    height: 6px;
    border-radius: 999px;
    background: rgb(var(--hero-rgb));
    box-shadow: 0 0 8px rgb(var(--hero-rgb));
  }
  .gs-act-link {
    border: 0;
    background: transparent;
    padding: 2px 0;
    font-size: 12.5px;
    font-weight: 500;
    color: var(--fg-secondary);
    cursor: pointer;
    flex-shrink: 0;
  }
  .gs-act-link:hover { color: var(--fg-primary); }
  .gs-act-link.primary {
    color: var(--fg-primary);
    border-bottom: 1.5px solid rgb(var(--hero-rgb));
  }
  .gs-act-link.danger { color: var(--status-danger, #e25c54); opacity: 0.82; }
  .gs-act-link.danger:hover { opacity: 1; }

  .gs-tabs {
    display: flex;
    align-items: center;
    gap: 20px;
    border-bottom: 1px solid var(--glass-sep);
    margin-bottom: 24px;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .gs-tabs::-webkit-scrollbar { display: none; }
  .gs-tab {
    position: relative;
    border: 0;
    background: transparent;
    padding: 0 0 11px;
    font-size: 13px;
    font-weight: 500;
    color: var(--fg-muted);
    white-space: nowrap;
    cursor: pointer;
    transition: color 160ms ease;
  }
  .gs-tab:hover,
  .gs-tab.on { color: var(--fg-primary); }
  .gs-tab.on::after {
    content: "";
    position: absolute;
    left: 0;
    right: 0;
    bottom: -1px;
    height: 2px;
    border-radius: 2px;
    background: rgb(var(--hero-rgb));
  }

  .gs-body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overflow-x: hidden;
    padding-right: 4px;
    padding-bottom: 28px;
  }

  /* ── Unified clean frameless styling for Голос / Разум / Свет inside narrow inspector ── */
  .gs-body :global(.card),
  .gs-body :global(.led-stage),
  .gs-body :global(.led-palette),
  .gs-body :global(.led-bright),
  .gs-body :global(.ot-sat),
  .gs-body :global(.ot-ribbon),
  .gs-body :global(.ot-mix),
  .gs-body :global(.ot-models),
  .gs-body :global(.ot-mode-pills) {
    background: transparent !important;
    border: 0 !important;
    border-radius: 0 !important;
    box-shadow: none !important;
    padding-inline: 0 !important;
  }
  .gs-body :global(input[type="text"]),
  .gs-body :global(input[type="url"]) {
    background: transparent !important;
    border: 0 !important;
    border-bottom: 1px solid var(--glass-border) !important;
    border-radius: 0 !important;
    box-shadow: none !important;
    padding-inline: 0 !important;
  }
  .gs-body :global(input[type="text"]:focus),
  .gs-body :global(input[type="url"]:focus) {
    border-bottom-color: rgb(var(--hero-rgb)) !important;
  }

  /* ── Разум (ProfileBrain): full-width stacked rows, zero right-edge clipping ── */
  .gs-body :global(.ot-fan) {
    display: flex;
    flex-direction: column;
    gap: 0;
  }
  .gs-body :global(.ot-sat) {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    grid-template-areas:
      "head preview"
      "body body";
    align-items: center;
    gap: 0 12px;
    padding: 16px 0 !important;
    margin: 0 !important;
    border-bottom: 1px solid var(--glass-sep) !important;
    transition: opacity 160ms ease;
  }
  .gs-body :global(.ot-sat:first-child) {
    padding-top: 2px !important;
  }
  .gs-body :global(.ot-sat.open) {
    grid-template-columns: minmax(0, 1fr);
    grid-template-areas:
      "head"
      "body";
  }
  .gs-body :global(.ot-sat.dim) {
    opacity: 0.78;
  }
  .gs-body :global(.ot-sat.dim:hover) {
    opacity: 1;
  }
  .gs-body :global(.ot-sat-head) {
    grid-area: head;
    padding: 0;
    gap: 12px;
    min-width: 0;
  }
  .gs-body :global(.ot-icon-orb) {
    width: 34px;
    height: 34px;
    border: 1px solid var(--glass-sep);
    background: rgba(255, 248, 240, 0.04);
    box-shadow: none;
  }
  :global(:root[data-theme="light"]) .gs-body :global(.ot-icon-orb) {
    background: rgba(28, 25, 23, 0.04);
  }
  .gs-body :global(.ot-sat.open .ot-icon-orb) {
    border-color: rgba(var(--hero-rgb) / 0.55);
    background: rgba(var(--hero-rgb) / 0.14);
    color: var(--fg-primary);
    box-shadow: 0 0 14px -4px rgba(var(--hero-rgb) / 0.45);
  }
  .gs-body :global(.ot-sat-kicker) {
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.07em;
    color: var(--fg-muted);
  }
  .gs-body :global(.ot-sat-meta b) {
    font-size: 15px;
    font-weight: 600;
    letter-spacing: -0.015em;
    color: var(--fg-primary);
  }
  .gs-body :global(.ot-sat-preview) {
    grid-area: preview;
    padding: 0;
    font-size: 13px;
    font-weight: 500;
    color: var(--fg-secondary);
    text-align: right;
    white-space: nowrap;
    max-width: 150px;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .gs-body :global(.ot-sat-preview:hover) {
    transform: none;
    color: var(--fg-primary);
  }
  .gs-body :global(.ot-ribbon) {
    grid-area: body;
    margin: 14px 0 2px !important;
    padding: 0 !important;
    border-left: 0 !important;
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-width: 0;
  }
  .gs-body :global(.ot-ribbon-top) {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 10px;
    min-width: 0;
  }
  .gs-body :global(.ot-ribbon-actions) {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }
  .gs-body :global(.ot-mini-ic) {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    border: 1px solid var(--glass-sep);
    background: rgba(255, 248, 240, 0.04);
    color: var(--fg-secondary);
  }
  :global(:root[data-theme="light"]) .gs-body :global(.ot-mini-ic) {
    background: rgba(28, 25, 23, 0.04);
  }
  .gs-body :global(.ot-mini-ic:hover:not(:disabled)) {
    border-color: rgba(var(--hero-rgb) / 0.55);
    color: var(--fg-primary);
  }
  .gs-body :global(.ot-pills) {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    min-width: 0;
  }
  .gs-body :global(.ot-pill) {
    height: 30px;
    padding: 0 11px;
    border-radius: 8px !important;
    border: 1px solid var(--glass-sep) !important;
    background: transparent !important;
    color: var(--fg-secondary);
    font-size: 12.5px;
    font-weight: 500;
  }
  .gs-body :global(.ot-pill:hover) {
    color: var(--fg-primary);
    border-color: var(--glass-border) !important;
  }
  .gs-body :global(.ot-pill.on) {
    color: var(--fg-primary);
    border-color: rgba(var(--hero-rgb) / 0.65) !important;
    background: rgba(var(--hero-rgb) / 0.14) !important;
  }
  .gs-body :global(.ot-models) {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .gs-body :global(.ot-model-btn) {
    height: 32px;
    padding: 0 12px;
    border-radius: 8px !important;
    border: 1px solid var(--glass-sep) !important;
    background: rgba(255, 248, 240, 0.035) !important;
    color: var(--fg-secondary);
    font-size: 12.5px;
    font-weight: 500;
  }
  :global(:root[data-theme="light"]) .gs-body :global(.ot-model-btn) {
    background: rgba(28, 25, 23, 0.035) !important;
  }
  .gs-body :global(.ot-model-btn:hover) {
    color: var(--fg-primary);
    border-color: var(--glass-border) !important;
  }
  .gs-body :global(.ot-model-btn.on) {
    color: var(--fg-primary);
    font-weight: 600;
    border-color: rgba(var(--hero-rgb) / 0.65) !important;
    background: rgba(var(--hero-rgb) / 0.15) !important;
  }
  .gs-body :global(.ot-fallback),
  .gs-body :global(.ot-sub-controls) {
    padding-top: 10px;
    border-top: 1px solid var(--glass-sep);
  }
  .gs-body :global(.ot-bottom-arc) {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-top: 20px;
    padding-top: 16px;
    border-top: 1px solid var(--glass-sep);
  }
  .gs-body :global(.ot-mode-pills) {
    display: inline-flex;
    padding: 3px !important;
    border-radius: 10px !important;
    background: rgba(255, 248, 240, 0.045) !important;
    border: 1px solid var(--glass-sep) !important;
    gap: 2px;
  }
  :global(:root[data-theme="light"]) .gs-body :global(.ot-mode-pills) {
    background: rgba(28, 25, 23, 0.045) !important;
  }
  .gs-body :global(.ot-mode-btn) {
    height: 30px;
    padding: 0 11px;
    border-radius: 7px;
    font-size: 12.5px;
    font-weight: 500;
    color: var(--fg-secondary);
    border: 0;
    background: transparent;
  }
  .gs-body :global(.ot-mode-btn.on) {
    background: var(--bg-elevated, rgba(24, 22, 19, 0.96));
    color: var(--fg-primary);
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.25), inset 0 0 0 1px var(--glass-border);
  }
  :global(:root[data-theme="light"]) .gs-body :global(.ot-mode-btn.on) {
    background: rgba(255, 255, 255, 0.94);
    box-shadow: 0 1px 4px rgba(28, 25, 23, 0.12), inset 0 0 0 1px rgba(28, 25, 23, 0.08);
  }
  .gs-body :global(.ot-icon-pill),
  .gs-body :global(.ot-stepper) {
    height: 36px;
    border-radius: 9px;
    border: 1px solid var(--glass-sep);
    background: rgba(255, 248, 240, 0.035);
  }
  :global(:root[data-theme="light"]) .gs-body :global(.ot-icon-pill),
  :global(:root[data-theme="light"]) .gs-body :global(.ot-stepper) {
    background: rgba(28, 25, 23, 0.035);
  }
  .gs-body :global(.ot-icon-pill.on) {
    border-color: rgba(var(--hero-rgb) / 0.55);
    background: rgba(var(--hero-rgb) / 0.14);
    color: var(--fg-primary);
  }

  /* ── Голос (ProfileVoice): calm vertical hierarchy ── */
  .gs-body :global(.ot-voice-root) {
    display: flex;
    flex-direction: column;
    gap: 26px;
  }
  .gs-body :global(.ot-voice-hero) {
    gap: 14px;
    padding-bottom: 18px;
    border-bottom: 1px solid var(--glass-sep);
  }
  .gs-body :global(.ot-voice-play) {
    width: 44px;
    height: 44px;
    border: 1px solid rgba(var(--hero-rgb) / 0.5);
    background: rgba(var(--hero-rgb) / 0.14);
    box-shadow: none;
  }
  .gs-body :global(.ot-voice-play .ic) {
    width: 15px;
    height: 15px;
  }
  .gs-body :global(.ot-voice-meta b) {
    font-size: 16px;
    font-weight: 600;
  }
  .gs-body :global(.ot-voice-ribbon) {
    margin: 14px 0 0 !important;
    padding: 0 !important;
    border-left: 0 !important;
    gap: 12px;
  }
  .gs-body :global(.ot-voice-search) {
    border-radius: 9px;
    border: 1px solid var(--glass-sep);
    background: rgba(255, 248, 240, 0.04);
    height: 36px;
  }
  :global(:root[data-theme="light"]) .gs-body :global(.ot-voice-search) {
    background: rgba(28, 25, 23, 0.04);
  }
  .gs-body :global(.ot-voice-opt) {
    border-radius: 9px;
    padding: 7px 8px;
  }
  .gs-body :global(.ot-voice-opt.on) {
    background: rgba(var(--hero-rgb) / 0.12);
    border-color: rgba(var(--hero-rgb) / 0.45);
  }
  .gs-body :global(.ot-voice-id) {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 0;
  }
  .gs-body :global(.ot-mix-grid) {
    display: flex;
    flex-direction: column;
    gap: 22px;
  }
  .gs-body :global(.ot-mix-lbl) {
    font-size: 13px;
    font-weight: 500;
    color: var(--fg-primary);
  }
  .gs-body :global(.vs-val) {
    font-size: 13px;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
    color: var(--fg-secondary);
  }
  .gs-body :global(.qwen-upload),
  .gs-body :global(#v-custom) {
    border: 0 !important;
    border-top: 1px solid var(--glass-sep) !important;
    border-radius: 0 !important;
    background: transparent !important;
    padding: 14px 0 0 !important;
  }
  .gs-body :global(.qwen-upload > summary),
  .gs-body :global(#v-custom > summary) {
    padding: 4px 0 !important;
    font-size: 13px;
    font-weight: 500;
    color: var(--fg-secondary);
  }

  /* ── Свет (ProfileLighting): floating ring + recessed tabs ── */
  .gs-body :global(#profile-lighting > h2) {
    display: none;
  }
  .gs-body :global(.studio-stack) {
    display: flex;
    flex-direction: column;
    gap: 24px;
  }
  .gs-body :global(.led-prism) {
    display: flex;
    flex-direction: column;
    gap: 22px;
  }
  .gs-body :global(.led-stage) {
    padding: 18px 0 6px !important;
    margin: 0 !important;
    border-bottom: 0 !important;
  }
  .gs-body :global(.led-tabs) {
    padding: 3px !important;
    border-radius: 10px !important;
    background: rgba(255, 248, 240, 0.045) !important;
    border: 1px solid var(--glass-sep) !important;
  }
  :global(:root[data-theme="light"]) .gs-body :global(.led-tabs) {
    background: rgba(28, 25, 23, 0.045) !important;
  }
  .gs-body :global(.led-tabs-thumb) {
    border-radius: 7px !important;
    background: var(--bg-elevated, rgba(24, 22, 19, 0.96)) !important;
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.25), inset 0 0 0 1px var(--glass-border) !important;
  }
  :global(:root[data-theme="light"]) .gs-body :global(.led-tabs-thumb) {
    background: rgba(255, 255, 255, 0.94) !important;
    box-shadow: 0 1px 4px rgba(28, 25, 23, 0.12), inset 0 0 0 1px rgba(28, 25, 23, 0.08) !important;
  }
  .gs-body :global(.led-palette) {
    justify-content: center;
    gap: 12px;
    padding: 4px 0 18px !important;
    margin: 0 !important;
    border-bottom: 1px solid var(--glass-sep) !important;
  }
  .gs-body :global(.led-orb) {
    width: 28px;
    height: 28px;
  }
  .gs-body :global(.led-bright) {
    padding-top: 2px !important;
  }

  .gs-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding-top: 12px;
    border-top: 1px solid var(--glass-sep);
  }
  .gs-dirty-wrap {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
    color: var(--fg-secondary);
  }
  .gs-save-btn {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 34px;
    padding: 0 14px;
    border-radius: 8px;
    border: 1px solid rgba(var(--hero-rgb) / 0.45);
    background: rgba(var(--hero-rgb) / 0.16);
    color: var(--fg-primary);
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
    transition: background 150ms ease, opacity 150ms ease;
  }
  .gs-save-btn:hover:not(:disabled) { background: rgba(var(--hero-rgb) / 0.26); }
  .gs-save-btn:disabled { opacity: 0.42; cursor: default; }
  .gs-save-btn :global(.ic) { width: 14px; height: 14px; }

  @media (max-width: 860px) {
    .game-studio {
      grid-template-columns: 1fr;
      grid-template-rows: 42% 58%;
    }
    .gs-stage { padding-top: 44px; }
    .gs-portrait { width: 138px; }
    .gs-model-wrap { position: absolute; inset: 0; width: 100%; height: 100%; }
    .gs-cam-bar { bottom: 10px; gap: 18px; }
    .gs-inspector {
      border-left: 0;
      border-top: 1px solid var(--glass-sep);
      padding: 14px 18px 14px;
    }
    .gs-name-input { font-size: 22px; }
  }
</style>
