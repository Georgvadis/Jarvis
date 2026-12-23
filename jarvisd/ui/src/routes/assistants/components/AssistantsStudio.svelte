<script>
  import { goto } from "$app/navigation";
  import { resizeAvatarFile } from "#helpers/avatar.js";
  import { api, icon, toast } from "#helpers/core.js";
  import { profilePath } from "#helpers/paths.js";
  import { engineName, isClassicProfile, refreshRoute, reload, speaker, voiceName } from "#state/panelState.js";

  let busyId = $state("");
  let uploadId = $state("");
  let selectedId = $state("");

  let profiles = $derived($speaker?.profiles || []);
  let prompts = $derived($speaker?.prompts || []);
  let activeId = $derived($speaker?.active || "");
  let focused = $derived(profiles.find((p) => p.id === (selectedId || activeId)) || profiles[0] || null);
  let focusedActive = $derived(Boolean(focused && focused.id === activeId));
  let focusedPrompt = $derived(focused ? promptFor(focused) : null);
  let focusedVoice = $derived(focused ? voiceLabel(focused) : "");
  let focusedInitial = $derived(focused ? ((focused.name || "?").trim()[0] || "?") : "?");
  let focusedTagline = $derived.by(() => {
    const raw = (focused?.tagline || focusedPrompt?.name || "").trim();
    return raw.length > 42 ? raw.slice(0, 41).trimEnd() + "…" : raw;
  });

  function promptFor(p) {
    return prompts.find((item) => item.id === p.prompt) || null;
  }

  function voiceLabel(p) {
    const looksLikeId = (s) => /^[a-f0-9_-]{16,}$/i.test(String(s || "").trim());
    if (isClassicProfile(p)) {
      const tts = p.tts_engine || (p.engine === "openai" ? "openai" : "elevenlabs");
      if (tts === "openai" && p.voice) return voiceName(p.voice);
      if (p.tts_voice && !looksLikeId(p.tts_voice)) return p.tts_voice;
      const pluginName = ($speaker?.tts_plugins || []).find((pl) => pl.id === tts)?.name;
      return pluginName || (tts === "elevenlabs" ? "ElevenLabs" : tts);
    }
    if (p.voice && !looksLikeId(p.voice)) return voiceName(p.voice);
    return "";
  }

  async function activate(p) {
    if (busyId || p.id === activeId) return;
    busyId = p.id;
    try {
      await api("POST", "/api/active", { id: p.id });
      await reload();
      toast(`Активен: ${p.name}`);
      refreshRoute();
    } catch (error) {
      toast(error.message, true);
    } finally {
      busyId = "";
    }
  }

  async function quickUploadAvatar(event, p) {
    const input = event.currentTarget;
    const file = input.files?.[0];
    input.value = "";
    if (!file || uploadId) return;
    uploadId = p.id;
    try {
      const dataUrl = await resizeAvatarFile(file);
      await api("PUT", "/api/profile", { ...p, avatar: dataUrl });
      await reload();
      toast(`Портрет «${p.name}» обновлён`);
    } catch (error) {
      toast(error.message, true);
    } finally {
      uploadId = "";
    }
  }
</script>

<div class="roster-arena">
  {#if focused}
    <section class="roster-spotlight" aria-label="Выбранный ассистент">
      <div class="roster-hero-stage">
        {#if focusedTagline}
          <svg class="roster-arc-svg" viewBox="0 0 264 264" aria-hidden="true">
            <defs>
              <path id="roster-tagline-arc" d="M 20,132 A 112,112 0 1,1 244,132" />
            </defs>
            <text class="roster-arc-text">
              <textPath href="#roster-tagline-arc" startOffset="50%" text-anchor="middle">{focusedTagline.toUpperCase()}</textPath>
            </text>
          </svg>
        {/if}

        <a class="roster-hero-link" href={profilePath(focused.id)} aria-label={`Настроить «${focused.name}»`}>
          <span class="persona-orb-stage roster-hero-orb" class:active={focusedActive}>
            <span class="persona-orb-ring" aria-hidden="true"></span>
            <span class={"persona-orb-sphere c" + (focused.color || 1)}>
              {#if focused.avatar}
                <img class="persona-cover-img" src={focused.avatar} alt={focused.name} />
              {:else}
                <span class="persona-monogram" aria-hidden="true">{focusedInitial}</span>
              {/if}
              <span class="orb3d-glass-dome" aria-hidden="true"></span>
            </span>
          </span>
        </a>

        <label class="roster-cam-btn" class:busy={uploadId === focused.id} title="Загрузить портрет" aria-label={`Загрузить портрет для ${focused.name}`}>
          {@html icon("camera")}
          <input type="file" accept="image/*" hidden disabled={Boolean(uploadId)} onchange={(e) => void quickUploadAvatar(e, focused)}>
        </label>
      </div>

      <div class="roster-identity">
        <h1>{focused.name}</h1>
        <div class="roster-meta">
          {#if focusedActive}
            <span class="roster-live"><span class="sdot ok"></span>Активен</span>
          {/if}
          <span class="chip">{engineName(focused)}</span>
          {#if focusedVoice}
            <span class="chip">{focusedVoice}</span>
          {/if}
        </div>
        {#if focusedPrompt?.text}
          <p class="roster-quote">{focusedPrompt.text}</p>
        {/if}
      </div>

      <div class="roster-acts">
        {#if !focusedActive}
          <button type="button" class="btn primary sm" disabled={busyId === focused.id} onclick={() => void activate(focused)}>
            {@html icon("check")} Активировать
          </button>
        {/if}
        <a class="btn sm" class:primary={focusedActive} href={profilePath(focused.id)}>
          {@html icon("tune")} Настроить
        </a>
      </div>
    </section>
  {/if}

  <nav class="roster-strip thin-scroll" aria-label="Выбор ассистента">
    {#each profiles as p (p.id)}
      {@const isSelected = focused?.id === p.id}
      {@const isActive = p.id === activeId}
      {@const initial = (p.name || "?").trim()[0] || "?"}
      <button
        type="button"
        class="roster-medallion"
        class:selected={isSelected}
        class:active={isActive}
        aria-pressed={isSelected}
        title={p.tagline ? `${p.name} — ${p.tagline}` : p.name}
        onpointerenter={() => { selectedId = p.id; }}
        onclick={() => { selectedId = p.id; }}
        ondblclick={() => void goto(profilePath(p.id))}
      >
        <span class="roster-med-ring">
          <span class={"persona-orb-sphere roster-med-sphere c" + (p.color || 1)}>
            {#if p.avatar}
              <img class="persona-cover-img" src={p.avatar} alt={p.name} />
            {:else}
              <span class="roster-med-mono" aria-hidden="true">{initial}</span>
            {/if}
            <span class="orb3d-glass-dome" aria-hidden="true"></span>
          </span>
          {#if isActive}<span class="roster-med-dot" aria-hidden="true"></span>{/if}
        </span>
        <span class="roster-med-name">{p.name}</span>
      </button>
    {/each}

    <a class="roster-medallion roster-add" href={profilePath("new")} title="Новый ассистент" aria-label="Создать нового ассистента">
      <span class="roster-add-circle">{@html icon("plus")}</span>
      <span class="roster-med-name">Новый</span>
    </a>
  </nav>
</div>
