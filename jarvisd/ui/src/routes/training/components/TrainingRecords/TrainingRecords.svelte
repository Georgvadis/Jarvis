<script module>
  const pageSize = 40;
  const storageLimits = [1, 2, 3, 4, 5, 10, 20, 30, 40, 50, 75, 100];
  let archiveView = { filter: "all", limit: pageSize, skipped: new Set() };
</script>

<script>
  import { onMount } from "svelte";
  import { api, icon, toast } from "#helpers/core.js";
  import BackgroundRecording from "../BackgroundRecording/BackgroundRecording.svelte";
  import RecordReview from "../RecordReview/RecordReview.svelte";
  import { clipKey, clipProb, clipSec, clipUrl, clipWhen, needsReview, recordsUrl, reviewQueue } from "./records.js";
  import styles from "./TrainingRecords.module.css";

  const controller = new AbortController();
  const { signal } = controller;
  let data = $state.raw(null);
  let error = $state("");
  let pending = $state(false);
  let connected = $state(null);
  let activeTab = $state("records");
  let view = $state.raw(archiveView);
  let autoplay = $state(false);
  let audio = $state();
  let selectedKey = $state("");
  let archivePlaying = $state(false);

  let clips = $derived(data?.clips || []);
  let counts = $derived(data?.counts || {});
  let offload = $derived(data?.offload || {});
  let hasCloud = $derived(connected ?? Boolean(offload.connected));
  let queue = $derived(reviewQueue(clips, view.skipped));
  let current = $derived(queue[0]);
  let nextRemoteUrl = $derived(queue[1]?.remote ? clipUrl(queue[1]) : "");
  let visibleClips = $derived(clips.filter((clip) => {
    if (view.filter === "all") return true;
    if (view.filter === "todo") return needsReview(clip);
    return clip.kind === view.filter;
  }));
  let filters = $derived([
    ["all", "Все", clips.length],
    ["pos", "Джарвис", counts.pos || 0],
    ["false", "Не Джарвис", counts.false || 0],
    ["bg", "Фон", counts.bg || 0],
    ["todo", "Не проверено", clips.filter(needsReview).length],
  ]);
  let busy = $derived(pending || Boolean(error));
  let maxLimit = $derived(data?.max_limit_mb ?? 100);
  let limitOptions = $derived.by(() => {
    const options = storageLimits.filter((megabytes) => megabytes <= maxLimit);
    if (maxLimit >= 1 && !options.includes(maxLimit)) options.push(maxLimit);
    if (data && !options.includes(data.limit_mb)) options.push(data.limit_mb);
    return options.sort((a, b) => a - b);
  });

  onMount(() => {
    void run(refresh);
    return () => controller.abort();
  });

  $effect(() => {
    if (!nextRemoteUrl) return;
    const prefetch = new AbortController();
    void fetch(nextRemoteUrl, { signal: prefetch.signal }).catch(() => {});
    return () => prefetch.abort();
  });

  async function refresh(force = false) {
    try {
      const url = force ? recordsUrl + "?refresh=1" : recordsUrl;
      data = await api("GET", url, undefined, { signal });
      error = "";
      if (selectedKey && !data.clips?.some((clip) => clipKey(clip) === selectedKey)) {
        audio.pause();
        audio.removeAttribute("src");
        audio.load();
        selectedKey = "";
      }
    } catch (failure) {
      if (!signal.aborted) error = failure.message;
    }
  }

  function handleConnection(value) {
    const changed = connected !== null && connected !== value;
    connected = value;
    if (changed) void run(() => refresh(true));
  }

  async function run(action) {
    if (pending) return;
    pending = true;
    try {
      await action();
    } catch (failure) {
      if (!signal.aborted) toast(failure.message, true);
    } finally {
      pending = false;
    }
  }

  function archiveAudio(node) {
    return { destroy: () => node.pause() };
  }

  function stopArchive() {
    audio?.pause();
    archivePlaying = false;
  }

  function playClip(clip) {
    const key = clipKey(clip);
    if (selectedKey === key && !audio.paused) {
      stopArchive();
      return;
    }
    if (selectedKey !== key) {
      selectedKey = key;
      audio.src = clipUrl(clip);
    }
    void audio.play().catch(() => {});
  }

  function saveView(change) {
    view = archiveView = { ...view, ...change };
  }

  function changeSettings(event, field, value) {
    const input = event.currentTarget;
    if (field === "mode") input.checked = data.mode;
    else input.value = data.limit_mb;
    if (busy) return;
    void run(async () => {
      await api("PUT", recordsUrl, { [field]: value }, { signal });
      data = { ...data, [field]: value };
    });
  }

  function moveClip(clip, to) {
    if (busy) return;
    return run(async () => {
      await api("POST", recordsUrl + "/move", { kind: clip.kind, name: clip.name, to, reviewed: true }, { signal });
      await refresh();
    });
  }

  function answer(to) {
    if (busy || !current) return;
    autoplay = true;
    stopArchive();
    if (to === "skip") saveView({ skipped: new Set(view.skipped).add(clipKey(current)) });
    else void moveClip(current, to);
  }

  function clearRecords() {
    confirmClear = false;
    if (busy) return;
    void run(async () => {
      await api("DELETE", recordsUrl, undefined, { signal });
      toast("Записи удалены");
      await refresh(true);
    });
  }

  let confirmClear = $state(false);

  function restoreModel() {
    void run(async () => {
      await api("POST", "/api/train/model/restore", undefined, { signal });
      toast("Прежняя модель сохранена для «Джарвиса»");
    });
  }
</script>

{#if error}
  <div class="row" role="status">
    <span class="err">{error}</span>
    <button class="btn" type="button" disabled={pending} onclick={() => run(refresh)}>Повторить</button>
  </div>
{/if}

{#if data}
  <section class="halo-archive" aria-label="Архив и дообучение">
    <header class="halo-archive-head">
      <div class="halo-archive-title">
        <h2>{@html icon("archive")} Архив и дообучение</h2>
        {#if clips.length}<span class="badge">{clips.length}</span>{/if}
      </div>
      <div class="seg" role="tablist" aria-label="Разделы архива">
        <button type="button" role="tab" aria-selected={activeTab === "records"} class:on={activeTab === "records"} onclick={() => { activeTab = "records"; }}>
          Записи и проверка
        </button>
        <button type="button" role="tab" aria-selected={activeTab === "finetune"} class:on={activeTab === "finetune"} onclick={() => { activeTab = "finetune"; }}>
          Дообучение на ПК
        </button>
        <button type="button" role="tab" aria-selected={activeTab === "cloud"} class:on={activeTab === "cloud"} onclick={() => { activeTab = "cloud"; }}>
          {#if hasCloud}<span class="halo-cloud-dot" aria-hidden="true"></span>{/if}
          Яндекс Диск
        </button>
      </div>
    </header>

    <div class="halo-tab-pane" hidden={activeTab !== "records"}>
      <div class="halo-rec-bar">
        <label class="sw halo-rec-sw">
          <input type="checkbox" checked={data.mode} disabled={busy}
            onchange={(event) => changeSettings(event, "mode", event.currentTarget.checked)}>
          <span class="tr"></span>Собирать примеры
        </label>

        <div class="halo-rec-limit">
          <label for="train-limit">Лимит</label>
          <select id="train-limit" class="halo-select" value={data.limit_mb} disabled={busy}
            onchange={(event) => changeSettings(event, "limit_mb", Number(event.currentTarget.value))}>
            {#each limitOptions as megabytes (megabytes)}
              <option value={megabytes}>{megabytes} МБ</option>
            {/each}
          </select>
          <span class="halo-rec-used">{(data.used_kb / 1024).toFixed(1)} МБ занято</span>
        </div>

        <button type="button" class="btn sm ghost halo-rec-cloud-btn" onclick={() => { activeTab = "cloud"; }}>
          {@html icon("cloud")}
          <span>{hasCloud ? "Диск подключён" : "Подключить Диск"}</span>
        </button>
      </div>

      {#if hasCloud && offload.error}
        <p class="note err">{offload.error}. Новые записи пока сохраняются на колонке.</p>
      {:else if data.legacy_kb}
        <p class="note">Старый архив занимает {(data.legacy_kb / 1024).toFixed(1)} МБ.</p>
      {:else if hasCloud && (data.remote || offload.running || offload.sent)}
        <p class="note">
          {data.remote ? `На Диске: ${data.remote}.` : ""}
          {offload.running ? " Выгружаю…" : ""}
          {offload.sent ? ` Выгружено: ${offload.sent}.` : ""}
        </p>
      {/if}

      {#if current}
        <div class="halo-review-box">
          {#key clipKey(current)}
            <RecordReview clip={current} remaining={queue.length} {autoplay} {archivePlaying} {busy} onanswer={answer}
              onplay={() => { autoplay = true; stopArchive(); }} />
          {/key}
        </div>
      {:else}
        <div class="halo-done-row">
          {@html icon("done")}
          <b>Всё проверено</b>
          <span class="muted">· очередь пуста</span>
        </div>
      {/if}

      <div class="halo-sep"></div>

      <div class="studio-stack">
        <audio
          bind:this={audio}
          use:archiveAudio
          preload="none"
          onplay={() => { archivePlaying = true; }}
          onpause={() => { archivePlaying = false; }}
          onended={() => { archivePlaying = false; }}
          onerror={(e) => {
            if (selectedKey && e.currentTarget.getAttribute("src")) {
              toast("Не удалось воспроизвести запись.", true);
            }
          }}
        ></audio>
        <div class="row halo-filter-row">
          <div class="seg {styles.filters}" role="group" aria-label="Фильтр записей">
            {#each filters as [value, name, count] (value)}
              <button type="button" class:on={view.filter === value} aria-pressed={view.filter === value}
                onclick={() => saveView({ filter: value, limit: pageSize })}>{name} <small>{count}</small></button>
            {/each}
          </div>
          <span class="spacer"></span>
          {#if hasCloud}
            <button class="btn sm ghost" type="button" disabled={busy} onclick={() => run(() => refresh(true))}>Обновить</button>
          {/if}
          {#if clips.length}
            <button class="btn sm ghost danger" type="button" disabled={busy} onclick={() => { confirmClear = true; }}>{@html icon("trash")}Удалить все</button>
          {/if}
        </div>
        {#if confirmClear && clips.length}
          <div class="inline-confirm" role="alert">
            <span>{hasCloud ? "Удалить все записи с колонки и Яндекс Диска?" : "Удалить все записи для обучения?"}</span>
            <button class="btn danger sm" type="button" disabled={busy} onclick={clearRecords}>
              {@html icon("check")}Удалить все
            </button>
            <button class="btn ghost sm" type="button" disabled={busy} onclick={() => { confirmClear = false; }}>
              {@html icon("x")}Отмена
            </button>
          </div>
        {/if}
        <div class={styles.list}>
          {#each visibleClips.slice(0, view.limit) as clip (clipKey(clip))}
            {@const playing = selectedKey === clipKey(clip) && archivePlaying}
            <div class={styles.clip}>
              <button class="ib {styles.play}" class:playing type="button" aria-label={playing ? "Пауза" : "Прослушать"}
                onclick={() => playClip(clip)}>{@html icon(playing ? "pause" : "play", "solid")}</button>
              <span class={styles.meta}>
                <b>
                  {clipWhen(clip)}
                  {#if clip.remote}
                    <span class="on-cloud" title="На Яндекс Диске — колонка докачает при прослушивании"
                      aria-label="На Яндекс Диске" role="img">{@html icon("cloud")}</span>
                  {/if}
                </b>
                <small>{clipSec(clip).toFixed(1)} с{clipProb(clip) ? ` · ${clipProb(clip)}%` : ""}{clip.reviewed ? " · проверено" : ""}</small>
              </span>
              <div class="seg sm {styles.labels}">
                {#if clip.kind === "bg"}
                  <button type="button" class="on" disabled>Фон</button>
                {:else}
                  <button type="button" class:on={clip.kind === "pos"} aria-pressed={clip.kind === "pos"} disabled={busy}
                    onclick={() => clip.kind !== "pos" && moveClip(clip, "pos")}>Джарвис</button>
                  <button type="button" class:on={clip.kind === "false"} aria-pressed={clip.kind === "false"} disabled={busy}
                    onclick={() => clip.kind !== "false" && moveClip(clip, "false")}>Не Джарвис</button>
                {/if}
              </div>
              <button class="ib {styles.delete}" type="button" aria-label="Удалить" disabled={busy}
                onclick={() => moveClip(clip, "delete")}>{@html icon("x")}</button>
            </div>
          {:else}
            <p class="note">Здесь пока пусто</p>
          {/each}
        </div>
        {#if visibleClips.length > view.limit}
          {@const remaining = visibleClips.length - view.limit}
          <button class="btn sm ghost" type="button" onclick={() => saveView({ limit: view.limit + pageSize })}>
            Показать ещё {Math.min(pageSize, remaining)} из {remaining}
          </button>
        {/if}
      </div>
    </div>

    <div class="halo-tab-pane" hidden={activeTab !== "finetune"}>
      <div class={["studio-stack", styles.finetune]}>
        <div class="row">
          <div class="chips">
            <span class="chip k-pos">Джарвис <b>{counts.pos || 0}</b></span>
            <span class="chip k-false">Не Джарвис <b>{counts.false || 0}</b></span>
            <span class="chip">Фон <b>{counts.bg || 0}</b></span>
          </div>
          <span class="spacer"></span>
          {#if clips.length}
            <a class="btn sm primary" href={recordsUrl + "/download"} download>{@html icon("download")} Скачать</a>
          {:else}
            <button class="btn sm" type="button" disabled>{@html icon("download")} Скачать</button>
          {/if}
        </div>
        <ol class="steps">
          <li>Распакуйте архив — записи уже разложены по ответам.</li>
          <li>Выполните <code>pip install torch numpy</code> и <code>python finetune.py</code>.</li>
          <li>Загрузите <code>wake_new.bin</code> на полке «Сохранённые слова» выше.</li>
        </ol>
        {#if data.prev_model}
          <div><button class="btn sm ghost {styles.restore}" type="button" disabled={busy} onclick={restoreModel}>Вернуть прежнюю модель</button></div>
        {/if}
      </div>
    </div>

    <div class="halo-tab-pane" hidden={activeTab !== "cloud"}>
      <BackgroundRecording onconnection={handleConnection} />
    </div>
  </section>
{:else if pending}
  <p class="note" role="status">Загружаю записи…</p>
{/if}
