<script module>
  const swatches = ["#ffffff", "#4fd1c5", "#00b4ff", "#3d6bff", "#5a2dff", "#b04dff", "#ff4d8d", "#ff5a36", "#ffb020", "#3ddc84"];
  const modes = [
    ["listening", "Слушает", "кольцо плавно загорается и дышит"],
    ["thinking", "Думает", "огонёк бежит по кругу"],
    ["speaking", "Говорит", "вспыхивает в такт голосу"],
  ];
</script>

<script>
  import { onMount, untrack } from "svelte";
  import { api, icon, jelly } from "#helpers/core.js";

  let { initial, previewAvailable, globallyEnabled, onedit } = $props();
  const controller = new AbortController();
  const { signal } = controller;
  let led = $state({ ...untrack(() => initial) });
  let activeMode = $state("listening");
  let activeIndex = $derived(Math.max(0, modes.findIndex(([m]) => m === activeMode)));
  let activeMeta = $derived(modes[activeIndex] || modes[0]);
  const modeFallback = { listening: "#4fd1c5", thinking: "#b04dff", speaking: "#ff5a36" };
  let activeColor = $derived(led[activeMode] || modeFallback[activeMode] || "#4fd1c5");
  let intensity = $derived(0.35 + 0.65 * (led.brightness ?? 50) / 100);
  let brightSlider;
  let lastBright = untrack(() => led.brightness);

  onMount(() => () => controller.abort());

  $effect(() => {
    const v = led.brightness;
    if (v !== lastBright) {
      lastBright = v;
      brightSlider?.set(v, true);
    }
  });

  function edit(field, value) {
    if (led[field] === value) return;
    if (field === "brightness") lastBright = value;
    led[field] = value;
    onedit({ [field]: value });
  }

  function preview(mode) {
    if (!previewAvailable) return;
    void api("POST", "/api/leds/preview", { mode, color: led[mode], brightness: led.brightness }, { signal }).catch(() => {});
  }

  function chooseColor(mode, color) {
    edit(mode, color);
    preview(mode);
  }

  function mountBrightness(node) {
    brightSlider = jelly(node, {
      label: "Яркость", min: 5, max: 100, step: 5, format: (v) => `${v}%`, value: led.brightness,
      onInput: (v) => edit("brightness", v),
      onChange: (v) => { edit("brightness", v); preview("listening"); },
    });
    return { destroy: () => { brightSlider.destroy(); brightSlider = undefined; } };
  }
</script>

<section class="card bento-card" id="profile-lighting">
  <h2>{@html icon("sun")} Подсветка кольца</h2>
  <div class="studio-stack">
    <div id="p-led" class="led-prism">
      <div class="led-stage" style={`--led-c: ${activeColor}`}>
        <span class={"ledring led-ring-lg " + activeMode} data-ring={"p-" + activeMode} style:--c={activeColor} style:--b={intensity}></span>
        <div class="led-stage-meta">
          <b>{activeMeta[1]}</b>
          <small>{activeMeta[2]}</small>
        </div>
      </div>

      <div class="led-tabs" role="tablist" aria-label="Режим подсветки">
        <span class="led-tabs-thumb" style={`transform: translateX(${activeIndex * 100}%)`} aria-hidden="true"></span>
        {#each modes as [mode, title] (mode)}
          <button type="button" role="tab" aria-selected={activeMode === mode} class:on={activeMode === mode}
            onclick={() => { activeMode = mode; preview(mode); }}>
            <span class="led-tab-dot" style:background={led[mode] || modeFallback[mode]} aria-hidden="true"></span>
            <span>{title}</span>
          </button>
        {/each}
      </div>

      <div class="led-palette" role="group" aria-label={"Цвет для режима " + activeMeta[1]}>
        {#each swatches as color (color)}
          <button type="button" class="led-orb" class:on={activeColor === color} data-c={color} data-k={activeMode}
            style:--c={color} aria-label={"Цвет " + color} aria-pressed={activeColor === color}
            onclick={() => chooseColor(activeMode, color)}></button>
        {/each}
        <label class="led-orb led-orb-custom" class:on={!swatches.includes(activeColor)} style:--c={activeColor} title="Свой цвет">
          <input type="color" data-k={activeMode} aria-label={"Свой цвет · " + activeMeta[1]} value={activeColor}
            oninput={(event) => edit(activeMode, event.currentTarget.value)}
            onchange={(event) => chooseColor(activeMode, event.currentTarget.value)}>
        </label>
      </div>
    </div>

    <div class="led-bright">
      <div class="vs-mix-row">
        <span class="lbl">Яркость</span>
        <b id="p-br-v" class="vs-val">{led.brightness}%</b>
      </div>
      <div id="p-br" use:mountBrightness role="slider" aria-label="Яркость" aria-valuemin="5" aria-valuemax="100" aria-valuenow={led.brightness}></div>
    </div>
    {#if !globallyEnabled}
      <p class="note">Сейчас подсветка выключена для всех — включается на странице «Колонка».</p>
    {/if}
  </div>
</section>
