<script>
  import { api, icon, jelly, toast } from "#helpers/core.js";
  import { activity, refreshActivity } from "#state/activity.js";

  let { embedded = false } = $props();
  const controller = new AbortController();
  const { signal } = controller;
  const fallbackPresets = [
    { id: "rain", name: "Дождь", kind: "ambient", custom: false },
    { id: "fireplace", name: "Камин", kind: "ambient", custom: false },
    { id: "ocean", name: "Океан", kind: "ambient", custom: false },
    { id: "white", name: "Белый шум", kind: "ambient", custom: false },
    { id: "lofi", name: "Lo-Fi Radio", kind: "radio", custom: false },
    { id: "jazz", name: "Jazz Radio", kind: "radio", custom: false },
    { id: "chill", name: "Space Chill", kind: "radio", custom: false },
  ];

  let showAdd = $state(false);
  let newName = $state("");
  let newUrl = $state("");
  let busy = $state(false);
  let volSlider;
  let draggingVol = $state(false);
  let localVol = $state(70);

  let amb = $derived($activity.ambient || {});
  let active = $derived(amb.active || "");
  let sleepS = $derived(Number(amb.sleep_s || 0));
  let activeSleep = $derived(sleepS > 0 ? Math.round(sleepS / 60) : 0);
  let presets = $derived(amb.presets?.length ? amb.presets : fallbackPresets);
  let elements = $derived(
    presets
      .filter((p) => p.kind !== "radio")
      .sort((a, b) => (a.id === "fireplace" ? -1 : b.id === "fireplace" ? 1 : 0)),
  );
  let radios = $derived(presets.filter((p) => p.kind === "radio"));
  let activeObj = $derived(presets.find((p) => p.id === active) || null);
  let displayVol = $derived(draggingVol ? localVol : (typeof amb.volume === "number" ? amb.volume : localVol));

  const RADIO_DOTS = ["#d18cff", "#d99b70", "#7cc4f6", "#9ee0a8", "#f07a8f"];

  function elementRgb(id) {
    if (id === "fireplace") return "229 154 98";
    if (id === "rain") return "124 196 246";
    if (id === "ocean") return "111 212 192";
    if (id === "white") return "201 195 188";
    if (id === "lofi") return "209 140 255";
    if (id === "jazz") return "217 155 112";
    if (id === "chill") return "124 196 246";
    return "217 155 112";
  }

  function elementDesc(item) {
    if (item.kind === "radio") return "Прямой радиопоток";
    if (item.id === "fireplace") return "Уютный треск дров";
    if (item.id === "rain") return "Шум капель за окном";
    if (item.id === "ocean") return "Мягкий прибой волн";
    if (item.id === "white") return "Ровный фон для сна";
    return "Фоновая атмосфера";
  }

  function radioDot(idx) {
    return RADIO_DOTS[idx % RADIO_DOTS.length];
  }

  function presetIcon(item) {
    if (item.kind === "radio") return "radio";
    if (item.id === "fireplace") return "flame";
    if (item.id === "rain") return "droplets";
    if (item.id === "ocean") return "waves";
    if (item.id === "white") return "wind";
    return "cloud";
  }

  $effect(() => {
    if (!draggingVol && typeof amb.volume === "number" && volSlider) {
      volSlider.set(amb.volume, true);
    }
  });

  async function toggle(id) {
    if (busy) return;
    busy = true;
    const next = active === id ? "" : id;
    try {
      await api("POST", "/api/ambient", { id: next }, { signal });
      await refreshActivity();
      if (!next) toast("Фон и радио выключены");
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  async function setSleep(mins) {
    if (busy) return;
    busy = true;
    try {
      await api("POST", "/api/ambient", { sleep_min: mins }, { signal });
      await refreshActivity();
      toast(mins ? `Таймер сна: ${mins} мин` : "Таймер сна отменён");
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  async function saveVolume(val) {
    try {
      await api("POST", "/api/ambient", { volume: val }, { signal });
      await refreshActivity();
    } catch (error) {
      if (!signal.aborted) {
        if (typeof amb.volume === "number") {
          localVol = amb.volume;
          volSlider?.set(amb.volume, true);
        }
        toast(error.message, true);
      }
    }
  }

  function mountVol(node) {
    volSlider = jelly(node, {
      label: "Громкость фона и радио", min: 5, max: 100, step: 5, format: (v) => `${v}%`, value: displayVol,
      onInput: (v) => {
        draggingVol = true;
        localVol = v;
      },
      onChange: (v) => {
        draggingVol = false;
        localVol = v;
        void saveVolume(v);
      },
    });
    return { destroy: () => { volSlider?.destroy(); volSlider = undefined; controller.abort(); } };
  }

  async function addStation(event) {
    event.preventDefault();
    if (busy) return;
    const name = newName.trim();
    const url = newUrl.trim();
    if (!name || !url) return toast("Укажите название и URL потока", true);
    busy = true;
    try {
      await api("POST", "/api/ambient/stations", { name, url }, { signal });
      await refreshActivity();
      newName = "";
      newUrl = "";
      showAdd = false;
      toast(`Станция «${name}» добавлена`);
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  async function removeStation(id) {
    if (busy) return;
    busy = true;
    try {
      await api("DELETE", "/api/ambient/stations/" + encodeURIComponent(id), undefined, { signal });
      await refreshActivity();
      toast("Станция удалена");
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  function formatSleep(sec) {
    return `${Math.ceil(sec / 60)} мин`;
  }
</script>

{#snippet body()}
  <div class="atmo-stage">
    <div
      class="atmo-win"
      class:active={Boolean(active)}
      style={`--atmo-rgb:${elementRgb(active || "fireplace")}`}
    >
      <div class="atmo-top">
        <div class="atmo-title-wrap">
          <div class="atmo-title">{activeObj ? activeObj.name : "Тишина"}</div>
          <div class="atmo-desc">{activeObj ? elementDesc(activeObj) : "Выберите стихию или радио ниже"}</div>
        </div>
        {#if active}
          <button type="button" class="atmo-stop" disabled={busy} onclick={() => toggle(active)}>
            {@html icon("stop", "solid")}
            <span>Стоп</span>
          </button>
        {/if}
      </div>

      <div class="atmo-dock" role="group" aria-label="Стихии">
        {#each elements as item (item.id)}
          <button
            type="button"
            class="atmo-dock-btn"
            class:on={active === item.id}
            disabled={busy}
            onclick={() => toggle(item.id)}
          >
            {@html icon(presetIcon(item))}
            <span>{item.name}</span>
          </button>
        {/each}
      </div>
    </div>

    <div class="atmo-radios" aria-label="Радиостанции">
      {#each radios as item, idx (item.id)}
        <div class="atmo-rchip-wrap" class:on={active === item.id}>
          <button type="button" class="atmo-rchip" disabled={busy} onclick={() => toggle(item.id)}>
            <span class="atmo-dot" style={`background:${radioDot(idx)}`}></span>
            <span>{item.name}</span>
          </button>
          {#if item.custom}
            <button type="button" class="atmo-rx" disabled={busy} onclick={() => removeStation(item.id)} aria-label={"Удалить " + item.name} title="Удалить станцию">
              {@html icon("x")}
            </button>
          {/if}
        </div>
      {/each}
      <button type="button" class="atmo-add-btn" onclick={() => { showAdd = !showAdd; }} title="Добавить радиопоток">
        {@html icon(showAdd ? "x" : "plus")}
        <span>{showAdd ? "Скрыть" : "Поток"}</span>
      </button>
    </div>

    {#if showAdd}
      <form class="atmo-add" onsubmit={addStation}>
        <input type="text" class="dj-input" maxlength="40" placeholder="Название станции" bind:value={newName} disabled={busy}>
        <div class="atmo-add-row">
          <input type="text" class="dj-input" maxlength="300" placeholder="https://stream.example.com/radio.mp3" bind:value={newUrl} disabled={busy}>
          <button type="submit" class="dj-btn-go" disabled={busy}>{@html icon("plus")}<span>Добавить</span></button>
        </div>
      </form>
    {/if}

    <div class="atmo-vol">
      <div class="atmo-vol-head">
        <span>Громкость фона и радио</span>
        <b>{displayVol}%</b>
      </div>
      <div class="atmo-slider-wrap" use:mountVol role="slider" aria-label="Громкость фона и радио" aria-valuemin="5" aria-valuemax="100" aria-valuenow={displayVol}></div>
    </div>

    <div class="atmo-sleep">
      <span class="dj-sleep-lbl">{@html icon("moon")}<span>{sleepS > 0 ? `Сон: ${formatSleep(sleepS)}` : "Таймер сна"}</span></span>
      <div class="dj-sleep-seg" role="group" aria-label="Таймер сна">
        {#each [0, 15, 30, 60] as m (m)}
          <button
            type="button"
            class="dj-sbtn"
            class:on={activeSleep === m && (m > 0 || sleepS === 0)}
            disabled={busy}
            onclick={() => setSleep(m)}
          >{m === 0 ? "Выкл" : `${m}м`}</button>
        {/each}
      </div>
    </div>
  </div>
{/snippet}

{#if embedded}
  {@render body()}
{:else}
  <section class="card amb-card" aria-label="Камин и атмосфера">
    <h2>{@html icon("flame")} Камин и атмосфера</h2>
    <div class="amb-stack">
      {@render body()}
    </div>
  </section>
{/if}

<style>
  .amb-card h2 {
    margin-bottom: 14px;
  }
  .amb-stack {
    display: grid;
    gap: 14px;
  }
  .amb-stack :global(.amb-grid) {
    gap: 10px;
  }
  .amb-stack :global(.amb-vol),
  .amb-stack :global(.amb-sleep) {
    margin-top: 2px;
  }
</style>
