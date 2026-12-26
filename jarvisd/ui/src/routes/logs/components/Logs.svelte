<script module>
  const sources = [
    ["jarvis", "Джарвис"],
    ["alice", "Алиса"],
    ["media", "Звук и музыка"],
  ];
  const preferences = { source: "jarvis", query: "", autoRefresh: true };

  function classifyEntry(parsed) {
    const msg = String(parsed.message || "").trim();
    if (/^\[ERR\]\s*/i.test(msg)) return "bad";
    if (/^\[WARN\]\s*/i.test(msg)) return "warn";
    if (/^trace:\s*\[/i.test(msg)) return "voice";
    if (/^wake-verify:/i.test(msg)) return "voice";
    if (parsed.level === "bad") return "bad";
    if (parsed.level === "warn") return "warn";
    if (/джарвис:|разговор|stt|tts|активац|ответ|wake|2-stage/i.test(msg)) return "voice";
    return "info";
  }

  function splitHighlight(text, q) {
    const trimmed = String(q || "").trim();
    if (!trimmed) return [{ text, hit: false }];
    const escaped = trimmed.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    const re = new RegExp(`(${escaped})`, "ig");
    const parts = String(text || "").split(re);
    return parts.filter((p) => p.length > 0).map((p, i) => ({ text: p, hit: i % 2 === 1 && p.toLowerCase() === trimmed.toLowerCase() }));
  }
</script>

<script>
  import { onMount, tick } from "svelte";
  import SystemNav from "#components/Shell/SystemNav.svelte";
  import { api, copyText, icon, toast } from "#helpers/core.js";
  import { parseLogLine } from "#helpers/logs.js";
  import { getPanel } from "#state/panelContext.js";

  let source = $state(preferences.source);
  let query = $state(preferences.query);
  let levelFilter = $state("all");
  let autoRefresh = $state(preferences.autoRefresh);
  let wrapLines = $state(true);
  let lines = $state.raw([]);

  let parsedLines = $derived(lines.map((line, idx) => {
    const p = parseLogLine(line);
    const sev = classifyEntry(p);
    return { key: `${idx}:${line}`, ...p, sev, raw: line };
  }));
  let allCount = $derived(parsedLines.length);
  let voiceCount = $derived(parsedLines.filter((e) => e.sev === "voice").length);
  let errCount = $derived(parsedLines.filter((e) => e.sev === "bad" || e.sev === "warn").length);
  let entries = $derived(parsedLines.filter((e) => {
    if (levelFilter === "err") return e.sev === "bad" || e.sev === "warn";
    if (levelFilter === "voice") return e.sev === "voice";
    return true;
  }));

  let emptyText = $state("Загружаю…");
  let logbox = $state();
  let request;
  let searchTimer;
  const { onPoll } = getPanel();

  onMount(() => {
    const unsubscribe = onPoll(refresh);
    void refresh(true);
    return () => {
      unsubscribe();
      clearTimeout(searchTimer);
      request?.abort();
    };
  });

  async function refresh(force = false) {
    if (!force && (!autoRefresh || searchTimer !== undefined || request)) return;

    request?.abort();
    const controller = new AbortController();
    const { signal } = controller;
    request = controller;
    try {
      const data = await api("GET", `/api/logs?src=${source}&n=400&q=${encodeURIComponent(query)}`, undefined, { signal });
      if (signal.aborted) return;

      const nextLines = data.lines || [];
      const nextEmptyText = data.error || (query ? "Ничего не нашлось" : "Пока пусто");
      const sameLines = nextLines.length === lines.length && nextLines.every((line, index) => line === lines[index]);
      const sameEmptyState = nextLines.length > 0 || nextEmptyText === emptyText;
      if (!force && sameLines && sameEmptyState) return;

      const pinned = force || logbox.scrollHeight - logbox.scrollTop - logbox.clientHeight < 60;
      lines = nextLines;
      emptyText = nextEmptyText;
      if (pinned) {
        await tick();
        if (!signal.aborted && logbox) logbox.scrollTop = logbox.scrollHeight;
      }
    } catch (error) {
      if (!signal.aborted && (force || !lines.length)) {
        lines = [];
        emptyText = error.message;
      }
    } finally {
      if (request === controller) request = undefined;
    }
  }

  function selectSource(nextSource) {
    source = preferences.source = nextSource;
    clearTimeout(searchTimer);
    searchTimer = undefined;
    void refresh(true);
  }

  function search(event) {
    query = preferences.query = event.currentTarget.value;
    request?.abort();
    clearTimeout(searchTimer);
    searchTimer = setTimeout(() => {
      searchTimer = undefined;
      void refresh(true);
    }, 250);
  }

  function toggleLive() {
    autoRefresh = preferences.autoRefresh = !autoRefresh;
    if (autoRefresh) void refresh(true);
  }

  async function copyLine(raw) {
    try {
      await copyText(raw);
      toast("Строка скопирована");
    } catch {
      toast("Не получилось скопировать", true);
    }
  }

  async function copyLogs() {
    try {
      await copyText(lines.join("\n"));
      toast("Лог скопирован");
    } catch {
      toast("Не получилось скопировать", true);
    }
  }

  function downloadLogs() {
    const blob = new Blob([lines.join("\n")], { type: "text/plain;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `jarvis-${source}.log`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }
</script>

<SystemNav current="logs" />

<section class="logc-shell" aria-label="Журнал">
  <header class="logc-head">
    <div class="logc-head-left">
      <h1 class="logc-title">Журнал</h1>
      <div class="seg" role="group" aria-label="Источник логов">
        {#each sources as [id, label] (id)}
          <button type="button" class:on={source === id} aria-pressed={source === id} onclick={() => selectSource(id)}>
            {label}
          </button>
        {/each}
      </div>
      <button type="button" class="logc-live" class:on={autoRefresh} aria-pressed={autoRefresh} onclick={toggleLive}>
        <span class="logc-live-dot" aria-hidden="true"></span>
        <span>{autoRefresh ? "LIVE" : "ПАУЗА"}</span>
      </button>
    </div>

    <div class="logc-actions">
      <button class="btn sm" type="button" onclick={copyLogs}>{@html icon("copy")}<span>Копировать</span></button>
      <button class="btn sm ghost" type="button" onclick={downloadLogs} aria-label="Скачать лог">{@html icon("download")}<span>Скачать</span></button>
    </div>
  </header>

  <div class="logc-tools">
    <label class="logc-search">
      {@html icon("search")}
      <input type="search" aria-label="Найти в логе" placeholder="Поиск по логам…" value={query} oninput={search} autocomplete="off">
    </label>

    <div class="logc-tools-right">
      <div class="seg" role="group" aria-label="Фильтр">
        <button type="button" class:on={levelFilter === "all"} onclick={() => { levelFilter = "all"; }}>
          <span>Все</span>
          <span class="logc-cnt">{allCount}</span>
        </button>
        <button type="button" class:on={levelFilter === "voice"} onclick={() => { levelFilter = "voice"; }}>
          <span>Голос</span>
          <span class="logc-cnt">{voiceCount}</span>
        </button>
        <button type="button" class:on={levelFilter === "err"} onclick={() => { levelFilter = "err"; }}>
          <span>Ошибки</span>
          <span class="logc-cnt">{errCount}</span>
        </button>
      </div>
      <button class="btn sm ghost logc-wrap-btn" type="button" onclick={() => { wrapLines = !wrapLines; }}>
        {wrapLines ? "Перенос: вкл" : "Перенос: выкл"}
      </button>
    </div>
  </div>

  <div class="logc-stream" bind:this={logbox}>
    {#each entries as entry (entry.key)}
      <button type="button" class={["logc-row", `sev-${entry.sev}`, { nowrap: !wrapLines }]}
        title={entry.time ? `${entry.time} — нажмите, чтобы скопировать` : "Нажмите, чтобы скопировать строку"}
        onclick={() => copyLine(entry.raw)}>
        <span class="logc-time" class:dim={!entry.shortTime}>{entry.shortTime || "—"}</span>
        <span class={["logc-sev", `sev-${entry.sev}`]}>{entry.sev === "bad" ? "ERR" : entry.sev.toUpperCase()}</span>
        <span class="logc-msg">
          {#each splitHighlight(entry.message, query) as seg}
            {#if seg.hit}<mark>{seg.text}</mark>{:else}{seg.text}{/if}
          {/each}
        </span>
      </button>
    {:else}
      <p class="logc-empty">{emptyText}</p>
    {/each}
  </div>
</section>
