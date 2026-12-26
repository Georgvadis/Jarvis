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
        <a class="roster-portrait-card" class:active={focusedActive} href={profilePath(focused.id)} aria-label={`Настроить «${focused.name}»`}>
          <span class={"roster-portrait-bg c" + (focused.color || 1)}>
            {#if focused.avatar}
              <img class="roster-portrait-img" src={focused.avatar} alt={focused.name} />
            {:else}
              <span class="roster-portrait-mono" aria-hidden="true">{focusedInitial}</span>
            {/if}
          </span>
          <span class="roster-portrait-scrim" aria-hidden="true"></span>
          {#if focusedActive}
            <span class="roster-active-badge"><span class="sdot ok"></span>Активен</span>
          {/if}
        </a>

        <label class="roster-cam-btn" class:busy={uploadId === focused.id} title="Загрузить портрет" aria-label={`Загрузить портрет для ${focused.name}`}>
          {@html icon("camera")}
          <input type="file" accept="image/*" hidden disabled={Boolean(uploadId)} onchange={(e) => void quickUploadAvatar(e, focused)}>
        </label>
      </div>

      <div class="roster-sheet">
        {#if focusedTagline}
          <span class="roster-role">{focusedTagline}</span>
        {/if}
        <h1>{focused.name}</h1>
        <div class="roster-meta">
          <span class="chip">{engineName(focused)}</span>
          {#if focusedVoice}
            <span class="chip">{focusedVoice}</span>
          {/if}
          {#if focused.wake_profile && !/^[a-f0-9-]{20,}$/i.test(focused.wake_profile)}
            <span class="chip">{@html icon("mic")}<span>{focused.wake_profile}</span></span>
          {/if}
        </div>
        {#if focusedPrompt?.text}
          <p class="roster-quote">{focusedPrompt.text}</p>
        {/if}

        <div class="roster-acts">
          {#if !focusedActive}
            <button type="button" class="btn primary sm" disabled={busyId === focused.id} onclick={() => void activate(focused)}>
              {@html icon("check")}<span>Активировать</span>
            </button>
          {/if}
          <a class="btn sm" class:primary={focusedActive} href={profilePath(focused.id)}>
            {@html icon("tune")}<span>Настроить</span>
          </a>
        </div>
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
        class="roster-op-card"
        class:selected={isSelected}
        class:active={isActive}
        aria-pressed={isSelected}
        title={p.tagline ? `${p.name} — ${p.tagline}` : p.name}
        onpointerenter={() => { selectedId = p.id; }}
        onclick={() => { selectedId = p.id; }}
        ondblclick={() => void goto(profilePath(p.id))}
      >
        <span class={"roster-op-bg c" + (p.color || 1)}>
          {#if p.avatar}
            <img class="roster-op-img" src={p.avatar} alt={p.name} />
          {:else}
            <span class="roster-op-mono" aria-hidden="true">{initial}</span>
          {/if}
        </span>
        <span class="roster-op-scrim" aria-hidden="true"></span>
        {#if isActive}<span class="roster-op-dot" aria-hidden="true"></span>{/if}
        <span class="roster-op-name">{p.name}</span>
      </button>
    {/each}

    <a class="roster-op-card roster-op-add" href={profilePath("new")} title="Новый ассистент" aria-label="Создать нового ассистента">
      <span class="roster-op-add-ic">{@html icon("plus")}</span>
      <span class="roster-op-name">Новый</span>
    </a>
  </nav>
</div>
