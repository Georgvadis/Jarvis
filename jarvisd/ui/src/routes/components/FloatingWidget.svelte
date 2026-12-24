<script>
  import { onMount } from "svelte";
  import { icon } from "#helpers/core.js";

  const STORAGE_KEY = "jarvis_floating_widgets_v1";

  let {
    id,
    title = "",
    iconName = "sparkles",
    defaultX = 24,
    defaultY = 76,
    defaultW = 360,
    defaultH = 420,
    minW = 300,
    minH = 210,
    maxW = 760,
    maxH = 820,
    zIndex = 40,
    noHeader = false,
    isMobile = false,
    onFocus = null,
    onClose = null,
    children,
  } = $props();

  let rect = $state({ x: 24, y: 76, w: 360, h: 420 });
  let dirty = $state(false);
  let interaction = $state(null); // "drag" | "resize-se" | "resize-e" | "resize-s" | null
  let start = { px: 0, py: 0, x: 0, y: 0, w: 0, h: 0 };

  function portalToBody(node) {
    if (typeof document !== "undefined") {
      document.body.appendChild(node);
    }
    return {
      destroy() {
        if (node.parentNode) node.parentNode.removeChild(node);
      },
    };
  }

  function clampRect(r) {
    if (typeof window === "undefined") return r;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const w = Math.max(minW, Math.min(maxW, Math.min(vw - 24, r.w)));
    const h = Math.max(minH, Math.min(maxH, Math.min(vh - 32, r.h)));
    const x = Math.max(12, Math.min(vw - w - 12, r.x));
    const y = Math.max(12, Math.min(vh - 56, r.y));
    return { x: Math.round(x), y: Math.round(y), w: Math.round(w), h: Math.round(h) };
  }

  function readStore() {
    try {
      const raw = localStorage.getItem(STORAGE_KEY);
      if (!raw) return {};
      const parsed = JSON.parse(raw);
      return parsed && typeof parsed === "object" ? parsed : {};
    } catch {
      return {};
    }
  }

  function saveRect(r) {
    if (!id || typeof localStorage === "undefined") return;
    try {
      const all = readStore();
      all[id] = r;
      localStorage.setItem(STORAGE_KEY, JSON.stringify(all));
    } catch {
      // ignore storage quota errors
    }
  }

  function resetRect() {
    const next = clampRect({ x: defaultX, y: defaultY, w: defaultW, h: defaultH });
    rect = next;
    dirty = false;
    try {
      const all = readStore();
      delete all[id];
      localStorage.setItem(STORAGE_KEY, JSON.stringify(all));
    } catch {
      // ignore
    }
  }

  onMount(() => {
    const saved = readStore()[id];
    if (saved && typeof saved.x === "number" && typeof saved.w === "number") {
      rect = clampRect({
        x: saved.x,
        y: saved.y,
        w: saved.w,
        h: saved.h,
      });
      dirty = true;
    } else {
      rect = clampRect({ x: defaultX, y: defaultY, w: defaultW, h: defaultH });
      dirty = false;
    }

    const onResize = () => {
      if (!isMobile) rect = clampRect(rect);
    };
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  });

  function beginDrag(event) {
    if (isMobile || event.button !== 0) return;
    if (event.target?.closest?.("button, a, input, textarea, select")) return;
    event.preventDefault();
    onFocus?.(id);
    interaction = "drag";
    start = { px: event.clientX, py: event.clientY, x: rect.x, y: rect.y, w: rect.w, h: rect.h };
    try { event.currentTarget.setPointerCapture(event.pointerId); } catch {}
  }

  function beginResize(kind, event) {
    if (isMobile || event.button !== 0) return;
    event.preventDefault();
    event.stopPropagation();
    onFocus?.(id);
    interaction = kind;
    start = { px: event.clientX, py: event.clientY, x: rect.x, y: rect.y, w: rect.w, h: rect.h };
    try { event.currentTarget.setPointerCapture(event.pointerId); } catch {}
  }

  function onPointerMove(event) {
    if (!interaction) return;
    const dx = event.clientX - start.px;
    const dy = event.clientY - start.py;
    if (interaction === "drag") {
      rect = clampRect({ x: start.x + dx, y: start.y + dy, w: start.w, h: start.h });
      dirty = true;
    } else if (interaction === "resize-se") {
      rect = clampRect({ x: start.x, y: start.y, w: start.w + dx, h: start.h + dy });
      dirty = true;
    } else if (interaction === "resize-e") {
      rect = clampRect({ x: start.x, y: start.y, w: start.w + dx, h: start.h });
      dirty = true;
    } else if (interaction === "resize-s") {
      rect = clampRect({ x: start.x, y: start.y, w: start.w, h: start.h + dy });
      dirty = true;
    }
  }

  function endInteraction() {
    if (!interaction) return;
    interaction = null;
    saveRect(rect);
  }
</script>

<div
  class="fw-window glass-over-media"
  class:is-mobile={isMobile}
  class:is-interacting={Boolean(interaction)}
  class:is-headless={noHeader}
  style={isMobile ? `z-index: ${zIndex};` : `left: ${rect.x}px; top: ${rect.y}px; width: ${rect.w}px; height: ${rect.h}px; z-index: ${zIndex};`}
  role="dialog"
  tabindex="-1"
  aria-label={title || id}
  use:portalToBody
  onpointerdown={() => onFocus?.(id)}
>
  {#if !noHeader}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <header
      class="fw-header"
      ondblclick={resetRect}
      onpointerdown={beginDrag}
      onpointermove={onPointerMove}
      onpointerup={endInteraction}
      onpointercancel={endInteraction}
    >
      <span class="fw-grip" aria-hidden="true"><i></i><i></i><i></i><i></i><i></i><i></i></span>
      <span class="fw-title">
        {@html icon(iconName)}
        <span>{title}</span>
      </span>
      <div class="fw-actions">
        {#if dirty && !isMobile}
          <button type="button" class="fw-ib" onclick={resetRect} aria-label="Сбросить позицию и размер" title="Сбросить">
            {@html icon("rotate")}
          </button>
        {/if}
        <button type="button" class="fw-ib" onclick={() => onClose?.(id)} aria-label="Закрыть панель">
          {@html icon("x")}
        </button>
      </div>
    </header>
  {:else if !isMobile}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="fw-drag-pill-bar"
      ondblclick={resetRect}
      onpointerdown={beginDrag}
      onpointermove={onPointerMove}
      onpointerup={endInteraction}
      onpointercancel={endInteraction}
      aria-label="Перетащить окно"
    >
      <span class="fw-drag-pill" aria-hidden="true"></span>
    </div>
  {/if}

  <div class="fw-body thin-scroll" class:fw-body-flush={noHeader}>
    {@render children?.()}
  </div>

  {#if !isMobile}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="fw-resize-e"
      onpointerdown={(e) => beginResize("resize-e", e)}
      onpointermove={onPointerMove}
      onpointerup={endInteraction}
      onpointercancel={endInteraction}
    ></div>
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="fw-resize-s"
      onpointerdown={(e) => beginResize("resize-s", e)}
      onpointermove={onPointerMove}
      onpointerup={endInteraction}
      onpointercancel={endInteraction}
    ></div>
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="fw-resize-se"
      onpointerdown={(e) => beginResize("resize-se", e)}
      onpointermove={onPointerMove}
      onpointerup={endInteraction}
      onpointercancel={endInteraction}
      aria-label="Изменить размер"
    >
      <svg width="10" height="10" viewBox="0 0 10 10" fill="none" aria-hidden="true">
        <path d="M9 1L1 9M9 5L5 9" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" />
      </svg>
    </div>
  {/if}
</div>

<style>
  .fw-window {
    position: fixed;
    display: flex;
    flex-direction: column;
    border-radius: 16px;
    border: 1px solid rgba(255, 248, 240, 0.11);
    background: rgba(18, 16, 14, 0.78);
    -webkit-backdrop-filter: blur(24px) saturate(165%);
    backdrop-filter: blur(24px) saturate(165%);
    box-shadow: 0 22px 54px rgba(0, 0, 0, 0.44);
    overflow: hidden;
    box-sizing: border-box;
    animation: fw-pop 180ms cubic-bezier(0.22, 1, 0.36, 1) both;
  }
  .fw-window.is-interacting {
    user-select: none;
    transition: none;
    border-color: rgba(var(--tint-rgb, 217 155 112) / 0.34);
  }
  :global(:root[data-theme="light"]) .fw-window {
    background: rgba(250, 248, 244, 0.86);
    border-color: rgba(15, 23, 42, 0.12);
    box-shadow: 0 20px 46px rgba(15, 23, 42, 0.14);
  }

  @keyframes fw-pop {
    from { opacity: 0; transform: scale(0.97) translateY(6px); }
    to   { opacity: 1; transform: scale(1) translateY(0); }
  }

  .fw-window.is-mobile {
    left: 8px;
    right: 8px;
    bottom: 8px;
    top: auto;
    width: auto;
    max-height: 78dvh;
    border-radius: 18px;
  }

  .fw-header {
    height: 44px;
    flex: none;
    padding: 0 10px 0 12px;
    display: flex;
    align-items: center;
    gap: 8px;
    border-bottom: 1px solid rgba(255, 248, 240, 0.08);
    cursor: grab;
    touch-action: none;
    user-select: none;
  }
  .fw-header:active {
    cursor: grabbing;
  }
  :global(:root[data-theme="light"]) .fw-header {
    border-bottom-color: rgba(15, 23, 42, 0.08);
  }

  .fw-grip {
    display: grid;
    grid-template-columns: repeat(2, 3px);
    gap: 2.5px;
    opacity: 0.36;
    flex: none;
  }
  .fw-grip i {
    width: 3px;
    height: 3px;
    border-radius: 999px;
    background: currentColor;
  }
  .fw-header:hover .fw-grip {
    opacity: 0.68;
  }

  .fw-title {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
    flex: 1;
    font-size: 13px;
    font-weight: 600;
    color: var(--fg-primary, #f4f1ea);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .fw-title :global(.ic) {
    width: 15px;
    height: 15px;
    color: var(--acc, #d99b70);
    flex: none;
  }

  .fw-actions {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex: none;
  }
  .fw-ib {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--fg-secondary, #cdc7bc);
    display: grid;
    place-items: center;
    cursor: pointer;
    transition: background-color 0.14s ease, color 0.14s ease, border-color 0.14s ease;
  }
  .fw-ib:hover {
    background: rgba(255, 248, 240, 0.10);
    border-color: rgba(255, 248, 240, 0.10);
    color: var(--fg-primary, #f4f1ea);
  }
  :global(:root[data-theme="light"]) .fw-ib:hover {
    background: rgba(15, 23, 42, 0.06);
    border-color: rgba(15, 23, 42, 0.09);
  }
  .fw-ib :global(.ic) {
    width: 14px;
    height: 14px;
  }

  .fw-drag-pill-bar {
    height: 14px;
    flex: none;
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: grab;
    touch-action: none;
    user-select: none;
  }
  .fw-drag-pill-bar:active {
    cursor: grabbing;
  }
  .fw-drag-pill {
    width: 38px;
    height: 4px;
    border-radius: 999px;
    background: rgba(255, 248, 240, 0.20);
  }
  .fw-drag-pill-bar:hover .fw-drag-pill {
    background: rgba(var(--tint-rgb, 217 155 112) / 0.65);
  }

  .fw-body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overflow-x: hidden;
    padding: 14px;
    box-sizing: border-box;
    container-type: inline-size;
  }
  .fw-body.fw-body-flush {
    padding: 0;
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }

  /* Resize edges & corner grip */
  .fw-resize-e {
    position: absolute;
    top: 12px;
    right: 0;
    bottom: 18px;
    width: 6px;
    cursor: ew-resize;
    touch-action: none;
  }
  .fw-resize-s {
    position: absolute;
    left: 12px;
    right: 18px;
    bottom: 0;
    height: 6px;
    cursor: ns-resize;
    touch-action: none;
  }
  .fw-resize-se {
    position: absolute;
    right: 2px;
    bottom: 2px;
    width: 18px;
    height: 18px;
    display: grid;
    place-items: end;
    padding: 2px;
    box-sizing: border-box;
    color: var(--fg-muted, #9e978c);
    opacity: 0.45;
    cursor: nwse-resize;
    touch-action: none;
    transition: opacity 0.14s ease, color 0.14s ease;
  }
  .fw-window:hover .fw-resize-se,
  .fw-resize-se:hover {
    opacity: 0.9;
    color: var(--acc, #d99b70);
  }
</style>
