<script module>
  import { fmtN } from "#helpers/charts.js";

  const ranges = [
    [900, "15 мин"],
    [3600, "1 ч"],
    [21600, "6 ч"],
    [86400, "24 ч"],
  ];

  const percentScale = [0, 100];
  const metrics = [
    { key: "cpu", title: "Процессор", unit: "%", subtitle: "загрузка всех ядер", scale: percentScale, skipFirst: true },
    { key: "temp", title: "Температура", unit: "°C", subtitle: "процессор", decimals: 1, zeroIsMissing: true },
    { key: "mem", title: "Память занята", unit: "МБ" },
    { key: "wifi", title: "Сигнал Wi-Fi", unit: "дБм", subtitle: "ближе к нулю — лучше", zeroIsMissing: true },
    { key: "disk", title: "Свободно на /data", unit: "МБ", subtitle: "раздел данных колонки" },
    { key: "me", title: "Сам Джарвис", unit: "%", subtitle: "доля CPU колонки", scale: percentScale, skipFirst: true },
  ];

  let selectedRange = 3600;

  function metricSamples(points, metric) {
    return points.filter((point, index) =>
      point[metric.key] != null && (!metric.zeroIsMissing || point[metric.key] !== 0) && (!metric.skipFirst || index > 0));
  }

  function metricSummary(points, metric) {
    const samples = metricSamples(points, metric);
    if (!samples.length) {
      return { latest: null, min: null, avg: null, max: null, sparkLine: null, sparkArea: null };
    }
    const vals = samples.map((s) => s[metric.key]);
    const latest = vals.at(-1);
    const min = Math.min(...vals);
    const max = Math.max(...vals);
    const avg = vals.reduce((a, b) => a + b, 0) / vals.length;

    if (vals.length < 2) {
      return { latest, min, avg, max, sparkLine: null, sparkArea: null };
    }

    const w = 220;
    const h = 38;
    const padY = 4;
    const span = Math.max(0.001, max - min);
    const coords = vals.map((v, i) => {
      const x = (i / (vals.length - 1)) * w;
      const y = h - padY - ((v - min) / span) * (h - padY * 2);
      return `${i ? "L" : "M"}${x.toFixed(1)} ${y.toFixed(1)}`;
    });
    const sparkLine = coords.join("");
    const sparkArea = `${sparkLine}L${w} ${h}L0 ${h}Z`;
    return { latest, min, avg, max, sparkLine, sparkArea };
  }

  function formatMetricValue(metric, value) {
    if (value == null) return "—";
    const dec = metric.decimals || 0;
    return `${fmtN(value, dec)}${metric.unit === "%" || metric.unit === "°C" ? metric.unit : " " + metric.unit}`;
  }
</script>

<script>
  import { onMount } from "svelte";
  import SystemNav from "#components/Shell/SystemNav.svelte";
  import { api, icon, toast } from "#helpers/core.js";
  import { getPanel } from "#state/panelContext.js";
  import { S } from "#state/panelState.js";
  import Chart from "./Chart/Chart.svelte";

  let range = $state(selectedRange);
  let activeKey = $state("cpu");
  let points = $state.raw([]);
  let memoryTotal = $state(0);
  let animation = $state(0);
  let loading = $state(true);
  let loadError = $state("");
  let health = $state.raw(null);
  let healthBusy = $state(false);
  let lastRequest = 0;
  let request;
  let healthController = new AbortController();
  const { onPoll } = getPanel();

  function formatUptime(sec) {
    const s = Math.max(0, Math.floor(sec || 0));
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    if (h > 0) return `${h}ч ${m}м`;
    if (m > 0) return `${m}м`;
    return `${s}с`;
  }

  let healthTiles = $derived.by(() => {
    if (!health) return [];
    const sp = health.speaker || {};
    const gpu = health.voice_gpu || {};
    const cn = health.cybernotes || {};
    const pc = health.pc_companion || {};
    const tg = health.telegram || {};
    const vpn = health.vpn || {};

    const loadedModels = [gpu.whisper_loaded && "Whisper", gpu.qwen_loaded && "Qwen"].filter(Boolean).join("+");
    return [
      {
        id: "speaker",
        label: "Колонка",
        tone: sp.ok ? (sp.mic ? "ok" : "warn") : "bad",
        hint: sp.ok ? formatUptime(sp.uptime_s) : "офлайн",
        detail: sp.ok ? `${sp.version || ""} · аптайм ${formatUptime(sp.uptime_s)}${sp.night ? " · ночь" : ""}` : "Офлайн",
      },
      {
        id: "gpu",
        label: "GPU",
        tone: gpu.ok ? "ok" : "bad",
        hint: gpu.ok ? `${gpu.latency_ms ?? 0} мс` : "нет",
        detail: gpu.ok ? `${gpu.latency_ms ?? 0} мс · ${loadedModels || "готов"}` : (gpu.error || "Недоступен"),
      },
      {
        id: "notes",
        label: "CyberNotes",
        tone: cn.available ? "ok" : "bad",
        hint: cn.available ? `${cn.total_notes ?? 0}` : "нет",
        detail: cn.available ? `Доступно · ${cn.total_notes ?? 0} заметок` : "Каталог недоступен",
      },
      {
        id: "pc",
        label: "ПК",
        tone: !pc.configured ? "off" : pc.ok ? "ok" : "bad",
        hint: !pc.configured ? "—" : pc.ok ? `${pc.latency_ms ?? 0} мс` : "офлайн",
        detail: !pc.configured ? "Не настроен" : pc.ok ? `${pc.latency_ms ?? 0} мс · ${pc.host || pc.os || "онлайн"}` : (pc.error || "Офлайн"),
      },
      {
        id: "tg",
        label: "Telegram",
        tone: tg.configured ? "ok" : "off",
        hint: "",
        detail: tg.configured ? "Подключён" : "Не настроен",
      },
      {
        id: "vpn",
        label: "Сеть",
        tone: vpn.ok ? "ok" : "bad",
        hint: vpn.mode === "tunnel" ? "VPN" : "",
        detail: vpn.mode === "tunnel" ? "VPN-туннель" : vpn.mode === "blocked" ? (vpn.error || "Заблокирован") : "Напрямую",
      },
    ];
  });

  let activeMetric = $derived(metrics.find((m) => m.key === activeKey) || metrics[0]);
  let activeSubtitle = $derived(activeMetric.key === "mem" && memoryTotal ? `из ${memoryTotal} МБ` : (activeMetric.subtitle || "телеметрия"));
  let activeSummary = $derived(metricSummary(points, activeMetric));

  async function loadHealth(notify = false) {
    if (healthBusy) return;
    healthBusy = true;
    try {
      health = await api("GET", "/api/stack-health", undefined, { signal: healthController.signal });
      if (notify) toast("Состояние стека обновлено");
    } catch (error) {
      if (!healthController.signal.aborted && notify) toast(error.message, true);
    } finally {
      healthBusy = false;
    }
  }

  onMount(() => {
    const unsubscribe = onPoll(refresh);
    void refresh(true);
    void loadHealth(false);
    return () => {
      unsubscribe();
      request?.abort();
      healthController.abort();
    };
  });

  async function refresh(force = false) {
    if (!force && (request || Date.now() - lastRequest < 15000)) return;

    request?.abort();
    const controller = new AbortController();
    const { signal } = controller;
    request = controller;
    lastRequest = Date.now();

    try {
      const data = await api("GET", "/api/stats?range=" + range, undefined, { signal });
      points = data.points || [];
      memoryTotal = S.sys?.mem_total_mb || 0;
      loadError = "";
      if (force) animation++;
    } catch (error) {
      if (!signal.aborted && !points.length) loadError = error.message;
    } finally {
      if (request === controller) {
        request = undefined;
        loading = false;
      }
    }
  }

  function selectRange(seconds) {
    if (seconds !== range) {
      range = selectedRange = seconds;
      points = [];
      loading = true;
      loadError = "";
    }
    void refresh(true);
  }

  function selectMetric(key) {
    if (activeKey === key) return;
    activeKey = key;
    animation++;
  }
</script>

<SystemNav current="charts" />

<section class="pulse-shell" aria-label="Мониторинг">
  <!-- Compact Stack-Health Ribbon -->
  <div class="pulse-ribbon" aria-label="Состояние стека">
    <div class="pulse-ribbon-nodes">
      {#if healthTiles.length}
        {#each healthTiles as tile (tile.id)}
          <span class="pulse-node-pill" title={tile.detail}>
            <span class="pulse-dot" data-tone={tile.tone} aria-hidden="true"></span>
            <span>{tile.label}</span>
            {#if tile.hint}<span class="pulse-node-hint">{tile.hint}</span>{/if}
          </span>
        {/each}
      {:else}
        <span class="pulse-ribbon-empty">Проверяю узлы…</span>
      {/if}
    </div>
    <button type="button" class="btn sm ghost pulse-refresh-btn" disabled={healthBusy} onclick={() => void loadHealth(true)}>
      {@html icon("refresh")}<span>Проверить</span>
    </button>
  </div>

  {#if loadError}
    <p class="err" role="alert">{loadError}</p>
  {/if}

  <!-- Focal Interactive Hero Chart -->
  <div class="pulse-hero" aria-busy={loading}>
    <div class="pulse-hero-head">
      <div class="pulse-hero-copy">
        <span class="pulse-kicker">{activeMetric.title} · {activeSubtitle}</span>
        <div class="pulse-hero-val-row">
          <span class="pulse-hero-val">{formatMetricValue(activeMetric, activeSummary.latest)}</span>
          {#if activeSummary.min != null}
            <div class="pulse-hero-stats">
              <span>мин <b>{formatMetricValue(activeMetric, activeSummary.min)}</b></span>
              <span>ср <b>{formatMetricValue(activeMetric, activeSummary.avg)}</b></span>
              <span>макс <b>{formatMetricValue(activeMetric, activeSummary.max)}</b></span>
            </div>
          {/if}
        </div>
      </div>

      <div class="seg" role="group" aria-label="Период графиков">
        {#each ranges as [seconds, label] (seconds)}
          <button type="button" class:on={seconds === range} aria-pressed={seconds === range}
            onclick={() => selectRange(seconds)}>{label}</button>
        {/each}
      </div>
    </div>

    <Chart metric={activeMetric} {points} {animation} ready={!loading && !loadError} embedded={true} />
  </div>

  <!-- 6 Clickable KPI Sparkline Cards (3x2) -->
  <div class="pulse-kpi-grid" role="group" aria-label="Выбор метрики">
    {#each metrics as metric (metric.key)}
      {@const summary = metricSummary(points, metric)}
      <button
        type="button"
        class="pulse-kpi-card"
        class:on={metric.key === activeKey}
        aria-pressed={metric.key === activeKey}
        onclick={() => selectMetric(metric.key)}
      >
        <div class="pulse-kpi-head">
          <span class="pulse-kpi-lbl">{metric.title}</span>
          <span class="pulse-kpi-val">{formatMetricValue(metric, summary.latest)}</span>
        </div>
        <svg class="pulse-spark-svg" viewBox="0 0 220 38" preserveAspectRatio="none" aria-hidden="true">
          {#if summary.sparkArea && summary.sparkLine}
            <path class="pulse-spark-area" d={summary.sparkArea} />
            <path class="pulse-spark-line" d={summary.sparkLine} />
          {:else}
            <line class="pulse-spark-flat" x1="0" x2="220" y1="24" y2="24" />
          {/if}
        </svg>
      </button>
    {/each}
  </div>
</section>
