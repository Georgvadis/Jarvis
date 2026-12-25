<script module>
  const defaultPhrase = "Джарвис";
  const positives = 10;
  const negatives = 3;
  const totalSamples = positives + negatives;

  function sampleLabel(index) {
    return index < positives ? `Фраза ${index + 1}` : `Фон ${index - positives + 1}`;
  }

  function sampleInstructions(count, word) {
    const label = word?.trim() || defaultPhrase;
    if (count === totalSamples) return "Все 13 записей готовы — нажмите на сферу, чтобы обучить модель.";
    if (count >= positives) return `Шаг ${count + 1} из ${totalSamples} (фон ${count - positives + 1}/${negatives}): скажите обычную фразу без «${label}».`;
    return `Шаг ${count + 1} из ${totalSamples} (фраза ${count + 1}/${positives}): нажмите на сферу и скажите «${label}».`;
  }

  function ringArcPath(index, total) {
    const cx = 110;
    const cy = 110;
    const r = 92;
    const step = (Math.PI * 2) / total;
    const gap = 0.09;
    const a0 = -Math.PI / 2 + index * step + gap / 2;
    const a1 = -Math.PI / 2 + (index + 1) * step - gap / 2;
    const x0 = cx + r * Math.cos(a0);
    const y0 = cy + r * Math.sin(a0);
    const x1 = cx + r * Math.cos(a1);
    const y1 = cy + r * Math.sin(a1);
    return `M ${x0.toFixed(1)} ${y0.toFixed(1)} A ${r} ${r} 0 0 1 ${x1.toFixed(1)} ${y1.toFixed(1)}`;
  }

  function peakToNorm(val) {
    if (!val || val <= 0) return 0.08;
    const norm = Math.sqrt(Math.min(val, 6000) / 6000);
    return Math.max(0.08, Math.min(1, norm));
  }

  function barH(val) {
    return Math.round(peakToNorm(val) * 26);
  }

  function barY(val) {
    return 27 - barH(val);
  }
</script>

<script>
  import { onMount } from "svelte";
  import { SvelteMap } from "svelte/reactivity";
  import { api, icon, toast, upload } from "#helpers/core.js";
  import { reload, speaker } from "#state/panelState.js";
  import { PROFILES, loadWakeProfiles, modelLabel, recordWakeSample, selectWakeProfile, wakeSampleUrl } from "#helpers/wake-training.js";

  const controller = new AbortController();
  const { signal } = controller;
  const results = new SvelteMap();

  let data = $state.raw(null);
  let loadError = $state("");
  let busy = $state("");
  let confirmRemoveId = $state("");
  let phrase = $state($speaker?.settings?.wake_word || defaultPhrase);
  let assignProfileId = $state("");
  let phraseInput = $state();
  let samples = $state.raw([]);
  let reviewed = $state(0);
  let prompt = $state("");
  let recordingLive = $state(false);
  let previewUrl = $state("");
  let audio = $state();
  const MIC_BARS = 36;
  let micOnline = $state(true);
  let micThreshold = $state(280);
  let micPeak = $state(0);
  let micHistory = $state(Array(MIC_BARS).fill(0));
  let micHeard = $derived(micOnline && micPeak >= micThreshold);

  function peakToPct(val) {
    if (!val || val <= 0) return 6;
    const norm = Math.sqrt(Math.min(val, 6000) / 6000);
    return Math.max(6, Math.min(100, Math.round(norm * 100)));
  }

  let thresholdY = $derived(barY(micThreshold));

  let assistants = $derived($speaker?.profiles || []);
  let complete = $derived(samples.length === totalSamples);
  let instructions = $derived(
    busy === "train" ? "Обучаю и проверяю модель…" : prompt || sampleInstructions(samples.length, phrase),
  );
  let savedCustom = $derived((data?.profiles || []).filter((p) => p.id));

  function assignedTo(wakeId) {
    return assistants.filter((a) => a.wake_profile === wakeId);
  }

  onMount(() => {
    refresh().catch((error) => {
      if (!signal.aborted) loadError = error.message;
    });
    let timer = null;
    let alive = true;
    async function pollMic() {
      if (!alive || signal.aborted) return;
      if (typeof document !== "undefined" && document.hidden) {
        return;
      }
      try {
        const res = await api("GET", "/api/mic-level", undefined, { signal });
        if (!alive || signal.aborted) return;
        const pk = Number(res?.peak || 0);
        micOnline = res?.online !== false;
        if (res?.threshold) micThreshold = Number(res.threshold);
        micPeak = pk;
        micHistory = [...micHistory.slice(1), pk];
      } catch {
        // ignore transient poll errors
      }
      if (alive && !signal.aborted) timer = setTimeout(pollMic, 140);
    }
    const onVis = () => {
      if (!document.hidden && alive && !signal.aborted) {
        if (timer) clearTimeout(timer);
        void pollMic();
      }
    };
    document.addEventListener("visibilitychange", onVis);
    void pollMic();
    return () => {
      alive = false;
      if (timer) clearTimeout(timer);
      document.removeEventListener("visibilitychange", onVis);
      controller.abort();
      clearPreview();
    };
  });

  async function refresh() {
    data = await loadWakeProfiles(signal);
    if (!assignProfileId && !samples.length) {
      const selectedProf = (data?.profiles || []).find((p) => p.id === data?.selected);
      if (selectedProf?.phrase) phrase = selectedProf.phrase;
      const linked = assistants.find((a) => data?.selected && a.wake_profile === data.selected)
        || assistants.find((a) => a.name.toLowerCase() === phrase.trim().toLowerCase());
      if (linked) assignProfileId = linked.id;
    }
  }

  async function run(operation, action) {
    if (busy) return;
    busy = operation;
    try {
      await action();
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      busy = "";
    }
  }

  function pickAssistant(asst) {
    if (busy || samples.length > 0) return;
    if (assignProfileId === asst.id) {
      assignProfileId = "";
      return;
    }
    assignProfileId = asst.id;
    phrase = asst.name;
  }

  function changeProfile(event) {
    const select = event.currentTarget;
    const id = select.value;
    select.value = data.selected;
    void run("select", async () => {
      await selectWakeProfile(id);
      if (signal.aborted) return;
      data = { ...data, selected: id };
      await reload();
    });
  }

  function removeProfile(profile) {
    confirmRemoveId = "";
    void run("remove", async () => {
      await api("DELETE", PROFILES + "/" + encodeURIComponent(profile.id));
      if (signal.aborted) return;
      results.delete(profile.id);
      await Promise.all([refresh(), reload()]);
      toast("Модель удалена");
    });
  }

  function testProfile(profile) {
    void run("test", async () => {
      audio?.pause();
      results.set(profile.id, { tone: "wait", text: "Приготовьтесь…" });
      try {
        const pcm = await recordWakeSample(signal, 800, () => {
          results.set(profile.id, { tone: "live", text: `Говорите «${profile.phrase}»` });
        });
        const result = await upload("POST", "/api/train/wake/test/" + encodeURIComponent(profile.id), pcm, { signal });
        results.set(profile.id, result.detected
          ? { tone: "ok", text: "Распознано" }
          : { tone: "bad", text: "Не распознано" });
      } catch (error) {
        if (!signal.aborted) results.set(profile.id, { tone: "bad", text: error.message });
      }
    });
  }

  function clearPreview() {
    audio?.pause();
    if (previewUrl) URL.revokeObjectURL(previewUrl);
    previewUrl = "";
  }

  function resetSamples() {
    if (busy) return;
    clearPreview();
    samples = [];
    reviewed = 0;
  }

  function listen(index) {
    clearPreview();
    reviewed = index;
    if (samples[index]) previewUrl = wakeSampleUrl(samples[index]);
  }

  function record(index) {
    const word = phrase.trim();
    if (!word) {
      toast("Введите слово или фразу", true);
      phraseInput?.focus();
      return;
    }
    void run("record", async () => {
      clearPreview();
      prompt = "Приготовьтесь…";
      recordingLive = false;
      try {
        const pcm = await recordWakeSample(signal, 700, () => {
          recordingLive = true;
          prompt = index < positives ? `Говорите «${word}»` : "Скажите обычную фразу";
        });
        signal.throwIfAborted();
        const next = samples.slice();
        next[index] = pcm;
        samples = next;
      } finally {
        recordingLive = false;
        if (!signal.aborted) {
          prompt = "";
          listen(index < samples.length ? index : reviewed);
        }
      }
    });
  }

  async function maybeAssignToAssistant(newWakeId) {
    if (!assignProfileId || !newWakeId) return false;
    const target = assistants.find((a) => a.id === assignProfileId);
    if (!target) return false;
    await api("PUT", "/api/profile", { ...target, wake_profile: newWakeId });
    await reload();
    toast(`Слово обучено и привязано к «${target.name}»`);
    return true;
  }

  function uploadModel(event) {
    const input = event.currentTarget;
    const file = input.files?.[0];
    input.value = "";
    if (!file) return;
    const modelUrl = PROFILES + "?phrase=" + encodeURIComponent(phrase.trim());
    void run("upload", async () => {
      const res = await upload("PUT", modelUrl, file);
      if (signal.aborted) return;
      await refresh();
      const newId = res?.profile?.id || res?.id || "";
      const assigned = await maybeAssignToAssistant(newId);
      phrase = defaultPhrase;
      assignProfileId = "";
      if (!assigned) toast("Модель загружена");
    });
  }

  function train() {
    if (!complete) return;
    const word = phrase.trim();
    const trainUrl = "/api/train/wake/train?phrase=" + encodeURIComponent(word);
    void run("train", async () => {
      audio?.pause();
      const res = await upload("POST", trainUrl, new Blob(samples));
      if (signal.aborted) return;
      clearPreview();
      samples = [];
      reviewed = 0;
      await refresh();
      const newId = res?.profile?.id || res?.id || (data?.profiles || []).find((p) => p.phrase === word && p.id)?.id || "";
      const assigned = await maybeAssignToAssistant(newId);
      phrase = defaultPhrase;
      assignProfileId = "";
      if (!assigned) toast("Модель обучена и сохранена");
    });
  }
</script>

{#if loadError}
  <p class="err" role="alert">{loadError}</p>
{:else if !data}
  <div class="card plg-empty" role="status"><span class="spin"></span><p class="muted">Загружаю фразы…</p></div>
{:else}
  <section class={["halo-stage", { recording: recordingLive, complete }]} aria-label="Обучение слова">
    {#if assistants.length}
      <div class="halo-assts" role="group" aria-label="Выбор персонажа">
        {#each assistants as asst (asst.id)}
          <button
            type="button"
            class="halo-asst-pill"
            class:on={assignProfileId === asst.id}
            disabled={!!busy || samples.length > 0}
            onclick={() => pickAssistant(asst)}
          >
            <span class={"av sm c" + (asst.color || 1)} class:av-img={Boolean(asst.avatar)}>
              {#if asst.avatar}<img src={asst.avatar} alt="">{:else}{(asst.name || "?").trim()[0] || "?"}{/if}
            </span>
            <span>{asst.name}</span>
          </button>
        {/each}
      </div>
    {/if}

    <div class="halo-phrase-wrap">
      <input
        id="wake-phrase"
        class="halo-phrase-input"
        type="text"
        maxlength="48"
        autocomplete="off"
        aria-label="Слово или фраза"
        placeholder="Например: Рюк"
        bind:this={phraseInput}
        bind:value={phrase}
        readonly={!!busy || samples.length > 0}
      >
    </div>

    <p class="halo-hint" role="status">{instructions}</p>

    {#if data.training}
      <div class="halo-orb-wrap">
        <div class="halo-glow" aria-hidden="true"></div>
        <svg class="halo-ring" viewBox="0 0 220 220" role="group" aria-label="Записанные дубли">
          {#each Array.from({ length: totalSamples }, (_, idx) => idx) as idx (idx)}
            {@const recorded = idx < samples.length}
            {@const isNeg = idx >= positives}
            {#if recorded && !busy}
              <path
                d={ringArcPath(idx, totalSamples)}
                class={["halo-seg", { rec: true, neg: isNeg, sel: reviewed === idx }]}
                role="button"
                tabindex="0"
                aria-label={sampleLabel(idx)}
                onclick={() => listen(idx)}
                onkeydown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); listen(idx); } }}
              >
                <title>{sampleLabel(idx)}</title>
              </path>
            {:else}
              <path
                d={ringArcPath(idx, totalSamples)}
                class={["halo-seg", { rec: recorded, neg: isNeg, sel: recorded && reviewed === idx }]}
              >
                <title>{sampleLabel(idx)}</title>
              </path>
            {/if}
          {/each}
        </svg>

        <button
          class="halo-orb-btn"
          type="button"
          disabled={!!busy}
          onclick={() => (complete ? train() : record(samples.length))}
        >
          {@html icon(complete ? "sparkles" : "mic")}
          <span class="halo-orb-count">{samples.length}/{totalSamples}</span>
          <span class="halo-orb-lbl">
            {#if busy === "record"}Запись…{:else if busy === "train"}Обучаю…{:else if complete}Обучить{:else if samples.length >= positives}Фон{:else}Записать{/if}
          </span>
        </button>
      </div>

      <div class="halo-capsule">
        <span
          class="halo-dot"
          class:on={micHeard}
          class:rec={recordingLive}
          class:off={!micOnline}
          title={!micOnline ? "Микрофон недоступен" : micHeard ? "Слышу голос" : "Микрофон колонки"}
        ></span>

        <svg class="halo-wave" viewBox="0 0 240 28" preserveAspectRatio="none" aria-label="Уровень микрофона колонки">
          <line class="halo-thresh" x1="0" y1={thresholdY} x2="240" y2={thresholdY}></line>
          {#each micHistory as val, i (i)}
            <rect
              class="halo-bar"
              class:hot={val >= micThreshold}
              x={i * 6.66}
              y={barY(val)}
              width="4.2"
              height={barH(val)}
              rx="2"
            ></rect>
          {/each}
        </svg>

        <span class="halo-peak">{micPeak}</span>

        {#if samples.length > 0}
          <button
            class="btn sm ghost"
            type="button"
            disabled={!!busy}
            onclick={() => record(reviewed)}
            title={`Перезаписать ${sampleLabel(reviewed)}`}
          >
            {@html icon("refresh")}
          </button>
          <button
            class="ib danger"
            type="button"
            disabled={!!busy}
            title="Сбросить все записи"
            aria-label="Сбросить все записи"
            onclick={resetSamples}
          >
            {@html icon("trash")}
          </button>
        {/if}
      </div>

      {#if previewUrl}
        <div class="halo-preview">
          <span class="meta">{sampleLabel(reviewed)}</span>
          <audio bind:this={audio} src={previewUrl} controls preload="metadata"></audio>
        </div>
      {/if}
    {/if}

    <div class="halo-shelf-wrap">
      <div class="halo-shelf-head">
        <h2 class="halo-shelf-title">{@html icon("mic")} Сохранённые слова</h2>
        <div class="halo-shelf-tools">
          <select id="wake-pick" class="halo-select" aria-label="Общее слово колонки" value={data.selected} disabled={!!busy} onchange={changeProfile}>
            {#each data.profiles as profile (profile.id)}
              <option value={profile.id}>{modelLabel(profile)}</option>
            {/each}
          </select>
          <label class="btn sm ghost halo-upload" class:disabled={!!busy || samples.length > 0}>
            {@html icon("upload")}
            <span>Загрузить .bin</span>
            <input type="file" accept=".bin,application/octet-stream" hidden disabled={!!busy || samples.length > 0} onchange={uploadModel}>
          </label>
        </div>
      </div>

      {#if savedCustom.length}
        <div class="halo-shelf">
          {#each savedCustom as profile (profile.id)}
            {@const res = results.get(profile.id)}
            {@const linked = assignedTo(profile.id)}
            <div class="halo-word-card">
              <div class="halo-word-meta">
                <b>{profile.phrase}</b>
                <div class="halo-word-badges">
                  {#if profile.id === data.selected}
                    <span class="chip">Общее</span>
                  {/if}
                  {#each linked as a (a.id)}
                    <span class="chip">{a.name}</span>
                  {/each}
                  {#if res}
                    <span class={["badge", res.tone === "ok" ? "ok" : res.tone === "bad" ? "bad" : "acc"]}>{res.text}</span>
                  {/if}
                </div>
              </div>
              <div class="halo-word-acts">
                {#if data.training}
                  <button class="btn sm ghost" type="button" disabled={!!busy} onclick={() => testProfile(profile)}>
                    {@html icon("mic")} Тест
                  </button>
                {/if}
                {#if confirmRemoveId === profile.id}
                  <button class="ib danger" type="button" disabled={!!busy} aria-label="Подтвердить удаление" onclick={() => removeProfile(profile)}>
                    {@html icon("check")}
                  </button>
                  <button class="ib" type="button" disabled={!!busy} aria-label="Отмена" onclick={() => { confirmRemoveId = ""; }}>
                    {@html icon("x")}
                  </button>
                {:else}
                  <button class="ib danger" type="button" disabled={!!busy} title="Удалить модель" aria-label="Удалить модель" onclick={() => { confirmRemoveId = profile.id; }}>
                    {@html icon("trash")}
                  </button>
                {/if}
              </div>
            </div>
          {/each}
        </div>
      {:else}
        <p class="empty-msg">Обученные слова появятся здесь — их можно привязать к конкретным персонажам.</p>
      {/if}
    </div>
  </section>
{/if}
