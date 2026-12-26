<script>
  import { onMount, untrack } from "svelte";
  import { resizeAvatarFile } from "#helpers/avatar.js";
  import { icon, toast } from "#helpers/core.js";
  import { loadWakeProfiles } from "#helpers/wake-training.js";
  import { S } from "#state/panelState.js";

  const colors = [1, 2, 3, 4, 5, 6];
  const AURA_META = {
    1: { rgb: "79 209 197", name: "Мятный" },
    2: { rgb: "143 206 122", name: "Хвойный" },
    3: { rgb: "226 163 54", name: "Янтарный" },
    4: { rgb: "234 138 154", name: "Розовый" },
    5: { rgb: "121 180 240", name: "Лазурный" },
    6: { rgb: "181 154 232", name: "Аметист" },
  };
  const replyStyles = [
    ["concise", "Коротко"],
    ["", "Обычно"],
    ["detailed", "Подробно"],
    ["story", "Истории"],
  ];
  const TONE_CHIPS = [
    ["+ Ирония", "Говори с лёгкой иронией и живым чувством юмора, без злобы."],
    ["+ Без воды", "Отвечай кратко и по делу, без лишних вступлений."],
    ["+ Забота", "Проявляй тепло и поддержку, мягко интересуйся самочувствием."],
    ["+ Сказки", "Если просят историю, рассказывай образно, с атмосферой и деталями."],
  ];

  let { initial, promptText = "", onedit, onprompt } = $props();
  let draft = $state({ ...untrack(() => initial) });
  let text = $state(untrack(() => promptText));
  let dragOver = $state(false);
  let uploading = $state(false);
  let wakeModels = $state.raw([]);
  let wakeTrainingEnabled = $derived(Boolean(S.settings?.wake_training));

  let initialLetter = $derived(((draft.name || "?").trim()[0] || "?").toUpperCase());
  let auraInfo = $derived(AURA_META[draft.color || 1] || AURA_META[1]);
  let currentStyle = $derived(draft.reply_style === "balanced" ? "" : (draft.reply_style || ""));
  let styleIndex = $derived(Math.max(0, replyStyles.findIndex(([id]) => id === currentStyle)));

  function appendTone(sentence) {
    const base = text.trimEnd();
    if (base.includes(sentence)) return;
    const next = base ? `${base}\n${sentence}` : sentence;
    editPrompt(next);
  }

  onMount(() => {
    if (!wakeTrainingEnabled) return;
    const ac = new AbortController();
    loadWakeProfiles(ac.signal)
      .then((res) => {
        if (!ac.signal.aborted) {
          wakeModels = (res.profiles || []).filter((m) => m.id);
        }
      })
      .catch(() => {});
    return () => ac.abort();
  });

  function edit(field, value) {
    if (draft[field] === value) return;
    draft[field] = value;
    onedit({ [field]: value });
  }

  function editPrompt(value) {
    text = value;
    onprompt?.(value);
  }

  export function updateSavedName(name, updateDraft) {
    if (updateDraft) draft.name = name;
  }

  async function pickFile(file) {
    if (!file || uploading) return;
    uploading = true;
    try {
      const dataUrl = await resizeAvatarFile(file);
      edit("avatar", dataUrl);
      toast("Портрет загружен — нажмите «Сохранить»");
    } catch (error) {
      toast(error.message, true);
    } finally {
      uploading = false;
    }
  }

  function onFileChange(event) {
    const input = event.currentTarget;
    const file = input.files?.[0];
    input.value = "";
    if (file) void pickFile(file);
  }

  function onDrop(event) {
    event.preventDefault();
    dragOver = false;
    const file = event.dataTransfer?.files?.[0];
    if (file) void pickFile(file);
  }
</script>

<section class="pb-root" id="profile-basics" style={`--sheet-rgb: ${auraInfo.rgb}`}>
  <!-- 1. Portrait -->
  <div
    class="pb-photo-row"
    class:over={dragOver}
    role="region"
    aria-label="Портрет ассистента"
    ondragover={(e) => { e.preventDefault(); dragOver = true; }}
    ondragleave={() => { dragOver = false; }}
    ondrop={onDrop}
  >
    <label class="pb-avatar" class:disabled={uploading} title={uploading ? "Обработка…" : "Загрузить фото"}>
      {#if draft.avatar}
        <img src={draft.avatar} alt={draft.name || "Портрет"} />
      {:else}
        <span class="pb-avatar-mono" aria-hidden="true">{initialLetter}</span>
      {/if}
      <input type="file" accept="image/*" hidden disabled={uploading} onchange={onFileChange} />
    </label>

    <div class="pb-photo-meta">
      <div class="pb-label">Портрет</div>
      <div class="pb-photo-actions">
        <label class="pb-action accent" class:disabled={uploading}>
          <span>{uploading ? "Обработка…" : draft.avatar ? "Заменить фото" : "Загрузить фото"}</span>
          <input type="file" accept="image/*" hidden disabled={uploading} onchange={onFileChange} />
        </label>
        {#if draft.avatar}
          <button type="button" class="pb-action danger" disabled={uploading} onclick={() => edit("avatar", "")}>
            Убрать
          </button>
        {/if}
      </div>
    </div>
  </div>

  <!-- 2. Aura color -->
  <div class="pb-field">
    <div class="pb-field-head">
      <span class="pb-label">Цвет ауры</span>
      <span class="pb-hint">{auraInfo.name}</span>
    </div>
    <div class="pb-swatches" id="p-color" role="group" aria-label="Цвет ассистента">
      {#each colors as color (color)}
        <button
          class={"pb-swatch c" + color}
          class:on={(draft.color || 1) === color}
          data-c={color}
          type="button"
          aria-label={AURA_META[color]?.name || "Цвет " + color}
          aria-pressed={(draft.color || 1) === color}
          style={`--sw-rgb: ${AURA_META[color].rgb}`}
          onclick={() => edit("color", color)}
        ></button>
      {/each}
    </div>
  </div>

  <!-- 3. Character prompt -->
  <div class="pb-field">
    <div class="pb-field-head">
      <label class="pb-label" for="p-prompt-text">Характер</label>
      <span class="pb-hint tabular">{text.length} симв.</span>
    </div>
    <textarea
      id="p-prompt-text"
      class="pb-textarea"
      rows="4"
      maxlength="18000"
      placeholder="Как персонаж общается, шутит и помогает…"
      value={text}
      oninput={(event) => editPrompt(event.currentTarget.value)}
    ></textarea>
    <div class="pb-tone-row" role="group" aria-label="Быстрые черты характера">
      {#each TONE_CHIPS as [label, sentence] (label)}
        <button
          type="button"
          class="pb-tone-chip"
          class:on={text.includes(sentence)}
          onclick={() => appendTone(sentence)}
        >
          {label}
        </button>
      {/each}
    </div>
  </div>

  <!-- 4. Reply rhythm -->
  <div class="pb-field">
    <span class="pb-label">Стиль ответов</span>
    <div class="pb-rhythm" role="group" aria-label="Стиль ответов">
      <span class="pb-rhythm-thumb" style={`transform: translateX(${styleIndex * 100}%)`} aria-hidden="true"></span>
      {#each replyStyles as [id, label] (id)}
        <button
          type="button"
          class:on={currentStyle === id}
          aria-pressed={currentStyle === id}
          onclick={() => edit("reply_style", id)}
        >
          {label}
        </button>
      {/each}
    </div>
  </div>

  <!-- 5. Wake phrase (only when wake training is enabled) -->
  {#if wakeTrainingEnabled}
    <div class="pb-wake-row">
      <label class="pb-label" for="p-wake">Фраза активации</label>
      <div class="pb-wake-right">
        <select
          id="p-wake"
          class="pb-wake-select"
          value={draft.wake_profile || ""}
          onchange={(event) => edit("wake_profile", event.currentTarget.value)}
        >
          <option value="">Общее</option>
          {#each wakeModels as m (m.id)}
            <option value={m.id}>{m.phrase}</option>
          {/each}
        </select>
        <a class="pb-action accent pb-wake-link" href="/training">
          {@html icon("mic")}
          <span>Обучить</span>
        </a>
      </div>
    </div>
  {/if}
</section>

<style>
  .pb-root {
    display: flex;
    flex-direction: column;
    gap: 28px;
  }

  .pb-photo-row {
    display: flex;
    align-items: center;
    gap: 16px;
    border-radius: 12px;
    transition: background 180ms ease;
  }
  .pb-photo-row.over {
    background: rgba(var(--sheet-rgb) / 0.10);
    outline: 1px dashed rgba(var(--sheet-rgb) / 0.6);
    outline-offset: 6px;
  }
  .pb-avatar {
    width: 60px;
    height: 60px;
    border-radius: 999px;
    overflow: hidden;
    flex-shrink: 0;
    cursor: pointer;
    display: grid;
    place-items: center;
    background: radial-gradient(circle at 38% 34%, rgba(var(--sheet-rgb) / 0.35), rgba(28, 26, 23, 0.94));
    border: 1px solid var(--glass-border);
    box-shadow: 0 0 22px rgba(var(--sheet-rgb) / 0.16);
  }
  .pb-avatar.disabled {
    opacity: 0.6;
    cursor: wait;
  }
  .pb-avatar img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  .pb-avatar-mono {
    font-size: 22px;
    font-weight: 500;
    color: var(--fg-primary);
  }
  .pb-photo-meta {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }
  .pb-photo-actions {
    display: flex;
    align-items: center;
    gap: 14px;
  }

  .pb-label {
    font-size: 13px;
    font-weight: 500;
    color: var(--fg-primary);
  }
  .pb-hint {
    font-size: 12px;
    color: var(--fg-muted);
  }
  .pb-action {
    border: 0;
    background: transparent;
    padding: 0;
    font-size: 13px;
    font-weight: 500;
    color: var(--fg-secondary);
    cursor: pointer;
    text-decoration: none;
    transition: color 160ms ease, opacity 160ms ease;
  }
  .pb-action:hover { color: var(--fg-primary); }
  .pb-action.accent { color: rgb(var(--hero-rgb)); }
  .pb-action.accent:hover { color: var(--fg-primary); }
  .pb-action.danger:hover { color: var(--status-danger, #e2786a); }
  .pb-action.disabled,
  .pb-action:disabled { opacity: 0.45; cursor: default; pointer-events: none; }

  .pb-field {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .pb-field-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  /* Aura swatches */
  .pb-swatches {
    display: flex;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
  }
  .pb-swatch {
    width: 26px;
    height: 26px;
    border-radius: 999px;
    border: 0;
    padding: 0;
    cursor: pointer;
    background: rgb(var(--sw-rgb));
    transition: transform 160ms cubic-bezier(0.22, 1, 0.36, 1), box-shadow 160ms ease;
  }
  .pb-swatch:hover { transform: scale(1.1); }
  .pb-swatch.on {
    box-shadow: 0 0 0 2px var(--bg-window), 0 0 0 3.5px var(--fg-primary);
  }

  /* Clean soft-surface textarea */
  .pb-textarea {
    width: 100%;
    min-height: 92px;
    resize: vertical;
    border-radius: 10px;
    border: 1px solid var(--glass-sep);
    background: rgba(255, 248, 240, 0.045);
    padding: 12px 14px;
    font-size: 14px;
    line-height: 1.5;
    color: var(--fg-primary);
    outline: none;
    transition: border-color 180ms ease, background 180ms ease;
  }
  :global(:root[data-theme="light"]) .pb-textarea {
    background: rgba(28, 25, 23, 0.04);
  }
  .pb-textarea::placeholder { color: var(--fg-muted); }
  .pb-textarea:focus {
    border-color: rgba(var(--hero-rgb) / 0.65);
    background: transparent;
  }

  /* Quick tone chips */
  .pb-tone-row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .pb-tone-chip {
    border: 1px solid var(--glass-sep);
    background: transparent;
    border-radius: 999px;
    padding: 4px 10px;
    font-size: 12px;
    color: var(--fg-secondary);
    cursor: pointer;
    transition: border-color 150ms ease, color 150ms ease, background 150ms ease;
  }
  .pb-tone-chip:hover {
    color: var(--fg-primary);
    border-color: var(--glass-border);
  }
  .pb-tone-chip.on {
    color: var(--fg-primary);
    border-color: rgba(var(--hero-rgb) / 0.6);
    background: rgba(var(--hero-rgb) / 0.14);
  }

  /* Recessed sliding segmented control */
  .pb-rhythm {
    position: relative;
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    padding: 3px;
    border-radius: 10px;
    background: rgba(255, 248, 240, 0.045);
    border: 1px solid var(--glass-sep);
  }
  :global(:root[data-theme="light"]) .pb-rhythm {
    background: rgba(28, 25, 23, 0.045);
  }
  .pb-rhythm-thumb {
    position: absolute;
    top: 3px;
    bottom: 3px;
    left: 3px;
    width: calc((100% - 6px) / 4);
    border-radius: 7px;
    background: var(--bg-elevated, rgba(24, 22, 19, 0.96));
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.25), inset 0 0 0 1px var(--glass-border);
    transition: transform 220ms cubic-bezier(0.22, 1, 0.36, 1);
    pointer-events: none;
  }
  :global(:root[data-theme="light"]) .pb-rhythm-thumb {
    background: rgba(255, 255, 255, 0.92);
    box-shadow: 0 1px 4px rgba(28, 25, 23, 0.12), inset 0 0 0 1px rgba(28, 25, 23, 0.08);
  }
  .pb-rhythm button {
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
  .pb-rhythm button:hover,
  .pb-rhythm button.on {
    color: var(--fg-primary);
  }

  /* Wake phrase row */
  .pb-wake-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding-top: 16px;
    border-top: 1px solid var(--glass-sep);
  }
  .pb-wake-right {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
  }
  .pb-wake-select {
    background: transparent;
    border: 0;
    font-size: 13.5px;
    color: var(--fg-primary);
    text-align: right;
    cursor: pointer;
    outline: none;
  }
  .pb-wake-link {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12.5px;
  }
  .pb-wake-link :global(.ic) {
    width: 13px;
    height: 13px;
  }
  .tabular {
    font-variant-numeric: tabular-nums;
  }
</style>
