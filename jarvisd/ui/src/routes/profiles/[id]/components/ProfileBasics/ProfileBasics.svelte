<script>
  import { onMount, untrack } from "svelte";
  import { resizeAvatarFile } from "#helpers/avatar.js";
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
  let avatar3d = $state(resolveAvatar3DMeta(untrack(() => initial)));
  let avatar3dBusy = $state(false);
  let avatar3dUrl = $state("");
  let vrmaMeta = $state(getVrmaMeta(untrack(() => initial?.id)));

  $effect(() => {
    avatar3d = resolveAvatar3DMeta(draft);
    vrmaMeta = getVrmaMeta(draft.id || initial?.id);
  });

  onMount(() => {
    return onAvatar3DChange((pid) => {
      if (!pid || pid === (draft.id || initial?.id)) {
        avatar3d = resolveAvatar3DMeta(draft);
        vrmaMeta = getVrmaMeta(draft.id || initial?.id);
      }
    });
  });

  async function pickVrmaFile(slot, event) {
    const input = event.currentTarget;
    const file = input.files?.[0];
    input.value = "";
    const pid = draft.id || initial?.id;
    if (!file || !pid) return;
    try {
      vrmaMeta = await saveVrmaClip(pid, slot, file);
      toast(`Анимация «${slot}» загружена`);
    } catch (e) {
      toast(e?.message || "Ошибка загрузки .vrma", true);
    }
  }

  async function removeVrma(slot) {
    const pid = draft.id || initial?.id;
    if (!pid) return;
    await deleteVrmaClip(pid, slot);
    vrmaMeta = getVrmaMeta(pid);
    toast(`Анимация «${slot}» удалена`);
  }

  async function pick3DFile(event) {
    const input = event.currentTarget;
    const file = input.files?.[0];
    input.value = "";
    const pid = draft.id || initial?.id;
    if (!file || !pid || avatar3dBusy) return;
    avatar3dBusy = true;
    try {
      const meta = await saveAvatar3DFile(pid, file);
      avatar3d = meta;
      draft.avatar_3d_url = "";
      draft.avatar_3d_frame = meta.frame;
      draft.avatar_3d_toon = meta.toon;
      onedit({ avatar_3d_url: "", avatar_3d_frame: meta.frame, avatar_3d_toon: meta.toon });
      toast(`3D-аватар загружен локально: ${meta.name}`);
    } catch (e) {
      toast(e.message, true);
    } finally {
      avatar3dBusy = false;
    }
  }

  async function load3DFromUrl(url, name) {
    const pid = draft.id || initial?.id;
    if (!pid || avatar3dBusy) return;
    avatar3dBusy = true;
    try {
      const meta = await saveAvatar3DUrl(pid, url, name ? { name } : {});
      avatar3d = meta;
      avatar3dUrl = "";
      draft.avatar_3d_url = meta.url;
      draft.avatar_3d_frame = meta.frame;
      draft.avatar_3d_toon = meta.toon;
      onedit({ avatar_3d_url: meta.url, avatar_3d_frame: meta.frame, avatar_3d_toon: meta.toon });
      toast(`3D-модель подключена: ${meta.name} — нажмите «Сохранить» для синхронизации`);
    } catch (e) {
      toast(e.message, true);
    } finally {
      avatar3dBusy = false;
    }
  }

  function set3DFrame(frame) {
    const pid = draft.id || initial?.id;
    if (!pid) return;
    avatar3d = updateAvatar3DOptions(pid, { frame }) || { ...(avatar3d || {}), frame };
    draft.avatar_3d_frame = frame;
    onedit({ avatar_3d_frame: frame });
  }

  function toggle3DToon() {
    const pid = draft.id || initial?.id;
    if (!pid || !avatar3d) return;
    const nextToon = avatar3d.toon === false;
    avatar3d = updateAvatar3DOptions(pid, { toon: nextToon }) || { ...avatar3d, toon: nextToon };
    draft.avatar_3d_toon = nextToon;
    onedit({ avatar_3d_toon: nextToon });
  }

  function toggle3DRoam() {
    const pid = draft.id || initial?.id;
    if (!pid || !avatar3d) return;
    const nextRoam = avatar3d.roam === false;
    avatar3d = updateAvatar3DOptions(pid, { roam: nextRoam }) || { ...avatar3d, roam: nextRoam };
    draft.avatar_3d_roam = nextRoam;
    onedit({ avatar_3d_roam: nextRoam });
  }

  async function remove3D() {
    const pid = draft.id || initial?.id;
    if (!pid || avatar3dBusy) return;
    await clearAvatar3D(pid);
    avatar3d = null;
    draft.avatar_3d_url = "";
    onedit({ avatar_3d_url: "" });
    toast("3D-аватар убран — возвращён 2.5D орб");
  }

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

  {#if draft.id || initial?.id}
    <div class="sheet-3d" id="profile-avatar3d">
      <div class="sheet-3d-head">
        <span class="sheet-field-lbl">3D-аватар (.vrm / .glb) {@html tip("Модель хранится локально в браузере (IndexedDB) и не занимает 87 МБ флеша колонки. Формат .vrm поддерживает моргание, взгляд за курсором и липсинк.")}</span>
        <span class="sheet-3d-badge" class:on={Boolean(avatar3d?.enabled)}>
          {#if avatar3d?.enabled}
            {avatar3d.format?.toUpperCase() || "3D"} · {avatar3d.name}
          {:else}
            2.5D орб
          {/if}
        </span>
      </div>

      <div class="sheet-3d-actions">
        <label class="btn sm ghost" class:disabled={avatar3dBusy}>
          {@html icon("upload")}
          <span>{avatar3dBusy ? "Загрузка…" : "Файл .vrm/.glb"}</span>
          <input type="file" accept=".vrm,.glb" hidden disabled={avatar3dBusy} onchange={pick3DFile}>
        </label>
        <button
          type="button"
          class="btn sm ghost"
          disabled={avatar3dBusy}
          onclick={() => load3DFromUrl(TEST_VRM_URL, TEST_VRM_NAME)}
        >
          {@html icon("sparkles")}
          <span>Тест (Аниме VRM)</span>
        </button>
        {#if avatar3d?.enabled}
          <div class="sheet-3d-seg" role="group" aria-label="Кадр 3D-аватара">
            <button type="button" class:on={avatar3d.frame === "portrait"} onclick={() => set3DFrame("portrait")}>Портрет</button>
            <button type="button" class:on={!avatar3d.frame || avatar3d.frame === "waist"} onclick={() => set3DFrame("waist")}>Пояс</button>
            <button type="button" class:on={avatar3d.frame === "full"} onclick={() => set3DFrame("full")}>Рост</button>
          </div>
          {#if avatar3d.format === "glb"}
            <button type="button" class="btn sm ghost" class:on={avatar3d.toon !== false} onclick={toggle3DToon}>
              Аниме-шейдер
            </button>
          {/if}
          {#if avatar3d.format === "vrm"}
            <button type="button" class="btn sm ghost" class:on={avatar3d.roam !== false} onclick={toggle3DRoam}>
              Ходит
            </button>
          {/if}
          <button type="button" class="btn sm ghost sheet-3d-rm" disabled={avatar3dBusy} onclick={remove3D}>
            {@html icon("trash")}
            <span>Убрать</span>
          </button>
        {/if}
      </div>

      <div class="sheet-3d-url">
        <input
          type="url"
          placeholder="https://…/avatar.vrm или .glb"
          bind:value={avatar3dUrl}
          disabled={avatar3dBusy}
          aria-label="Ссылка на 3D-модель"
        >
        <button
          type="button"
          class="btn sm ghost"
          disabled={avatar3dBusy || !avatar3dUrl.trim()}
          onclick={() => load3DFromUrl(avatar3dUrl)}
        >
          Загрузить
        </button>
      </div>

      {#if avatar3d?.enabled && avatar3d?.format === "vrm"}
        <div class="sheet-vrma">
          <span class="sheet-vrma-lbl">Анимации (.vrma) {@html tip("Mocap-клипы в формате VRMA хранятся в браузере и плавно смешиваются между собой (0.35с). Если слот пустой, используется процедурная анимация.")}</span>
          <div class="sheet-vrma-slots">
            {#each VRMA_SLOTS as slot (slot.id)}
              {@const loaded = Boolean(vrmaMeta?.[slot.id])}
              <div class="vrma-slot" class:on={loaded}>
                <label class="vrma-pick" title={loaded ? vrmaMeta[slot.id].name : `Загрузить ${slot.id}.vrma`}>
                  <span class="vrma-dot" aria-hidden="true"></span>
                  <span>{slot.label}</span>
                  <input type="file" accept=".vrma" hidden onchange={(e) => pickVrmaFile(slot.id, e)}>
                </label>
                {#if loaded}
                  <button type="button" class="vrma-x" aria-label={`Удалить ${slot.label}`} onclick={() => removeVrma(slot.id)}>
                    {@html icon("x")}
                  </button>
                {/if}
              </div>
            {/each}
          </div>
        </div>
      {/if}
    </div>
  {/if}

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

<style>
  .sheet-3d {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 14px;
    border-radius: 12px;
    border: 1px solid var(--glass-border, rgba(255, 248, 240, 0.10));
    background: var(--field-bg, rgba(0, 0, 0, 0.24));
  }
  .sheet-3d-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .sheet-3d-badge {
    font-size: 12px;
    padding: 2px 9px;
    border-radius: 999px;
    border: 1px solid var(--glass-border, rgba(255, 248, 240, 0.10));
    color: var(--fg-muted, #9e978c);
    max-width: 240px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sheet-3d-badge.on {
    color: var(--status-ok, #63b06a);
    border-color: rgba(99, 176, 106, 0.35);
    background: rgba(99, 176, 106, 0.10);
  }
  .sheet-3d-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  .sheet-3d-seg {
    display: inline-flex;
    padding: 2px;
    border-radius: 9px;
    background: var(--track-bg, rgba(0, 0, 0, 0.35));
    border: 1px solid var(--track-border, rgba(255, 248, 240, 0.08));
  }
  .sheet-3d-seg button {
    height: 26px;
    padding: 0 10px;
    border: 1px solid transparent;
    border-radius: 7px;
    background: transparent;
    color: var(--fg-secondary, #cdc7bc);
    font-size: 12px;
    cursor: pointer;
  }
  .sheet-3d-seg button.on {
    background: var(--thumb-bg, rgba(255, 248, 240, 0.14));
    border-color: var(--thumb-border, rgba(255, 248, 240, 0.16));
    color: var(--fg-primary, #f4f1ea);
  }
  .sheet-3d-url {
    display: flex;
    gap: 8px;
  }
  .sheet-3d-url input {
    flex: 1;
    min-width: 0;
    height: 32px;
    padding: 0 10px;
    border-radius: 8px;
    border: 1px solid var(--field-border, rgba(255, 248, 240, 0.10));
    background: var(--field-bg, rgba(0, 0, 0, 0.30));
    color: var(--fg-primary, #f4f1ea);
    font-size: 12px;
  }
  .sheet-3d-rm {
    margin-left: auto;
  }
  .sheet-vrma {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-top: 8px;
    border-top: 1px solid rgba(255, 248, 240, 0.07);
  }
  .sheet-vrma-lbl {
    font-size: 11.5px;
    color: var(--fg-secondary, #cdc7bc);
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .sheet-vrma-slots {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .vrma-slot {
    display: inline-flex;
    align-items: center;
    border-radius: 999px;
    border: 1px solid rgba(255, 248, 240, 0.11);
    background: rgba(255, 248, 240, 0.04);
    overflow: hidden;
  }
  .vrma-slot.on {
    border-color: rgba(var(--tint-rgb, 217 155 112) / 0.42);
    background: rgba(var(--tint-rgb, 217 155 112) / 0.16);
  }
  .vrma-pick {
    height: 26px;
    padding: 0 10px;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 11.5px;
    color: var(--fg-secondary, #cdc7bc);
    cursor: pointer;
    white-space: nowrap;
  }
  .vrma-slot.on .vrma-pick {
    color: var(--fg-primary, #f4f1ea);
    padding-right: 4px;
  }
  .vrma-dot {
    width: 6px;
    height: 6px;
    border-radius: 999px;
    background: rgba(255, 248, 240, 0.24);
  }
  .vrma-slot.on .vrma-dot {
    background: var(--acc, #d99b70);
    box-shadow: 0 0 8px rgba(var(--tint-rgb, 217 155 112) / 0.65);
  }
  .vrma-x {
    width: 22px;
    height: 26px;
    border: 0;
    background: transparent;
    color: var(--fg-muted, #9e978c);
    display: grid;
    place-items: center;
    cursor: pointer;
    padding: 0;
  }
  .vrma-x:hover {
    color: var(--fg-primary, #f4f1ea);
  }
  .vrma-x :global(.ic) {
    width: 11px;
    height: 11px;
  }
  .btn.disabled {
    opacity: 0.55;
    pointer-events: none;
  }
</style>
