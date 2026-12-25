<script>
  import { onMount } from "svelte";
  import SystemNav from "#components/Shell/SystemNav.svelte";
  import {
    bindConnections, closeConnectionDialog, connNetTest, connOpen, CONN_GROUPS, selectConnectionTab,
  } from "#state/connections.js";
  import { icon } from "#helpers/core.js";
  import { plIcon } from "#state/plugins.js";
  import PluginSettings from "./ConnectionDialog/PluginSettings.svelte";
  import PluginWarning from "./ConnectionDialog/PluginWarning.svelte";
  import PluginCatalog from "./PluginCatalog/PluginCatalog.svelte";
  import ServiceEditor from "#components/ServiceEditor/ServiceEditor.svelte";
  import styles from "./Connections.module.css";

  const brandVisuals = {
    chatgpt: {
      svg: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3a4.5 4.5 0 0 1 4.1 2.6A4.5 4.5 0 0 1 20 10a4.5 4.5 0 0 1-1.3 3.2A4.5 4.5 0 0 1 16 20.5a4.5 4.5 0 0 1-4-.5 4.5 4.5 0 0 1-4 .5A4.5 4.5 0 0 1 5.3 13.2 4.5 4.5 0 0 1 4 10a4.5 4.5 0 0 1 3.9-4.4A4.5 4.5 0 0 1 12 3Z"/><circle cx="12" cy="12" r="2.2"/></svg>`,
    },
    openai: {
      svg: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><polygon points="12 3 19.8 7.5 19.8 16.5 12 21 4.2 16.5 4.2 7.5"/><circle cx="12" cy="12" r="3"/></svg>`,
    },
    gemini: {
      svg: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><path d="M12 2.5c.8 5.2 4.3 8.7 9.5 9.5-5.2.8-8.7 4.3-9.5 9.5-.8-5.2-4.3-8.7-9.5-9.5 5.2-.8 8.7-4.3 9.5-9.5Z"/></svg>`,
    },
    grok: {
      svg: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><ellipse cx="12" cy="12" rx="9" ry="4.2" transform="rotate(-32 12 12)"/><path d="M6 18 18.5 5.5"/><circle cx="12" cy="12" r="1.8" fill="currentColor" stroke="none"/></svg>`,
    },
    elevenlabs: {
      svg: `<svg viewBox="0 0 24 24" fill="currentColor"><rect x="7" y="4.5" width="3.4" height="15" rx="1.4"/><rect x="13.6" y="4.5" width="3.4" height="15" rx="1.4"/></svg>`,
    },
    youtube: {
      svg: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><rect x="2.5" y="5" width="19" height="14" rx="4.5"/><polygon points="10 9 15.5 12 10 15" fill="currentColor" stroke="none"/></svg>`,
    },
    vpn: {
      svg: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3 4.5 6.2v5.3c0 4.6 3.2 8.7 7.5 9.8 4.3-1.1 7.5-5.2 7.5-9.8V6.2L12 3Z"/><path d="M9.5 12.2 11.2 14l3.5-3.8"/></svg>`,
    },
  };

  function brandId(item) {
    return item?.id || (item?.key || "").replace(/^svc:/, "");
  }

  function brandOf(item) {
    return brandVisuals[brandId(item)] || null;
  }

  function brandClass(item) {
    const id = brandId(item);
    return brandVisuals[id] ? `brand-${id}` : "";
  }

  let { openKey } = $props();
  let modal = $state();
  let dialog = $state.raw(null);
  let phase = $state("hidden");
  let catalog = $state.raw(null);
  let svcFilter = $state("all");
  let pinging = $state(false);
  let pingTimer = null;

  let counts = $derived({
    svc: catalog?.services.filter((service) => service.on).length || 0,
    totalSvc: catalog?.services.length || 0,
    pl: catalog?.plugins.filter((plugin) => plugin.x.inst).length || 0,
  });

  let leftNodes = $derived(
    (catalog?.services || [])
      .filter((s) => s.group === "voice")
      .sort((a, b) => Number(b.on) - Number(a.on))
      .slice(0, 3),
  );

  let rightNodes = $derived(
    (catalog?.services || [])
      .filter((s) => s.group !== "voice")
      .sort((a, b) => Number(b.on) - Number(a.on))
      .slice(0, 3),
  );

  let activeGroups = $derived(
    CONN_GROUPS.filter(([group]) => (catalog?.services || []).some((s) => s.group === group)),
  );

  let filteredServices = $derived(
    (catalog?.services || [])
      .filter((s) => svcFilter === "all" || s.group === svcFilter)
      .sort((a, b) => Number(b.on) - Number(a.on)),
  );

  onMount(() => {
    const unbind = bindConnections(modal,
      (next) => { catalog = next; },
      (next) => { dialog = next; },
      (next) => { phase = next; },
      openKey,
    );
    return () => {
      if (pingTimer) clearTimeout(pingTimer);
      unbind?.();
    };
  });

  function selectFilter(id) {
    if (id === "pl") {
      selectConnectionTab("pl");
    } else {
      svcFilter = id;
      if (catalog?.tab !== "svc") selectConnectionTab("svc");
    }
  }

  function runPing(event) {
    pinging = true;
    if (pingTimer) clearTimeout(pingTimer);
    connNetTest(event.currentTarget);
    pingTimer = setTimeout(() => { pinging = false; }, 1400);
  }
</script>

<SystemNav current="connections" />

<section class="beam-shell" aria-label="Сервисы и ИИ">
  <!-- Hero Animated Beam Topology -->
  <div class="beam-canvas">
    <div class="beam-head">
      <div>
        <h1 class="beam-title">Сервисы и ИИ</h1>
        <p class="beam-sub">Живая топология подключений вокруг ядра Jarvis</p>
      </div>
      <button class="btn beam-ping-btn" type="button" data-net onclick={runPing}
        data-tip="Проверить пинг к подключённым облакам">
        {@html icon("radio")}<span>Проверить связь</span>
      </button>
    </div>

    <div class="beam-stage">
      <div class="beam-col">
        {#each leftNodes as svc (svc.key)}
          <button type="button" class="beam-node" class:on={svc.on} class:bad={svc.status.cls === "bad"}
            onclick={() => connOpen(svc.key)}>
            <span class="beam-node-left">
              <span class={["beam-dot", svc.status.cls === "bad" ? "bad" : svc.on ? "ok" : "off"]} aria-hidden="true"></span>
              <span class="beam-node-name">{svc.name}</span>
            </span>
            <span class="beam-node-st">{svc.on ? "В сети" : "Выкл"}</span>
          </button>
        {/each}
      </div>

      <div class="beam-center">
        <svg class="beam-svg" viewBox="0 0 400 220" preserveAspectRatio="none" aria-hidden="true">
          {#if leftNodes.length === 1}
            <path class="beam-path-base" d="M 0 110 C 90 110, 120 110, 200 110"/>
            <path class="beam-path-flow" class:pinging d="M 0 110 C 90 110, 120 110, 200 110"/>
          {:else if leftNodes.length === 2}
            <path class="beam-path-base" d="M 0 72 C 95 72, 115 110, 200 110"/>
            <path class="beam-path-base" d="M 0 148 C 95 148, 115 110, 200 110"/>
            <path class="beam-path-flow" class:pinging d="M 0 72 C 95 72, 115 110, 200 110"/>
            <path class="beam-path-flow" class:pinging d="M 0 148 C 95 148, 115 110, 200 110"/>
          {:else if leftNodes.length >= 3}
            <path class="beam-path-base" d="M 0 36 C 95 36, 115 110, 200 110"/>
            <path class="beam-path-base" d="M 0 110 C 90 110, 120 110, 200 110"/>
            <path class="beam-path-base" d="M 0 184 C 95 184, 115 110, 200 110"/>
            <path class="beam-path-flow" class:pinging d="M 0 36 C 95 36, 115 110, 200 110"/>
            <path class="beam-path-flow" class:pinging d="M 0 110 C 90 110, 120 110, 200 110"/>
            <path class="beam-path-flow" class:pinging d="M 0 184 C 95 184, 115 110, 200 110"/>
          {/if}

          {#if rightNodes.length === 1}
            <path class="beam-path-base" d="M 400 110 C 310 110, 280 110, 200 110"/>
            <path class="beam-path-flow" class:pinging d="M 400 110 C 310 110, 280 110, 200 110"/>
          {:else if rightNodes.length === 2}
            <path class="beam-path-base" d="M 400 72 C 305 72, 285 110, 200 110"/>
            <path class="beam-path-base" d="M 400 148 C 305 148, 285 110, 200 110"/>
            <path class="beam-path-flow" class:pinging d="M 400 72 C 305 72, 285 110, 200 110"/>
            <path class="beam-path-flow" class:pinging d="M 400 148 C 305 148, 285 110, 200 110"/>
          {:else if rightNodes.length >= 3}
            <path class="beam-path-base" d="M 400 36 C 305 36, 285 110, 200 110"/>
            <path class="beam-path-base" d="M 400 110 C 310 110, 280 110, 200 110"/>
            <path class="beam-path-base" d="M 400 184 C 305 184, 285 110, 200 110"/>
            <path class="beam-path-flow" class:pinging d="M 400 36 C 305 36, 285 110, 200 110"/>
            <path class="beam-path-flow" class:pinging d="M 400 110 C 310 110, 280 110, 200 110"/>
            <path class="beam-path-flow" class:pinging d="M 400 184 C 305 184, 285 110, 200 110"/>
          {/if}
        </svg>

        <div class="beam-core" class:pinging>
          <span class="beam-core-brand">JARVIS</span>
          <span class="beam-core-meta">{counts.svc}/{counts.totalSvc} · {counts.pl} пл.</span>
        </div>
      </div>

      <div class="beam-col">
        {#each rightNodes as svc (svc.key)}
          <button type="button" class="beam-node" class:on={svc.on} class:bad={svc.status.cls === "bad"}
            onclick={() => connOpen(svc.key)}>
            <span class="beam-node-left">
              <span class={["beam-dot", svc.status.cls === "bad" ? "bad" : svc.on ? "ok" : "off"]} aria-hidden="true"></span>
              <span class="beam-node-name">{svc.name}</span>
            </span>
            <span class="beam-node-st">{svc.on ? "В сети" : "Выкл"}</span>
          </button>
        {/each}
      </div>
    </div>
  </div>

  {#if catalog}
    <div class="beam-bar">
      <div class="beam-filters" id="cx-tabs" role="tablist" aria-label="Категории подключений">
        <button type="button" role="tab" class="beam-filter-btn"
          class:on={catalog.tab === "svc" && svcFilter === "all"}
          aria-selected={catalog.tab === "svc" && svcFilter === "all"}
          onclick={() => selectFilter("all")}>Все</button>

        {#each activeGroups as [group, title] (group)}
          <button type="button" role="tab" class="beam-filter-btn"
            class:on={catalog.tab === "svc" && svcFilter === group}
            aria-selected={catalog.tab === "svc" && svcFilter === group}
            onclick={() => selectFilter(group)}>{title}</button>
        {/each}

        <button type="button" role="tab" id="cx-tab-pl" data-tab="pl" class="beam-filter-btn"
          class:on={catalog.tab === "pl"}
          aria-selected={catalog.tab === "pl"}
          aria-controls="conns"
          onclick={() => selectFilter("pl")}>
          <span>Плагины</span>
          {#if counts.pl}<span class="beam-count">{counts.pl}</span>{/if}
        </button>
      </div>

      <span class="beam-summary">{counts.svc} активных · {counts.pl} плагинов</span>
    </div>

    <div id="conns" role="tabpanel">
      {#if catalog.tab === "svc"}
        <div class="beam-grid">
          {#each filteredServices as service (service.key)}
            {@const brand = brandOf(service)}
            <button type="button" class="beam-svc-card" class:on={service.on}
              class:bad={service.status.cls === "bad"} data-item={service.key}
              onclick={() => connOpen(service.key)}>
              <div class="beam-svc-left">
                <span class={["beam-logo", brandClass(service), { on: service.on }]} aria-hidden="true">
                  {#if brand}
                    {@html brand.svg}
                  {:else if service.icon}
                    {@html icon(service.icon)}
                  {:else}
                    {service.mono}
                  {/if}
                </span>
                <div class="beam-svc-copy">
                  <span class="beam-svc-name">{service.name}</span>
                  <span class="beam-svc-about">{service.about}</span>
                </div>
              </div>
              <span class="beam-svc-status">
                <span class={["beam-dot", service.status.cls === "bad" ? "bad" : service.status.cls === "warn" ? "warn" : service.on ? "ok" : "off"]} aria-hidden="true"></span>
                <span class="beam-svc-st-text">{service.status.text}</span>
              </span>
            </button>
          {/each}
        </div>
      {:else}
        <div class="beam-plugins-wrap">
          <PluginCatalog {catalog} />
        </div>
      {/if}
    </div>
  {/if}
</section>

<div class="modal" class:hidden={phase === "hidden"} class:in={phase === "in"} class:out={phase === "out"}
  id="cn-modal" role="dialog" aria-modal="true" aria-labelledby="cn-mt" bind:this={modal}>
  <div class="modal-bg" role="presentation" data-close onclick={closeConnectionDialog}></div>
  <div class="modal-card cn-card" id="cn-card">
    {#if dialog?.warning}
      <PluginWarning warning={dialog.warning} close={closeConnectionDialog} />
    {:else if dialog?.item}
      {@const item = dialog.item}
      {@const brand = item.kind === "svc" ? brandOf(item) : null}
      {#key item.key}
        <div class="cn-mh">
          <span class={[styles.logo, brandClass(item)]}>
            {#if item.kind === "pl"}
              {@html plIcon(item.icon)}
            {:else if brand}
              {@html brand.svg}
            {:else if item.icon}
              {@html icon(item.icon)}
            {:else}
              {item.mono}
            {/if}
          </span>
          <div class="char-n">
            <h2 id="cn-mt">{item.x?.inst?.name || item.name}</h2>
            <span class={["st", dialog.status.cls]}>{dialog.status.text}</span>
          </div>
          <button class="ib" type="button" data-close aria-label="Закрыть" onclick={closeConnectionDialog}>{@html icon("x")}</button>
        </div>
        {#if item.kind === "svc"}
          <ServiceEditor service={item} state={dialog.state} refresh={dialog.refresh} />
        {:else}
          <PluginSettings plugin={item.x} services={dialog.services}
            training={item.id === "training" ? dialog.state.settings.wake_training : undefined} />
        {/if}
      {/key}
    {/if}
  </div>
</div>
