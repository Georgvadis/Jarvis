<script>
  import { onMount, untrack } from "svelte";
  import { resizeAvatarFile } from "#helpers/avatar.js";
  import { icon, tip, toast } from "#helpers/core.js";
  import { loadWakeProfiles } from "#helpers/wake-training.js";
  import { S } from "#state/panelState.js";

  const colors = [1, 2, 3, 4, 5, 6];
  const AURA_RGB = {
    1: "79 209 197",
    2: "143 206 122",
    3: "226 163 54",
    4: "234 138 154",
    5: "121 180 240",
    6: "181 154 232",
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

  let initialLetter = $derived((draft.name || "?").trim()[0] || "?");
  let auraRgb = $derived(AURA_RGB[draft.color || 1] || AURA_RGB[1]);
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

<section class="sheet-root" id="profile-basics" style={`--sheet-rgb: ${auraRgb}`}>
  <div
    class="sheet-banner"
    class:over={dragOver}
    role="region"
    aria-label="Портрет и имя ассистента"
    ondragover={(e) => { e.preventDefault(); dragOver = true; }}
    ondragleave={() => { dragOver = false; }}
    ondrop={onDrop}
  >
    <div class="sheet-orb-wrap">
      <label
        class="sheet-orb"
        class:disabled={uploading}
        title={uploading ? "Обработка…" : draft.avatar ? "Сменить фото" : "Загрузить фото"}
      >
        {#if draft.avatar}
          <img src={draft.avatar} alt={draft.name || "Аватар"} />
        {:else}
          <span class="sheet-orb-mono">{initialLetter}</span>
        {/if}
        <span class="sheet-orb-cam" aria-hidden="true">{@html icon("camera")}</span>
        <input type="file" accept="image/*" hidden disabled={uploading} onchange={onFileChange}>
      </label>
      {#if draft.avatar}
        <button
          type="button"
          class="sheet-orb-rm"
          disabled={uploading}
          title="Убрать фото"
          aria-label="Убрать фото"
          onclick={() => edit("avatar", "")}
        >
          {@html icon("trash")}
        </button>
      {/if}
    </div>

    <div class="sheet-identity">
      <input
        id="p-name"
        class="sheet-name"
        type="text"
        maxlength="40"
        value={draft.name}
        placeholder="Имя персонажа"
        aria-label="Имя ассистента"
        oninput={(event) => edit("name", event.currentTarget.value)}
      >
      <input
        id="p-tagline"
        class="sheet-role"
        type="text"
        maxlength="120"
        value={draft.tagline || ""}
        placeholder="Роль · откуда персонаж"
        aria-label="Короткое описание"
        oninput={(event) => edit("tagline", event.currentTarget.value)}
      >
      <span class="sheet-drop-hint">{uploading ? "Обработка фото…" : "Нажмите или перетащите фото · 1:1"}</span>
    </div>
  </div>

  <div class="sheet-aura-row">
    <span class="lbl">Аура сферы</span>
    <div class="sheet-aura-list" id="p-color" role="group" aria-label="Цвет ассистента">
      {#each colors as color (color)}
        <button
          class={"sheet-aura-orb c" + color}
          class:on={(draft.color || 1) === color}
          data-c={color}
          type="button"
          aria-label={"Цвет " + color}
          aria-pressed={(draft.color || 1) === color}
          onclick={() => edit("color", color)}
        ></button>
      {/each}
    </div>
  </div>

  <div class="sheet-field">
    <span class="sheet-field-lbl">Ритм речи {@html tip("Определяет, насколько коротко или развёрнуто персонаж отвечает и рассказывает истории.")}</span>
    <div class="sheet-rhythm" role="group" aria-label="Стиль ответов">
      <span class="sheet-rhythm-thumb" style={`transform: translateX(${styleIndex * 100}%)`} aria-hidden="true"></span>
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

  <div class="sheet-grimoire">
    <div class="sheet-grimoire-head">
      <label for="p-prompt-text">Характер и манера речи {@html tip("Как ассистент говорит, тон, обращение, привычки и роль. Передаётся модели в каждом разговоре.")}</label>
      <span class="sheet-char-count">{text.length} симв.</span>
    </div>
    <textarea
      id="p-prompt-text"
      rows="5"
      maxlength="18000"
      placeholder="Ты — … Опишите манеру речи, характер, тон, длину ответов и особенности персонажа"
      value={text}
      oninput={(event) => editPrompt(event.currentTarget.value)}
    ></textarea>
    <div class="sheet-tone-row" role="group" aria-label="Быстрые черты характера">
      {#each TONE_CHIPS as [label, sentence] (label)}
        <button
          type="button"
          class="sheet-tone-chip"
          class:on={text.includes(sentence)}
          onclick={() => appendTone(sentence)}
        >
          {label}
        </button>
      {/each}
    </div>
  </div>

  {#if wakeTrainingEnabled}
    <div class="sheet-wake">
      <div class="sheet-wake-left">
        <label for="p-wake">Слово {@html tip("Если выбрать обученное слово (например, «Рюк» или «Аянами»), колонка будет слушать его параллельно с другими и сразу откликаться этим персонажем.")}</label>
        <select id="p-wake" value={draft.wake_profile || ""} onchange={(event) => edit("wake_profile", event.currentTarget.value)}>
          <option value="">Общее</option>
          {#each wakeModels as m (m.id)}
            <option value={m.id}>{m.phrase}</option>
          {/each}
        </select>
      </div>
      <a class="btn sm ghost" href="/training">{@html icon("mic")} Обучить</a>
    </div>
  {/if}
</section>
