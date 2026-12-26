<script>
  import { resizeAvatarFile } from "#helpers/avatar.js";
  import { resolveAvatar3DMeta } from "#helpers/avatar3d.js";
  import { api, icon, toast } from "#helpers/core.js";
  import { profilePath } from "#helpers/paths.js";
  import { engineName, isClassicProfile, refreshRoute, reload, speaker, voiceName } from "#state/panelState.js";

  const COLOR_RGB = {
    1: "217 155 112",
    2: "148 214 176",
    3: "226 184 109",
    4: "235 158 150",
    5: "156 196 242",
    6: "192 174 236",
  };

  function portalToBody(node) {
    if (typeof document !== "undefined") {
      document.body.appendChild(node);
    }
    return {
      destroy() {
        if (node.parentNode) node.parentNode.removeChild(node);
      },
    };
  }

  let busyId = $state("");
  let uploadId = $state("");
  let query = $state("");
  let modalId = $state("");

  let profiles = $derived($speaker?.profiles || []);
  let prompts = $derived($speaker?.prompts || []);
  let activeId = $derived($speaker?.active || "");
  let isFew = $derived(profiles.length <= 5);

  let filtered = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return profiles;
    return profiles.filter((p) => {
      const pr = promptFor(p);
      const hay = `${p.name || ""} ${p.tagline || ""} ${pr?.name || ""} ${engineName(p)} ${voiceLabel(p)}`.toLowerCase();
      return hay.includes(q);
    });
  });

  let focused = $derived(modalId ? profiles.find((p) => p.id === modalId) || null : null);
  let focusedActive = $derived(Boolean(focused && focused.id === activeId));
  let focusedHas3d = $derived(Boolean(focused && has3dModel(focused)));
  let focusedPrompt = $derived(focused ? promptFor(focused) : null);
  let focusedVoice = $derived(focused ? voiceLabel(focused) : "");
  let focusedTagline = $derived.by(() => {
    const raw = (focused?.tagline || focusedPrompt?.name || "").trim();
    return raw.length > 48 ? raw.slice(0, 47).trimEnd() + "…" : raw;
  });

  function colorRgb(p) {
    return COLOR_RGB[Number(p?.color || 1)] || COLOR_RGB[1];
  }

  function initialOf(p) {
    return ((p?.name || "?").trim()[0] || "?").toUpperCase();
  }

  function has3dModel(p) {
    return Boolean(resolveAvatar3DMeta(p)?.enabled);
  }

  function promptFor(p) {
    return prompts.find((item) => item.id === p.prompt) || null;
  }

  function subtitleOf(p) {
    const raw = (p?.tagline || promptFor(p)?.name || engineName(p) || "").trim();
    return raw.length > 34 ? raw.slice(0, 33).trimEnd() + "…" : raw;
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

  function openModal(id) {
    modalId = id;
  }

  function closeModal() {
    modalId = "";
  }

  function handleKeydown(event) {
    if (event.key === "Escape" && modalId) {
      closeModal();
    }
  }

  async function activate(p, closeAfter = false) {
    if (!p || busyId || p.id === activeId) return;
    busyId = p.id;
    try {
      await api("POST", "/api/active", { id: p.id });
      await reload();
      toast(`Активен: ${p.name}`);
      refreshRoute();
      if (closeAfter) closeModal();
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

<svelte:window onkeydown={handleKeydown} />

<div class="posters-page" class:centered={isFew}>
  {#if !isFew}
    <div class="posters-topbar">
      <div class="posters-search-wrap">
        <input
          type="text"
          class="posters-search"
          bind:value={query}
          placeholder="Найти персонажа…"
          aria-label="Поиск ассистента"
        />
      </div>
      <div class="posters-meta">
        <span class="tabular-nums posters-count">{filtered.length} из {profiles.length}</span>
        <a class="posters-add" href={profilePath("new")}>+ Новый</a>
      </div>
    </div>
  {/if}

  {#if filtered.length}
    <div class={isFew ? "posters-few" : "posters-many"} aria-label="Ассистенты">
      {#each filtered as p (p.id)}
        {@const isAct = p.id === activeId}
        {@const p3d = has3dModel(p)}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div
          class="poster-card"
          class:active={isAct}
          style:--p-rgb={colorRgb(p)}
          role="button"
          tabindex="0"
          aria-label={`Открыть карточку «${p.name}»`}
          onclick={() => openModal(p.id)}
          onkeydown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); openModal(p.id); } }}
        >
          <span class="poster-art">
            {#if p.avatar}
              <img class="poster-img" src={p.avatar} alt={p.name} loading="lazy" />
            {:else}
              <span class="poster-mono" aria-hidden="true">{initialOf(p)}</span>
            {/if}
          </span>
          <span class="poster-scrim" aria-hidden="true"></span>

          <div class="p-top">
            {#if isAct}
              <span class="p-active-tag">
                <span class="poster-dot" aria-hidden="true"></span>
                <span>Активен</span>
              </span>
            {:else}
              <span></span>
            {/if}
            {#if p3d}
              <span class="p-3d">3D</span>
            {/if}
          </div>

          <div class="p-bot">
            <span class="poster-name">{p.name}</span>
            <span class="poster-sub">{subtitleOf(p)}</span>
            <div class="p-hover-acts">
              {#if !isAct}
                <button
                  type="button"
                  class="p-qbtn primary"
                  disabled={busyId === p.id}
                  onclick={(e) => { e.stopPropagation(); void activate(p, false); }}
                >Выбрать</button>
              {/if}
              <a
                class="p-qbtn"
                href={profilePath(p.id)}
                onclick={(e) => e.stopPropagation()}
              >Настроить →</a>
            </div>
          </div>
        </div>
      {/each}

      {#if isFew}
        <a class="poster-add" href={profilePath("new")} aria-label="Создать нового героя">
          <span class="plus" aria-hidden="true">+</span>
          <span>Новый герой</span>
        </a>
      {/if}
    </div>
  {:else}
    <div class="posters-empty">
      <span>Персонажи не найдены</span>
      {#if query.trim()}
        <button type="button" class="posters-link" onclick={() => { query = ""; }}>Сбросить поиск</button>
      {/if}
    </div>
  {/if}
</div>

{#if focused}
  {@const pRgb = colorRgb(focused)}
  <!-- svelte-ignore a11y_click_events_have_key_events a11y_no_static_element_interactions -->
  <div class="poster-modal-scrim" use:portalToBody style:--p-rgb={pRgb} onclick={closeModal}>
    <div class="poster-modal-inner" role="dialog" aria-modal="true" aria-label={focused.name} tabindex="-1" onclick={(e) => e.stopPropagation()}>
      <div class="poster-modal-portrait">
        {#if focused.avatar}
          <img class="pm-img" src={focused.avatar} alt={focused.name} />
        {:else}
          <span class="pm-mono" aria-hidden="true">{initialOf(focused)}</span>
        {/if}
      </div>

      <div class="poster-modal-info">
        {#if focusedTagline}
          <div class="pm-role">{focusedTagline}</div>
        {/if}
        <h1 class="pm-name">{focused.name}</h1>
        <div class="pm-meta">
          <span>{engineName(focused)}</span>
          {#if focusedVoice}
            <span aria-hidden="true">·</span>
            <span>{focusedVoice}</span>
          {/if}
          {#if focused.wake_profile && !/^[a-f0-9-]{20,}$/i.test(focused.wake_profile)}
            <span aria-hidden="true">·</span>
            <span>«{focused.wake_profile}»</span>
          {/if}
          {#if focusedHas3d}
            <span aria-hidden="true">·</span>
            <span>3D-модель</span>
          {/if}
        </div>
        {#if focusedPrompt?.text}
          <p class="pm-quote">{focusedPrompt.text}</p>
        {/if}

        <div class="pm-acts">
          {#if focusedActive}
            <span class="pm-active-state">
              <span class="pm-dot" aria-hidden="true"></span>
              <span>Активен</span>
            </span>
          {:else}
            <button
              type="button"
              class="pm-link primary"
              disabled={busyId === focused.id}
              onclick={() => void activate(focused, true)}
            >Активировать</button>
          {/if}
          <a class="pm-link" href={profilePath(focused.id)}>Настроить →</a>
          <label class="pm-link" class:busy={uploadId === focused.id}>
            <span>{uploadId === focused.id ? "Загрузка…" : "Фото"}</span>
            <input type="file" accept="image/*" hidden disabled={Boolean(uploadId)} onchange={(e) => void quickUploadAvatar(e, focused)} />
          </label>
        </div>
      </div>

      <button type="button" class="pm-close" aria-label="Закрыть" onclick={closeModal}>{@html icon("x")}</button>
    </div>
  </div>
{/if}

<style>
  .posters-page {
    width: 100%;
    max-width: 1240px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 20px;
  }
  .posters-page.centered {
    min-height: calc(100dvh - 148px);
    justify-content: center;
    align-items: center;
  }

  .posters-topbar {
    display: flex;
    align-items: center;
    gap: 18px;
  }
  .posters-search-wrap {
    flex: 1;
    max-width: 380px;
    border-bottom: 1px solid var(--glass-border);
    padding-bottom: 5px;
  }
  .posters-search[type="text"],
  .posters-search {
    width: 100%;
    border: 0 !important;
    border-radius: 0 !important;
    background: transparent !important;
    box-shadow: none !important;
    outline: none !important;
    padding: 4px 0;
    font-size: 14px;
    color: var(--fg-primary);
    -webkit-appearance: none;
    appearance: none;
  }
  .posters-search::placeholder {
    color: var(--fg-muted);
  }
  .posters-meta {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 18px;
    font-size: 12.5px;
    color: var(--fg-muted);
  }
  .posters-add {
    color: var(--fg-primary);
    font-size: 13px;
    font-weight: 500;
    text-decoration: none;
    white-space: nowrap;
  }
  .posters-add:hover { opacity: 0.72; }

  .posters-few {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: clamp(16px, 2.6vw, 28px);
    width: 100%;
    max-width: 1120px;
  }
  .posters-few .poster-card,
  .posters-few .poster-add {
    width: clamp(190px, 20vw, 242px);
  }

  .posters-many {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(168px, 1fr));
    gap: 16px;
  }

  .poster-card {
    position: relative;
    aspect-ratio: 3 / 4;
    border: 0;
    border-radius: 14px;
    overflow: hidden;
    padding: 0;
    background: var(--bg-elevated);
    text-align: left;
    cursor: pointer;
    transition: transform 280ms cubic-bezier(0.22, 1, 0.36, 1), box-shadow 280ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  .poster-card:hover { transform: translateY(-4px); }
  .poster-card.active {
    box-shadow:
      0 0 0 1.5px rgba(var(--p-rgb) / 0.85),
      0 22px 54px -20px rgba(var(--p-rgb) / 0.42);
  }

  .poster-art {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    background:
      radial-gradient(circle at 32% 24%, rgba(var(--p-rgb) / 0.65) 0%, transparent 56%),
      linear-gradient(160deg, rgba(var(--p-rgb) / 0.25) 0%, rgba(21, 20, 18, 0.94) 88%);
    transition: transform 420ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  :global(:root[data-theme="light"]) .poster-art {
    background:
      radial-gradient(circle at 32% 24%, rgba(var(--p-rgb) / 0.58) 0%, transparent 56%),
      linear-gradient(160deg, rgba(var(--p-rgb) / 0.34) 0%, rgba(220, 214, 204, 0.96) 92%);
  }
  .poster-card:hover .poster-art { transform: scale(1.045); }

  .poster-img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  .poster-mono {
    font-size: 56px;
    font-weight: 300;
    letter-spacing: -0.04em;
    color: rgba(255, 252, 247, 0.92);
    user-select: none;
  }
  :global(:root[data-theme="light"]) .poster-mono {
    color: rgba(29, 28, 25, 0.86);
  }

  .poster-scrim {
    position: absolute;
    inset: 0;
    background: linear-gradient(180deg, rgba(10, 9, 8, 0.24) 0%, transparent 30%, transparent 46%, rgba(10, 9, 8, 0.86) 100%);
    pointer-events: none;
  }

  .p-top {
    position: absolute;
    top: 11px;
    left: 12px;
    right: 12px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    pointer-events: none;
  }
  .p-active-tag {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 11px;
    font-weight: 500;
    letter-spacing: 0.03em;
    color: #f4f1ea;
    text-shadow: 0 1px 8px rgba(0, 0, 0, 0.65);
  }
  .poster-dot {
    width: 6px;
    height: 6px;
    border-radius: 999px;
    background: rgb(var(--p-rgb));
    box-shadow: 0 0 9px rgb(var(--p-rgb));
    flex-shrink: 0;
  }
  .p-3d {
    margin-left: auto;
    font-size: 10px;
    font-weight: 600;
    letter-spacing: 0.08em;
    color: rgba(244, 241, 234, 0.90);
    padding: 2px 6px;
    border-radius: 5px;
    background: rgba(14, 13, 11, 0.52);
  }

  .p-bot {
    position: absolute;
    left: 14px;
    right: 14px;
    bottom: 13px;
    display: flex;
    flex-direction: column;
    gap: 3px;
    color: #f4f1ea;
  }
  .poster-name {
    font-size: 17px;
    font-weight: 550;
    letter-spacing: -0.015em;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .poster-sub {
    font-size: 11.5px;
    color: rgba(244, 241, 234, 0.74);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .p-hover-acts {
    display: flex;
    align-items: center;
    gap: 14px;
    margin-top: 0;
    max-height: 0;
    opacity: 0;
    overflow: hidden;
    transition: max-height 240ms cubic-bezier(0.22, 1, 0.36, 1), opacity 200ms ease, margin-top 240ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  .poster-card:hover .p-hover-acts,
  .poster-card:focus-within .p-hover-acts {
    max-height: 28px;
    opacity: 1;
    margin-top: 8px;
  }
  .p-qbtn {
    border: 0;
    background: transparent;
    padding: 2px 0;
    font-size: 12px;
    font-weight: 500;
    color: rgba(244, 241, 234, 0.84);
    text-decoration: none;
    cursor: pointer;
  }
  .p-qbtn:hover { color: #ffffff; }
  .p-qbtn.primary {
    color: #ffffff;
    border-bottom: 1.5px solid rgb(var(--p-rgb));
  }

  .poster-add {
    aspect-ratio: 3 / 4;
    border-radius: 14px;
    border: 1px dashed var(--glass-border);
    background: transparent;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    color: var(--fg-muted);
    text-decoration: none;
    transition: all 220ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  .poster-add:hover {
    border-color: rgba(var(--tint-rgb) / 0.55);
    color: var(--fg-primary);
    transform: translateY(-4px);
    background: rgba(var(--tint-rgb) / 0.04);
  }
  .poster-add .plus { font-size: 28px; font-weight: 300; line-height: 1; }
  .poster-add span:last-child { font-size: 12.5px; letter-spacing: 0.04em; }

  .posters-empty {
    padding: 64px 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    color: var(--fg-muted);
    font-size: 14px;
  }
  .posters-link {
    border: 0;
    background: transparent;
    color: var(--fg-primary);
    border-bottom: 1px solid var(--glass-border);
    padding: 2px 0;
    cursor: pointer;
  }

  /* Полноэкранное превью (portaled в document.body, без полос по бокам) */
  :global(.poster-modal-scrim) {
    position: fixed;
    inset: 0;
    z-index: 90;
    background:
      radial-gradient(640px 480px at 36% 48%, rgba(var(--p-rgb) / 0.16) 0%, transparent 70%),
      rgba(14, 13, 11, 0.88);
    -webkit-backdrop-filter: blur(12px);
    backdrop-filter: blur(12px);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 28px;
    animation: pm-fade 180ms ease;
  }
  :global(:root[data-theme="light"] .poster-modal-scrim) {
    background:
      radial-gradient(640px 480px at 36% 48%, rgba(var(--p-rgb) / 0.18) 0%, transparent 70%),
      rgba(243, 240, 232, 0.92);
  }
  :global(.poster-modal-scrim .poster-modal-inner) {
    position: relative;
    display: grid;
    grid-template-columns: minmax(220px, 286px) minmax(240px, 380px);
    gap: clamp(28px, 5vw, 60px);
    align-items: center;
    max-width: 760px;
    width: 100%;
    outline: none;
    animation: pm-rise 220ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  :global(.poster-modal-scrim .poster-modal-portrait) {
    position: relative;
    width: 100%;
    aspect-ratio: 3 / 4;
    border-radius: 14px;
    overflow: hidden;
    display: grid;
    place-items: center;
    background:
      radial-gradient(circle at 32% 24%, rgba(var(--p-rgb) / 0.65) 0%, transparent 56%),
      linear-gradient(160deg, rgba(var(--p-rgb) / 0.25) 0%, rgba(21, 20, 18, 0.94) 88%);
    box-shadow: 0 28px 70px -24px rgba(0, 0, 0, 0.72), 0 0 0 1px rgba(var(--p-rgb) / 0.3);
  }
  :global(.poster-modal-scrim .pm-img) {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  :global(.poster-modal-scrim .pm-mono) {
    font-size: 76px;
    font-weight: 300;
    letter-spacing: -0.04em;
    color: rgba(255, 252, 247, 0.92);
  }
  :global(.poster-modal-scrim .pm-role) {
    font-size: 11.5px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--fg-secondary);
    margin-bottom: 6px;
  }
  :global(.poster-modal-scrim .pm-name) {
    margin: 0 0 8px;
    font-size: clamp(28px, 4vw, 42px);
    font-weight: 500;
    letter-spacing: -0.025em;
    color: var(--fg-primary);
  }
  :global(.poster-modal-scrim .pm-meta) {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    font-size: 13px;
    color: var(--fg-secondary);
    margin-bottom: 14px;
  }
  :global(.poster-modal-scrim .pm-quote) {
    margin: 0 0 24px;
    font-size: 13.5px;
    line-height: 1.54;
    color: var(--fg-muted);
    display: -webkit-box;
    -webkit-line-clamp: 4;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  :global(.poster-modal-scrim .pm-acts) {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 22px;
  }
  :global(.poster-modal-scrim .pm-link) {
    border: 0;
    background: transparent;
    padding: 4px 0;
    font-size: 13.5px;
    font-weight: 500;
    color: var(--fg-secondary);
    text-decoration: none;
    cursor: pointer;
  }
  :global(.poster-modal-scrim .pm-link:hover) { color: var(--fg-primary); }
  :global(.poster-modal-scrim .pm-link.primary) {
    color: var(--fg-primary);
    border-bottom: 1.5px solid rgb(var(--p-rgb));
  }
  :global(.poster-modal-scrim .pm-link.busy) { opacity: 0.55; pointer-events: none; }
  :global(.poster-modal-scrim .pm-active-state) {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    font-size: 13px;
    color: var(--fg-secondary);
  }
  :global(.poster-modal-scrim .pm-dot) {
    width: 6px;
    height: 6px;
    border-radius: 999px;
    background: rgb(var(--p-rgb));
    box-shadow: 0 0 9px rgb(var(--p-rgb));
  }
  :global(.poster-modal-scrim .pm-close) {
    position: absolute;
    top: -12px;
    right: -12px;
    width: 34px;
    height: 34px;
    border: 0;
    border-radius: 999px;
    background: transparent;
    color: var(--fg-muted);
    display: grid;
    place-items: center;
    cursor: pointer;
  }
  :global(.poster-modal-scrim .pm-close:hover) { color: var(--fg-primary); }

  @keyframes pm-fade { from { opacity: 0; } to { opacity: 1; } }
  @keyframes pm-rise { from { opacity: 0; transform: translateY(12px); } to { opacity: 1; transform: translateY(0); } }

  @media (max-width: 720px) {
    .posters-few { gap: 12px; }
    .posters-few .poster-card,
    .posters-few .poster-add { width: calc(50% - 6px); }
    .posters-many { grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 12px; }
    :global(.poster-modal-scrim .poster-modal-inner) {
      grid-template-columns: 1fr;
      text-align: center;
      justify-items: center;
    }
    :global(.poster-modal-scrim .poster-modal-portrait) { width: 176px; }
    :global(.poster-modal-scrim .pm-meta),
    :global(.poster-modal-scrim .pm-acts) { justify-content: center; }
    :global(.poster-modal-scrim .pm-close) { top: -38px; right: 0; }
  }
</style>
