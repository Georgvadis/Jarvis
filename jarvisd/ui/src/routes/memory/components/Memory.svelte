<script>
  import { onMount } from "svelte";
  import { goto } from "$app/navigation";
  import { page } from "$app/state";
  import { api, copyText, icon, plural, tip, toast } from "#helpers/core.js";
  import { renderMarkdownInto } from "#helpers/markdown.js";
  import { reload } from "#state/panelState.js";
  import StudioNotes from "../../studio/components/StudioNotes.svelte";
  import Archive from "./Archive/Archive.svelte";
  import styles from "./Memory.module.css";

  const VALID_SHEETS = new Set(["facts", "notes", "archive", "settings"]);

  const providers = [
    ["chatgpt", "Подписка ChatGPT"],
    ["gemini", "Google Gemini — ключ"],
    ["openai", "OpenAI — ключ, платно"],
  ];
  const summaryFormat = new Intl.DateTimeFormat("ru-RU", {
    day: "numeric", month: "long", hour: "2-digit", minute: "2-digit",
  });
  const controller = new AbortController();
  const { signal } = controller;

  let data = $state.raw(null);
  let loadError = $state("");
  let busy = $state(false);
  let sheet = $state("");
  let archiveView = $state();
  let liveMemoryModels = $state({});

  $effect(() => {
    const prov = modelProvider;
    if (!prov || prov === "none" || liveMemoryModels[prov]) return;
    const ctrl = new AbortController();
    void api("GET", `/api/llm/models?provider=${encodeURIComponent(prov)}`, undefined, { signal: ctrl.signal })
      .then((res) => {
        if (!ctrl.signal.aborted && Array.isArray(res?.models) && res.models.length) {
          liveMemoryModels = { ...liveMemoryModels, [prov]: res.models.map((m) => m.id) };
        }
      })
      .catch(() => {});
    return () => ctrl.abort();
  });

  $effect(() => {
    const q = page.url.searchParams.get("tab");
    if (q && VALID_SHEETS.has(q)) sheet = q;
    else if (!q) sheet = "";
  });

  function openSheet(id) {
    sheet = id;
    void goto(id ? `/memory?tab=${id}` : "/memory", { replaceState: true, keepFocus: true, noScroll: true });
  }

  function closeSheet() {
    if (!sheet) return;
    openSheet("");
  }

  let editor = $state.raw(null);
  let draft = $state("");
  let newFact = $state("");
  let factQuery = $state("");
  let confirmMonth = $state("");
  let confirmReset = $state("");
  let ragQuery = $state("");
  let ragBusy = $state(false);
  let ragAnswer = $state("");
  let ragHits = $state.raw([]);
  let ragDone = $state(false);
  let speakingRag = $state(false);

  let memory = $derived(data?.memory || {});
  let settings = $derived(data?.settings || {});
  let facts = $derived((memory.profile || "").split("\n").map((line) => line.trim())
    .filter(Boolean).map((line) => line.replace(/^[-•*]\s*/, "")));
  let filteredFacts = $derived(
    facts.map((fact, index) => ({ fact, index }))
      .filter(({ fact }) => !factQuery.trim() || fact.toLowerCase().includes(factQuery.trim().toLowerCase()))
  );
  let chronicle = $derived((memory.chronicle || []).slice().reverse());
  let archiveCount = $derived(memory.archive || 0);
  let provider = $derived(settings.provider || "");
  let available = $derived(settings.has || {});
  let modelProvider = $derived(available[provider] ? provider : settings.active);

  let echoChips = $derived.by(() => {
    const usefulFacts = facts.filter((f) => !/неизвестн|не указан|не задан|пока нет/i.test(f));
    const chips = [];
    if (usefulFacts[0]) {
      const text = usefulFacts[0].length > 34 ? usefulFacts[0].slice(0, 33).trimEnd() + "…" : usefulFacts[0];
      chips.push({ label: `«${text}»`, query: usefulFacts[0] });
    } else {
      chips.push({ label: "Что ты обо мне помнишь?", query: "Что ты обо мне помнишь?" });
    }
    if (memory.summary) {
      chips.push({ label: "Сводка последних разговоров", query: "Сделай краткую сводку последних разговоров" });
    } else if (archiveCount > 0) {
      chips.push({ label: `${archiveCount} ${plural(archiveCount, "реплика", "реплики", "реплик")} в архиве`, query: "О чём мы говорили в последнее время?" });
    } else {
      chips.push({ label: "Что у меня в заметках?", query: "Что у меня записано в заметках?" });
    }
    if (usefulFacts[1]) {
      const text = usefulFacts[1].length > 34 ? usefulFacts[1].slice(0, 33).trimEnd() + "…" : usefulFacts[1];
      chips.push({ label: `«${text}»`, query: usefulFacts[1] });
    } else {
      chips.push({ label: "Главное из заметок", query: "Какие важные заметки у меня сохранены?" });
    }
    return chips.slice(0, 3);
  });

  onMount(() => {
    loadMemory().catch((error) => {
      if (!signal.aborted) loadError = error.message;
    });
    return () => controller.abort();
  });

  async function loadMemory() {
    data = await api("GET", "/api/memory", undefined, { signal });
  }

  async function run(action) {
    if (busy) return;
    busy = true;
    try {
      await action();
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  function edit(kind, text, key) {
    editor = { kind, key };
    draft = text;
  }

  function focus(input) {
    input.focus();
  }

  function cancelEdit() {
    if (!busy) editor = null;
  }

  function handleKeydown(event) {
    if (event.key !== "Escape") return;
    if (editor) {
      cancelEdit();
      return;
    }
    if (confirmReset) {
      confirmReset = "";
      return;
    }
    if (confirmMonth) {
      confirmMonth = "";
      return;
    }
    if (document.querySelector(".note-modal-bg")) return;
    if (sheet) closeSheet();
  }

  function save(path, body, message, afterSave) {
    void run(async () => {
      const next = await api("PUT", path, body);
      if (signal.aborted) return;
      data = next;
      editor = null;
      afterSave?.();
      toast(message);
    });
  }

  function saveFacts(list, message, afterSave) {
    const profile = list.map((fact) => fact.trim()).filter(Boolean).map((fact) => "- " + fact).join("\n");
    save("/api/memory", { profile }, message, afterSave);
  }

  function addFact(event) {
    event.preventDefault();
    if (!newFact.trim()) return toast("Напишите, что Джарвису стоит знать", true);
    saveFacts([...facts, newFact], "Запомнил", () => newFact = "");
  }

  function saveFact(event, index) {
    event.preventDefault();
    const next = facts.slice();
    if (draft.trim()) next[index] = draft;
    else next.splice(index, 1);
    saveFacts(next, "Сохранено");
  }

  function saveSummary(event) {
    event.preventDefault();
    save("/api/memory", { summary: draft }, "Конспект сохранён");
  }

  function saveMonth(event, month) {
    event.preventDefault();
    if (!draft.trim()) return toast("Пустой месяц — удалите его кнопкой с корзиной", true);
    save("/api/memory/month", { month, text: draft.trim() }, "Летопись сохранена");
  }

  function deleteMonth(event, month) {
    event.preventDefault();
    confirmMonth = "";
    save("/api/memory/month", { month, text: "" }, "Месяц удалён");
  }

  function changeSettings(changes, message = "Сохранено") {
    const next = { off: !!settings.off, provider, model: settings.model || "", ...changes };
    void run(async () => {
      await api("PUT", "/api/settings", { memory: next });
      if (signal.aborted) return;
      await reload();
      await loadMemory();
      toast(message);
    });
  }

  function toggleEnabledQuick() {
    if (!data || busy) return;
    const off = !settings.off;
    changeSettings({ off }, off ? "Память выключена — каждый разговор с чистого листа" : "Джарвис снова запоминает разговоры");
  }

  function changeEnabled(event) {
    const input = event.currentTarget;
    const off = !input.checked;
    input.checked = !settings.off;
    changeSettings({ off }, off ? "Память выключена — каждый разговор с чистого листа" : "Джарвис снова запоминает разговоры");
  }

  function changeProvider(event) {
    const input = event.currentTarget;
    const value = input.value;
    input.value = provider;
    changeSettings({ provider: value, model: "" });
  }

  function changeVersion(event) {
    const input = event.currentTarget;
    const model = input.value;
    input.value = settings.active_model ?? "";
    changeSettings({ model });
  }

  function providerName(id) {
    return providers.find(([key]) => key === id)?.[1] || id;
  }

  function versionName(version) {
    return version || "по очереди: кончился лимит — следующая";
  }

  function compact() {
    void run(async () => {
      const result = await api("POST", "/api/memory/compact");
      if (signal.aborted) return;
      await loadMemory();
      await archiveView?.refresh();
      if (!signal.aborted) toast(result.turns ? "Досье и конспект обновлены" : "Сжимать пока нечего");
    });
  }

  function renderMd(node, text) {
    renderMarkdownInto(node, text);
    return {
      update(nextText) {
        renderMarkdownInto(node, nextText);
      },
    };
  }

  async function runRag(ask = true) {
    const q = ragQuery.trim();
    if (!q || ragBusy) return;
    ragBusy = true;
    ragDone = false;
    ragAnswer = "";
    ragHits = [];
    try {
      const res = await api("POST", "/api/memory/rag", { query: q, ask, limit: 8 }, { signal });
      if (signal.aborted) return;
      ragAnswer = res.answer || "";
      ragHits = res.hits || [];
      ragDone = true;
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      ragBusy = false;
    }
  }

  function quickAsk(q) {
    ragQuery = q;
    void runRag(true);
  }

  function clearRag() {
    ragQuery = "";
    ragAnswer = "";
    ragHits = [];
    ragDone = false;
  }

  async function speakRagAnswer() {
    if (!ragAnswer || speakingRag) return;
    speakingRag = true;
    try {
      await api("POST", "/api/say", { text: ragAnswer.slice(0, 6000), direct: true }, { signal });
      toast("Озвучиваю ответ на колонке");
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      speakingRag = false;
    }
  }

  async function copySummary() {
    if (!memory.summary) return;
    try {
      await copyText(memory.summary);
      toast("Конспект скопирован");
    } catch {
      toast("Не удалось скопировать", true);
    }
  }

  function exportToNotes() {
    void run(async () => {
      const res = await api("POST", "/api/memory/export-notes", {}, { signal });
      if (!signal.aborted) toast("Сохранено в CyberNotes: " + res.path);
    });
  }

  function resetChat(all) {
    confirmReset = "";
    void run(async () => {
      await api("POST", all ? "/api/chatgpt/newchat?all=1" : "/api/chatgpt/newchat");
      if (signal.aborted) return;
      editor = null;
      await loadMemory();
      await archiveView?.refresh(all);
      if (!signal.aborted) toast(all ? "Память стёрта" : "Новый чат начат");
    });
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#snippet editorActions(small = false)}
  <div class="row">
    <span class="spacer"></span>
    <button class={["btn ghost", { sm: small }]} type="button" disabled={busy} onclick={cancelEdit}>{@html icon("x")}Отмена</button>
    <button class={["btn primary", { sm: small }]} type="submit" disabled={busy}>{@html icon("save")}Сохранить</button>
  </div>
{/snippet}

<section class="lens-stage" aria-label="Знания">
  <div class="lens-center" class:has-result={ragDone || ragBusy}>
    <div class="lens-halo" class:thinking={ragBusy} aria-hidden="true">
      <div class="lens-halo-glow"></div>
      <div class="lens-halo-ring"></div>
      <div class="lens-halo-core">{@html icon("sparkles")}</div>
    </div>

    {#if !ragDone && !ragBusy}
      <h1 class="lens-title">Что вы хотите вспомнить?</h1>
    {/if}

    <form class="lens-prompt" onsubmit={(e) => { e.preventDefault(); void runRag(true); }}>
      <input
        class="lens-prompt-input"
        type="search"
        maxlength="160"
        placeholder="Спросите по памяти и заметкам…"
        aria-label="Спросить по памяти и заметкам"
        bind:value={ragQuery}
        disabled={ragBusy}
      >
      {#if ragDone || ragQuery}
        <button class="lens-prompt-act" type="button" title="Сбросить" aria-label="Сбросить запрос" onclick={clearRag} disabled={ragBusy}>
          {@html icon("x")}
        </button>
      {/if}
      <button
        class="lens-prompt-act"
        type="button"
        title="Только поиск по совпадениям"
        aria-label="Найти без ИИ"
        disabled={ragBusy || !ragQuery.trim()}
        onclick={() => void runRag(false)}
      >
        {@html icon("search")}
      </button>
      <button
        class="lens-prompt-send"
        type="submit"
        title="ИИ-ответ"
        aria-label="Задать вопрос ИИ"
        disabled={ragBusy || !ragQuery.trim()}
      >
        {#if ragBusy}
          <span class="spin"></span>
        {:else}
          {@html icon("send")}
        {/if}
      </button>
    </form>

    {#if !ragDone && !ragBusy}
      {#if loadError}
        <p class="err lens-status-note" role="alert">{loadError}</p>
      {:else if !data}
        <p class="lens-status-note" role="status"><span class="spin"></span> Загружаю память…</p>
      {:else}
        <div class="lens-echoes" role="group" aria-label="Быстрые вопросы к памяти">
          {#each echoChips as chip, i (chip.query + i)}
            <button
              type="button"
              class={["lens-echo", i === 0 ? "lens-echo-a" : i === 1 ? "lens-echo-b" : "lens-echo-c"]}
              onclick={() => quickAsk(chip.query)}
              disabled={ragBusy}
            >
              <span class="lens-echo-dot" aria-hidden="true"></span>
              <span class="lens-echo-text">{chip.label}</span>
            </button>
          {/each}
        </div>
      {/if}

      {#if data && settings.off}
        <div class="lens-off-pill" role="status">
          {@html icon("moon")}
          <span>Память выключена — новые разговоры не сохраняются</span>
        </div>
      {/if}
    {/if}

    {#if ragBusy}
      <p class="lens-status-note" role="status">Ищу по памяти и заметкам…</p>
    {:else if ragDone}
      <div class="lens-answer">
        {#if ragAnswer}
          <div class="lens-answer-body md-prose" use:renderMd={ragAnswer}></div>
          <div class="lens-answer-foot">
            <span class="lens-answer-meta">
              {#if ragHits.length}
                {ragHits.length} {plural(ragHits.length, "источник", "источника", "источников")}
              {:else}
                По вашей базе знаний
              {/if}
            </span>
            <div class="lens-answer-acts">
              <button class="lens-chip-btn" type="button" disabled={speakingRag} onclick={speakRagAnswer}>
                {@html icon("voice")} <span>Озвучить</span>
              </button>
              <button class="lens-chip-btn ghost" type="button" onclick={clearRag}>
                {@html icon("x")} <span>Сбросить</span>
              </button>
            </div>
          </div>
        {:else if !ragHits.length}
          <div class="lens-empty-res">
            <p>Ничего не найдено по этому запросу.</p>
            <button class="lens-chip-btn ghost" type="button" onclick={clearRag}>{@html icon("x")} <span>Сбросить</span></button>
          </div>
        {/if}

        {#if ragHits.length}
          <div class="lens-hits" aria-label="Источники">
            {#each ragHits as hit, i (`${hit.source}:${hit.id || hit.path}:${i}`)}
              <button
                type="button"
                class="lens-hit"
                onclick={() => openSheet(hit.source === "note" ? "notes" : "facts")}
              >
                <span class="lens-hit-ic">{@html icon(hit.source === "note" ? "note" : "brain")}</span>
                <span class="lens-hit-copy">
                  <b>{hit.title}</b>
                  <small>{hit.snippet}</small>
                </span>
                <span class="lens-hit-score">{Math.round((hit.score || 0) * 100)}%</span>
              </button>
            {/each}
          </div>
        {/if}
      </div>
    {/if}
  </div>

  <nav class="lens-dock" aria-label="Разделы знаний">
    <button type="button" class="lens-dock-btn" class:on={sheet === "facts"} onclick={() => openSheet("facts")}>
      <span>Факты</span>
      {#if data}<small class="lens-dock-num">{facts.length}</small>{/if}
    </button>
    <span class="lens-dock-sep" aria-hidden="true"></span>
    <button type="button" class="lens-dock-btn" class:on={sheet === "notes"} onclick={() => openSheet("notes")}>
      <span>Заметки</span>
    </button>
    <span class="lens-dock-sep" aria-hidden="true"></span>
    <button type="button" class="lens-dock-btn" class:on={sheet === "archive"} onclick={() => openSheet("archive")}>
      <span>Архив</span>
      {#if data}<small class="lens-dock-num">{archiveCount}</small>{/if}
    </button>
    <span class="lens-dock-sep" aria-hidden="true"></span>
    <button
      type="button"
      class="lens-dock-btn lens-mem-btn"
      disabled={!data || busy}
      onclick={toggleEnabledQuick}
      title={settings.off ? "Включить авто-память" : "Выключить авто-память"}
    >
      <span class="lens-dot" class:off={!!settings.off} aria-hidden="true"></span>
      <span class="lens-mem-label">{settings.off ? "Память выкл" : "Память вкл"}</span>
      <span class="lens-mem-short" aria-hidden="true">Память</span>
    </button>
    <span class="lens-dock-sep" aria-hidden="true"></span>
    <button
      type="button"
      class="lens-dock-btn lens-dock-ic"
      class:on={sheet === "settings"}
      aria-label="Настройки памяти"
      title="Настройки памяти"
      onclick={() => openSheet("settings")}
    >
      {@html icon("tune")}
    </button>
  </nav>

  {#if sheet}
    <button type="button" class="orbital-archive-scrim" aria-label="Закрыть панель знаний" onclick={closeSheet}></button>
  {/if}

  <aside class="orbital-archive-wing wide lens-wing" class:open={!!sheet} aria-hidden={!sheet} aria-label="Панель знаний">
    <div class="orbital-archive-head lens-wing-head">
      <div class="lens-wing-tabs" role="tablist" aria-label="Вкладки панели знаний">
        <button type="button" role="tab" aria-selected={sheet === "facts"} class="lens-wing-tab" class:on={sheet === "facts"} onclick={() => openSheet("facts")}>Факты</button>
        <button type="button" role="tab" aria-selected={sheet === "notes"} class="lens-wing-tab" class:on={sheet === "notes"} onclick={() => openSheet("notes")}>Заметки</button>
        <button type="button" role="tab" aria-selected={sheet === "archive"} class="lens-wing-tab" class:on={sheet === "archive"} onclick={() => openSheet("archive")}>Архив</button>
        <button type="button" role="tab" aria-selected={sheet === "settings"} class="lens-wing-tab" class:on={sheet === "settings"} onclick={() => openSheet("settings")}>Настройки</button>
      </div>
      <button type="button" class="ib" aria-label="Закрыть" onclick={closeSheet}>{@html icon("x")}</button>
    </div>

    <div class="lens-wing-body">
      {#if sheet === "notes"}
        <StudioNotes embedded={true} />
      {:else if loadError}
        <p class="err" role="alert">{loadError}</p>
      {:else if !data}
        <div class="plg-empty" role="status"><span class="spin"></span><p class="muted">Загружаю память…</p></div>
      {:else if sheet === "facts"}
        <div class="lens-wing-stack">
          <section class="lens-wing-sec">
            <div class="lens-wing-sec-head">
              <h3>{@html icon("read")} Факты о вас</h3>
              {#if facts.length || memory.summary || chronicle.length}
                <button class="btn sm ghost" type="button" disabled={busy} onclick={exportToNotes} title="Экспортировать в CyberNotes">
                  {@html icon("upload")} В заметки
                </button>
              {/if}
            </div>

            {#if facts.length > 3}
              <label class="cx-search lens-wing-search">
                {@html icon("search")}
                <input type="search" aria-label="Поиск по фактам" placeholder="Поиск по фактам" bind:value={factQuery}>
              </label>
            {/if}

            {#if facts.length}
              <ul class={styles.facts}>
                {#each filteredFacts as { fact, index } (index)}
                  <li>
                    {#if editor?.kind === "fact" && editor.key === index}
                      <form class={[styles.fact, styles.editFact]} onsubmit={(event) => saveFact(event, index)}>
                        <input type="text" aria-label="Факт" bind:value={draft} use:focus disabled={busy}>
                        <button class="btn sm primary" type="submit" disabled={busy}>{@html icon("save")}Сохранить</button>
                        <button class="btn sm ghost" type="button" onclick={cancelEdit} disabled={busy}>{@html icon("x")}Отмена</button>
                      </form>
                    {:else}
                      <div class={styles.fact}>
                        <span>{fact}</span>
                        <button class="ib" type="button" aria-label="Изменить" onclick={() => edit("fact", fact, index)} disabled={busy}>{@html icon("edit")}</button>
                        <button class="ib danger" type="button" aria-label="Удалить" disabled={busy} onclick={() => saveFacts(facts.filter((_, item) => item !== index), "Факт удалён")}>{@html icon("trash")}</button>
                      </div>
                    {/if}
                  </li>
                {:else}
                  <p class={styles.empty}>По запросу «{factQuery}» ничего не найдено.</p>
                {/each}
              </ul>
            {:else}
              <p class={styles.empty}>Пока пусто. Добавьте первый факт ниже.</p>
            {/if}

            <form class={styles.add} onsubmit={addFact}>
              <input type="text" aria-label="Новый факт" placeholder="Например: «люблю фильтр-кофе»" maxlength="300" bind:value={newFact} disabled={busy}>
              <button class="btn" type="submit" disabled={busy}>{@html icon("plus")}Добавить</button>
            </form>
          </section>

          <div class="lens-wing-sep"></div>

          <section class="lens-wing-sec">
            <div class="lens-wing-sec-head">
              <div>
                <h3>{@html icon("todo")} Конспект разговоров</h3>
                {#if memory.summary_at}<small class="muted">{summaryFormat.format(memory.summary_at * 1000)}</small>{/if}
              </div>
              <div class="row">
                {#if !settings.off && settings.active && archiveCount}
                  <button class="btn sm" type="button" disabled={busy} onclick={compact} data-tip="Сжать разговор в досье и конспект сейчас">
                    {@html icon("refresh")}Обновить
                  </button>
                {/if}
                {#if memory.summary && editor?.kind !== "summary"}
                  <button class="ib" type="button" title="Копировать конспект" aria-label="Копировать конспект" onclick={copySummary}>{@html icon("copy")}</button>
                  <button class="btn sm ghost" type="button" disabled={busy} onclick={() => edit("summary", memory.summary)}>{@html icon("edit")}Изменить</button>
                {/if}
              </div>
            </div>
            {#if editor?.kind === "summary"}
              <form class={styles.editText} onsubmit={saveSummary}>
                <textarea rows="8" aria-label="Конспект" bind:value={draft} use:focus disabled={busy}></textarea>
                {@render editorActions(true)}
              </form>
            {:else if memory.summary}
              <div class={styles.text}>{memory.summary}</div>
            {:else}
              <p class={styles.empty}>Появится после первого длинного разговора.</p>
            {/if}
          </section>
        </div>
      {:else if sheet === "archive"}
        <div class="lens-wing-stack">
          {#if chronicle.length}
            <section class="lens-wing-sec">
              <div class="lens-wing-sec-head">
                <h3>{@html icon("moon")} Летопись</h3>
              </div>
              <div class={styles.months}>
                {#each chronicle as item (item.month)}
                  {#if editor?.kind === "month" && editor.key === item.month}
                    <form class={[styles.month, styles.editMonth]} onsubmit={(event) => saveMonth(event, item.month)}>
                      <div class={styles.monthHeading}><b>{item.label}</b></div>
                      <div class={styles.editText}>
                        <textarea rows="6" aria-label="Текст летописи" bind:value={draft} use:focus disabled={busy}></textarea>
                        {@render editorActions(true)}
                      </div>
                    </form>
                  {:else}
                    <details class={styles.month}>
                      <summary>
                        <b>{item.label}</b><small>{item.turns} {plural(item.turns, "реплика", "реплики", "реплик")}</small>
                        <button class={["ib", styles.push]} type="button" aria-label="Изменить" disabled={busy}
                          onclick={(event) => { event.preventDefault(); edit("month", item.text, item.month); }}>{@html icon("edit")}</button>
                        {#if confirmMonth === item.month}
                          <button class="ib danger" type="button" aria-label="Подтвердить удаление" disabled={busy}
                            onclick={(event) => deleteMonth(event, item.month)}>{@html icon("check")}</button>
                          <button class="ib" type="button" aria-label="Отмена" disabled={busy}
                            onclick={(event) => { event.preventDefault(); confirmMonth = ""; }}>{@html icon("x")}</button>
                        {:else}
                          <button class="ib danger" type="button" aria-label="Удалить" disabled={busy}
                            onclick={(event) => { event.preventDefault(); confirmMonth = item.month; }}>{@html icon("trash")}</button>
                        {/if}
                      </summary>
                      <div class={styles.text}>{item.text}</div>
                    </details>
                  {/if}
                {/each}
              </div>
            </section>
            <div class="lens-wing-sep"></div>
          {/if}

          <Archive bind:this={archiveView} {busy} {run} onforget={loadMemory} embedded={true} />
        </div>
      {:else if sheet === "settings"}
        <div class="lens-wing-stack">
          <section class="lens-wing-sec">
            <div class="lens-wing-sec-head">
              <h3>{@html icon("tune")} Память и сжатие</h3>
            </div>
            <label class={["sw", styles.toggle]}>
              <input type="checkbox" checked={!settings.off} disabled={busy} onchange={changeEnabled}>
              <span class="tr"></span>
              Запоминать разговоры
            </label>

            {#if !settings.off}
              <div class="lens-wing-stack">
                <div class="f">
                  <label for="mem-prov">Модель сжатия {@html tip("«Сам выбирает» берёт сначала бесплатное: подписку ChatGPT, потом Gemini, потом платный ключ OpenAI.")}</label>
                  <select id="mem-prov" value={provider} disabled={busy} onchange={changeProvider}>
                    <option value="">Сам выбирает</option>
                    {#each providers as [id, name] (id)}
                      <option value={id} disabled={!available[id]}>{name}{available[id] ? "" : " — не подключено"}</option>
                    {/each}
                    <option value="none">Не сжимать</option>
                  </select>
                </div>
                {#if modelProvider && provider !== "none"}
                  <div class="f">
                    <label for="mem-model">Версия</label>
                    <select id="mem-model" value={settings.active_model ?? ""} disabled={busy} onchange={changeVersion}>
                      {#each (liveMemoryModels[modelProvider] || settings.models?.[modelProvider] || []) as model (model)}
                        <option value={model}>{versionName(model)}</option>
                      {/each}
                    </select>
                  </div>
                {/if}
                {#if provider === "none"}
                  <p class="note">Сжатие выключено: поиск работает по архиву.</p>
                {:else if settings.active}
                  <p class="note">Активно: <b>{providerName(settings.active)}</b> · {versionName(settings.active_model)}.</p>
                {:else}
                  <p class="err">Нужна текстовая модель в <a class="lnk" href="/connections">Сервисах и ИИ</a>.</p>
                {/if}
              </div>
            {/if}
          </section>

          <div class="lens-wing-sep"></div>

          <section class="lens-wing-sec">
            <div class="lens-wing-sec-head">
              <h3>{@html icon("sparkles")} Действия</h3>
            </div>
            <div class="row">
              {#if !settings.off && settings.active && archiveCount}
                <button class="btn sm" type="button" disabled={busy} onclick={compact}>{@html icon("refresh")} Обновить конспект</button>
              {/if}
              {#if facts.length || memory.summary || chronicle.length}
                <button class="btn sm" type="button" disabled={busy} onclick={exportToNotes}>{@html icon("upload")} Экспорт в заметки</button>
              {/if}
            </div>
            <div class="row">
              <button class="btn sm" type="button" disabled={busy || !(memory.turns || memory.summary)} onclick={() => { confirmReset = "chat"; }}>
                {@html icon("sparkles")}Новый чат
              </button>
              <button class="btn sm ghost danger" type="button" disabled={busy || !(archiveCount || facts.length || memory.summary)} onclick={() => { confirmReset = "all"; }}>
                {@html icon("trash")}Стереть всю память
              </button>
            </div>
            {#if confirmReset}
              <div class="inline-confirm" role="alert">
                <span>
                  {confirmReset === "all"
                    ? "Стереть всю память Джарвиса?"
                    : "Начать новый чат и сбросить конспект?"}
                </span>
                <button class="btn danger sm" type="button" disabled={busy} onclick={() => resetChat(confirmReset === "all")}>
                  {@html icon("check")}{confirmReset === "all" ? "Стереть" : "Сбросить"}
                </button>
                <button class="btn ghost sm" type="button" disabled={busy} onclick={() => { confirmReset = ""; }}>
                  {@html icon("x")}Отмена
                </button>
              </div>
            {/if}
          </section>
        </div>
      {/if}
    </div>
  </aside>
</section>
