<script>
  import { onMount, untrack } from "svelte";
  import {
    TEST_VRM_NAME,
    TEST_VRM_URL,
    VRMA_SLOTS,
    clearAvatar3D,
    deleteVrmaClip,
    getVrmaMeta,
    onAvatar3DChange,
    resolveAvatar3DMeta,
    saveAvatar3DFile,
    saveAvatar3DUrl,
    saveVrmaClip,
    updateAvatar3DOptions,
  } from "#helpers/avatar3d.js";
  import { toast } from "#helpers/core.js";

  const FRAME_OPTIONS = [
    ["portrait", "Портрет"],
    ["waist", "Пояс"],
    ["full", "Рост"],
  ];

  let { initial, onedit, onFrameChange } = $props();
  let draft = $state({ ...untrack(() => initial) });
  let avatar3d = $state(resolveAvatar3DMeta(untrack(() => initial)));
  let avatar3dBusy = $state(false);
  let avatar3dUrl = $state("");
  let vrmaMeta = $state(getVrmaMeta(untrack(() => initial?.id)));
  let animsOpen = $state(false);
  let importOpen = $state(false);

  let profileId = $derived(draft.id || initial?.id || "");
  let currentFrame = $derived(avatar3d?.frame || draft.avatar_3d_frame || "waist");
  let frameIndex = $derived(Math.max(0, FRAME_OPTIONS.findIndex(([id]) => id === currentFrame)));
  let loadedVrmaCount = $derived(
    VRMA_SLOTS.reduce((acc, slot) => acc + (vrmaMeta?.[slot.id] ? 1 : 0), 0),
  );

  $effect(() => {
    avatar3d = resolveAvatar3DMeta(draft);
    vrmaMeta = getVrmaMeta(profileId);
  });

  onMount(() => {
    return onAvatar3DChange((pid) => {
      if (!pid || pid === profileId) {
        avatar3d = resolveAvatar3DMeta(draft);
        vrmaMeta = getVrmaMeta(profileId);
      }
    });
  });

  async function pick3DFile(event) {
    const input = event.currentTarget;
    const file = input.files?.[0];
    input.value = "";
    if (!file || !profileId || avatar3dBusy) return;
    avatar3dBusy = true;
    try {
      const meta = await saveAvatar3DFile(profileId, file);
      avatar3d = meta;
      draft.avatar_3d_url = "";
      draft.avatar_3d_frame = meta.frame;
      draft.avatar_3d_toon = meta.toon;
      onedit({ avatar_3d_url: "", avatar_3d_frame: meta.frame, avatar_3d_toon: meta.toon });
      onFrameChange?.(meta.frame || "waist");
      toast(`3D-аватар загружен локально: ${meta.name}`);
    } catch (e) {
      toast(e?.message || "Ошибка загрузки 3D-модели", true);
    } finally {
      avatar3dBusy = false;
    }
  }

  async function load3DFromUrl(url, name) {
    const clean = String(url || "").trim();
    if (!clean || !profileId || avatar3dBusy) return;
    avatar3dBusy = true;
    try {
      const meta = await saveAvatar3DUrl(profileId, clean, name ? { name } : {});
      avatar3d = meta;
      avatar3dUrl = "";
      draft.avatar_3d_url = meta.url;
      draft.avatar_3d_frame = meta.frame;
      draft.avatar_3d_toon = meta.toon;
      onedit({ avatar_3d_url: meta.url, avatar_3d_frame: meta.frame, avatar_3d_toon: meta.toon });
      onFrameChange?.(meta.frame || "waist");
      importOpen = false;
      toast(`3D-модель подключена: ${meta.name} — нажмите «Сохранить» для синхронизации`);
    } catch (e) {
      toast(e?.message || "Ошибка загрузки модели", true);
    } finally {
      avatar3dBusy = false;
    }
  }

  function set3DFrame(frame) {
    if (!profileId) return;
    avatar3d = updateAvatar3DOptions(profileId, { frame }) || { ...(avatar3d || {}), frame };
    draft.avatar_3d_frame = frame;
    onedit({ avatar_3d_frame: frame });
    onFrameChange?.(frame);
  }

  function toggle3DToon() {
    if (!profileId || !avatar3d) return;
    const nextToon = avatar3d.toon === false;
    avatar3d = updateAvatar3DOptions(profileId, { toon: nextToon }) || { ...avatar3d, toon: nextToon };
    draft.avatar_3d_toon = nextToon;
    onedit({ avatar_3d_toon: nextToon });
  }

  function toggle3DRoam() {
    if (!profileId || !avatar3d) return;
    const nextRoam = avatar3d.roam === false;
    avatar3d = updateAvatar3DOptions(profileId, { roam: nextRoam }) || { ...avatar3d, roam: nextRoam };
    draft.avatar_3d_roam = nextRoam;
    onedit({ avatar_3d_roam: nextRoam });
  }

  async function remove3D() {
    if (!profileId || avatar3dBusy) return;
    await clearAvatar3D(profileId);
    avatar3d = null;
    draft.avatar_3d_url = "";
    onedit({ avatar_3d_url: "" });
    toast("3D-аватар убран — возвращён 2.5D орб");
  }

  async function pickVrmaFile(slot, event) {
    const input = event.currentTarget;
    const file = input.files?.[0];
    input.value = "";
    if (!file || !profileId) return;
    try {
      vrmaMeta = await saveVrmaClip(profileId, slot, file);
      toast(`Анимация «${slot}» загружена`);
    } catch (e) {
      toast(e?.message || "Ошибка загрузки анимации", true);
    }
  }

  async function removeVrma(slot) {
    if (!profileId) return;
    await deleteVrmaClip(profileId, slot);
    vrmaMeta = getVrmaMeta(profileId);
    toast(`Анимация «${slot}» удалена`);
  }
</script>

<section class="p3d-root" id="profile-avatar3d" aria-label="3D-модель персонажа">
  <!-- 1. Active model summary row -->
  <div class="p3d-model-row">
    <div class="p3d-model-info">
      <span class="p3d-dot" class:on={Boolean(avatar3d?.enabled)} aria-hidden="true"></span>
      <div class="p3d-model-text">
        <div class="p3d-model-name">
          {#if avatar3d?.enabled}
            {avatar3d.name || "3D-модель"}
          {:else}
            2.5D орб
          {/if}
        </div>
        <div class="p3d-model-sub">
          {#if avatar3d?.enabled}
            Активная модель · {(avatar3d.format || "3d").toUpperCase()}
          {:else}
            Модель не загружена
          {/if}
        </div>
      </div>
    </div>

    <div class="p3d-model-actions">
      <label class="p3d-action accent" class:disabled={avatar3dBusy}>
        <span>{avatar3dBusy ? "Загрузка…" : avatar3d?.enabled ? "Заменить" : "Загрузить"}</span>
        <input type="file" accept=".vrm,.glb" hidden disabled={avatar3dBusy} onchange={pick3DFile} />
      </label>
      {#if avatar3d?.enabled}
        <button type="button" class="p3d-action danger" disabled={avatar3dBusy} onclick={remove3D}>
          Убрать
        </button>
      {/if}
    </div>
  </div>

  <!-- 2. Framing on main stage -->
  {#if avatar3d?.enabled}
    <div class="p3d-field">
      <div class="p3d-field-head">
        <span class="p3d-label">Кадр на главной</span>
        <span class="p3d-hint">Синхронно со сценой</span>
      </div>
      <div class="p3d-seg" role="group" aria-label="Кадр 3D-аватара">
        <span class="p3d-seg-thumb" style={`transform: translateX(${frameIndex * 100}%)`} aria-hidden="true"></span>
        {#each FRAME_OPTIONS as [id, label] (id)}
          <button
            type="button"
            class:on={currentFrame === id}
            aria-pressed={currentFrame === id}
            onclick={() => set3DFrame(id)}
          >
            {label}
          </button>
        {/each}
      </div>
    </div>

    <!-- 3. Behavior toggles -->
    {#if avatar3d.format === "vrm"}
      <div class="p3d-toggle-row">
        <div>
          <div class="p3d-label">Ходит по сцене</div>
          <div class="p3d-hint">Плавно перемещается в режиме ожидания</div>
        </div>
        <button
          type="button"
          class="p3d-switch"
          class:on={avatar3d.roam !== false}
          role="switch"
          aria-checked={avatar3d.roam !== false}
          aria-label="Ходит по сцене"
          onclick={toggle3DRoam}
        ></button>
      </div>
    {:else if avatar3d.format === "glb"}
      <div class="p3d-toggle-row">
        <div>
          <div class="p3d-label">Аниме-шейдер</div>
          <div class="p3d-hint">Стилизованный контур и освещение</div>
        </div>
        <button
          type="button"
          class="p3d-switch"
          class:on={avatar3d.toon !== false}
          role="switch"
          aria-checked={avatar3d.toon !== false}
          aria-label="Аниме-шейдер"
          onclick={toggle3DToon}
        ></button>
      </div>
    {/if}

    <!-- 4. Progressive disclosure: Animations -->
    {#if avatar3d.format === "vrm"}
      <div class="p3d-disclosure" class:open={animsOpen}>
        <button
          type="button"
          class="p3d-disclosure-trigger"
          aria-expanded={animsOpen}
          onclick={() => { animsOpen = !animsOpen; }}
        >
          <span>Анимации</span>
          <span class="p3d-disclosure-right">
            <span class="tabular">{loadedVrmaCount} из {VRMA_SLOTS.length}</span>
            <svg class="p3d-chev" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="m6 9 6 6 6-6" />
            </svg>
          </span>
        </button>
        {#if animsOpen}
          <div class="p3d-disclosure-body">
            {#each VRMA_SLOTS as slot (slot.id)}
              {@const loaded = Boolean(vrmaMeta?.[slot.id])}
              <div class="p3d-anim-row">
                <span class="p3d-anim-left">
                  <span class="p3d-anim-dot" class:on={loaded} aria-hidden="true"></span>
                  <span>{slot.label}</span>
                </span>
                <span class="p3d-anim-actions">
                  <label class="p3d-action" title={loaded ? vrmaMeta[slot.id].name : `Загрузить ${slot.label}`}>
                    <span>{loaded ? "Заменить" : "Загрузить"}</span>
                    <input type="file" accept=".vrma" hidden onchange={(e) => pickVrmaFile(slot.id, e)} />
                  </label>
                  {#if loaded}
                    <button type="button" class="p3d-action danger" onclick={() => removeVrma(slot.id)}>
                      Убрать
                    </button>
                  {/if}
                </span>
              </div>
            {/each}
          </div>
        {/if}
      </div>
    {/if}
  {/if}

  <!-- 5. Progressive disclosure: Load by URL or Test -->
  <div class="p3d-disclosure" class:open={importOpen}>
    <button
      type="button"
      class="p3d-disclosure-trigger"
      aria-expanded={importOpen}
      onclick={() => { importOpen = !importOpen; }}
    >
      <span>Загрузить по ссылке или тест</span>
      <span class="p3d-disclosure-right">
        <svg class="p3d-chev" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="m6 9 6 6 6-6" />
        </svg>
      </span>
    </button>
    {#if importOpen}
      <div class="p3d-disclosure-body">
        <div class="p3d-url-row">
          <input
            type="url"
            class="p3d-url-input"
            placeholder="https://…/avatar.vrm"
            bind:value={avatar3dUrl}
            disabled={avatar3dBusy}
            aria-label="Ссылка на 3D-модель"
          />
          <button
            type="button"
            class="p3d-ghost-btn"
            disabled={avatar3dBusy || !avatar3dUrl.trim()}
            onclick={() => load3DFromUrl(avatar3dUrl)}
          >
            Загрузить
          </button>
        </div>
        <button
          type="button"
          class="p3d-ghost-btn self-start"
          disabled={avatar3dBusy}
          onclick={() => load3DFromUrl(TEST_VRM_URL, TEST_VRM_NAME)}
        >
          Попробовать тестовую модель
        </button>
      </div>
    {/if}
  </div>
</section>

<style>
  .p3d-root {
    display: flex;
    flex-direction: column;
    gap: 28px;
  }

  .p3d-model-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 14px 0;
    border-top: 1px solid var(--glass-sep);
    border-bottom: 1px solid var(--glass-sep);
  }
  .p3d-model-info {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
  }
  .p3d-dot {
    width: 8px;
    height: 8px;
    border-radius: 999px;
    background: var(--fg-muted);
    flex-shrink: 0;
  }
  .p3d-dot.on {
    background: var(--status-ok, #79c491);
    box-shadow: 0 0 8px rgba(121, 196, 145, 0.65);
  }
  .p3d-model-text {
    min-width: 0;
  }
  .p3d-model-name {
    font-size: 14px;
    font-weight: 500;
    color: var(--fg-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .p3d-model-sub {
    margin-top: 2px;
    font-size: 12px;
    color: var(--fg-muted);
  }
  .p3d-model-actions {
    display: flex;
    align-items: center;
    gap: 14px;
    flex-shrink: 0;
  }

  .p3d-action {
    border: 0;
    background: transparent;
    padding: 2px 0;
    font-size: 13px;
    font-weight: 500;
    color: var(--fg-secondary);
    cursor: pointer;
    transition: color 160ms ease, opacity 160ms ease;
  }
  .p3d-action:hover { color: var(--fg-primary); }
  .p3d-action.accent { color: rgb(var(--hero-rgb)); }
  .p3d-action.accent:hover { color: var(--fg-primary); }
  .p3d-action.danger:hover { color: var(--status-danger, #e2786a); }
  .p3d-action.disabled,
  .p3d-action:disabled { opacity: 0.45; cursor: default; pointer-events: none; }

  .p3d-field {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .p3d-field-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  .p3d-label {
    font-size: 13px;
    font-weight: 500;
    color: var(--fg-primary);
  }
  .p3d-hint {
    font-size: 12px;
    color: var(--fg-muted);
    line-height: 1.4;
  }

  /* Recessed sliding segmented control */
  .p3d-seg {
    position: relative;
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    padding: 3px;
    border-radius: 10px;
    background: rgba(255, 248, 240, 0.045);
    border: 1px solid var(--glass-sep);
  }
  :global(:root[data-theme="light"]) .p3d-seg {
    background: rgba(28, 25, 23, 0.045);
  }
  .p3d-seg-thumb {
    position: absolute;
    top: 3px;
    bottom: 3px;
    left: 3px;
    width: calc((100% - 6px) / 3);
    border-radius: 7px;
    background: var(--bg-elevated, rgba(24, 22, 19, 0.96));
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.25), inset 0 0 0 1px var(--glass-border);
    transition: transform 220ms cubic-bezier(0.22, 1, 0.36, 1);
    pointer-events: none;
  }
  :global(:root[data-theme="light"]) .p3d-seg-thumb {
    background: rgba(255, 255, 255, 0.92);
    box-shadow: 0 1px 4px rgba(28, 25, 23, 0.12), inset 0 0 0 1px rgba(28, 25, 23, 0.08);
  }
  .p3d-seg button {
    position: relative;
    z-index: 1;
    height: 34px;
    border: 0;
    background: transparent;
    border-radius: 7px;
    font-size: 13px;
    font-weight: 500;
    color: var(--fg-secondary);
    cursor: pointer;
    transition: color 180ms ease;
  }
  .p3d-seg button:hover,
  .p3d-seg button.on {
    color: var(--fg-primary);
  }

  /* Toggle row */
  .p3d-toggle-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
  }
  .p3d-switch {
    position: relative;
    width: 42px;
    height: 24px;
    border-radius: 999px;
    border: 1px solid var(--glass-border);
    background: rgba(255, 248, 240, 0.08);
    flex-shrink: 0;
    cursor: pointer;
    transition: background 200ms cubic-bezier(0.22, 1, 0.36, 1), border-color 200ms ease;
  }
  :global(:root[data-theme="light"]) .p3d-switch {
    background: rgba(28, 25, 23, 0.09);
  }
  .p3d-switch::after {
    content: "";
    position: absolute;
    top: 2px;
    left: 2px;
    width: 18px;
    height: 18px;
    border-radius: 999px;
    background: var(--fg-secondary);
    transition: transform 200ms cubic-bezier(0.22, 1, 0.36, 1), background 200ms ease;
  }
  .p3d-switch.on {
    background: rgba(var(--hero-rgb) / 0.28);
    border-color: rgba(var(--hero-rgb) / 0.72);
  }
  .p3d-switch.on::after {
    transform: translateX(18px);
    background: rgb(var(--hero-rgb));
  }

  /* Collapsible disclosures */
  .p3d-disclosure {
    border-top: 1px solid var(--glass-sep);
    padding-top: 16px;
  }
  .p3d-disclosure-trigger {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    border: 0;
    background: transparent;
    padding: 4px 0;
    font-size: 13px;
    font-weight: 500;
    color: var(--fg-secondary);
    cursor: pointer;
    transition: color 160ms ease;
  }
  .p3d-disclosure-trigger:hover { color: var(--fg-primary); }
  .p3d-disclosure-right {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
    font-weight: 400;
    color: var(--fg-muted);
  }
  .p3d-chev {
    width: 14px;
    height: 14px;
    transition: transform 220ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  .p3d-disclosure.open .p3d-chev { transform: rotate(180deg); }
  .p3d-disclosure-body {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding-top: 14px;
  }

  /* Animation rows */
  .p3d-anim-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 9px 10px;
    margin: 0 -10px;
    border-radius: 8px;
    font-size: 13px;
    color: var(--fg-primary);
    transition: background 150ms ease;
  }
  .p3d-anim-row:hover {
    background: rgba(255, 248, 240, 0.045);
  }
  :global(:root[data-theme="light"]) .p3d-anim-row:hover {
    background: rgba(28, 25, 23, 0.045);
  }
  .p3d-anim-left {
    display: inline-flex;
    align-items: center;
    gap: 10px;
  }
  .p3d-anim-dot {
    width: 6px;
    height: 6px;
    border-radius: 999px;
    background: var(--fg-muted);
    opacity: 0.45;
  }
  .p3d-anim-dot.on {
    background: var(--status-ok, #79c491);
    opacity: 1;
  }
  .p3d-anim-actions {
    display: inline-flex;
    align-items: center;
    gap: 12px;
  }
  .p3d-anim-actions .p3d-action {
    font-size: 12px;
    opacity: 0.72;
  }
  .p3d-anim-row:hover .p3d-anim-actions .p3d-action {
    opacity: 1;
  }

  /* URL & test import */
  .p3d-url-row {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .p3d-url-input {
    flex: 1;
    min-width: 0;
    background: transparent;
    border: 0;
    border-bottom: 1px solid var(--glass-border);
    border-radius: 0;
    padding: 8px 0;
    font-size: 13.5px;
    color: var(--fg-primary);
    outline: none;
  }
  .p3d-url-input:focus {
    border-bottom-color: rgb(var(--hero-rgb));
  }
  .p3d-ghost-btn {
    height: 34px;
    padding: 0 14px;
    border-radius: 9px;
    border: 1px solid var(--glass-border);
    background: rgba(255, 248, 240, 0.045);
    color: var(--fg-primary);
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
    transition: background 160ms ease, opacity 160ms ease;
  }
  :global(:root[data-theme="light"]) .p3d-ghost-btn {
    background: rgba(28, 25, 23, 0.045);
  }
  .p3d-ghost-btn:hover:not(:disabled) {
    background: rgba(255, 248, 240, 0.09);
  }
  :global(:root[data-theme="light"]) .p3d-ghost-btn:hover:not(:disabled) {
    background: rgba(28, 25, 23, 0.08);
  }
  .p3d-ghost-btn:disabled {
    opacity: 0.42;
    cursor: default;
  }
  .self-start {
    align-self: flex-start;
  }
  .tabular {
    font-variant-numeric: tabular-nums;
  }
</style>
