<script>
  import { onMount } from "svelte";
  import { icon, observePills, toast } from "#helpers/core.js";
  import { activity, runActivityNext, stopActivityItem, summarizeActivity } from "#state/activity.js";
  import { subscribeMusic } from "#state/player.js";
  import { ACCENTS, setAccent, themeState, toggleThemeMode } from "#state/theme.js";
  import CommandPalette from "#components/Shell/CommandPalette.svelte";
  import Gate from "#components/Shell/Gate/Gate.svelte";
  import SpeakerDock from "#components/Shell/SpeakerDock.svelte";

  let { access, login, logout, retry = null, sidebar, orb, navigation, children } = $props();
  let active = $derived(access.status === "active");
  let profiles = $derived(sidebar?.profiles || []);
  let activeProfile = $derived(profiles.find((p) => p.active) || profiles[0] || null);
  let activeProfileId = $derived(activeProfile?.id || "");
  let page = $derived(navigation?.nav || "home");
  let view = $state();
  let cmdOpen = $state(false);
  let galleryNavOpen = $state(false);
  let playing = $state(false);

  let isTalking = $derived(orb.state === "listening" || orb.state === "thinking" || orb.state === "speaking");
  let liveItems = $derived(summarizeActivity($activity));
  let studioActive = $derived(
    Boolean(
      $activity.reader?.running
      || $activity.games?.active_game
      || $activity.debate_active
      || Boolean($activity.timers?.length)
      || ($activity.modes?.mode && $activity.modes.mode !== "normal")
    )
  );
  let mediaActive = $derived(Boolean(playing || $activity.dj?.active || $activity.ambient?.active));
  let isSettingsPage = $derived(["speaker", "connections", "charts", "logs", "security", "training"].includes(page));
  let isAssistantsPage = $derived(page === "assistants" || page.startsWith("p:") || page === "characters");

  let pageLabel = $derived(
    page === "home" ? ""
      : isAssistantsPage ? "Ассистенты"
      : page === "player" ? "Медиа"
      : page === "studio" ? "Студия"
      : page === "memory" ? "Память"
      : page === "speaker" ? "Колонка"
      : page === "connections" ? "Сервисы"
      : page === "charts" ? "Мониторинг"
      : page === "logs" ? "Журнал"
      : page === "security" ? "Доступ"
      : page === "training" ? "Обучение"
      : ""
  );

  let navItems = $derived([
    { href: "/", num: "01", label: "Главная", active: page === "home", dot: false },
    { href: "/assistants", num: "02", label: "Ассистенты", active: isAssistantsPage, dot: false },
    { href: "/player", num: "03", label: "Медиа", active: page === "player", dot: mediaActive },
    { href: "/studio", num: "04", label: "Студия", active: page === "studio", dot: studioActive },
    { href: "/memory", num: "05", label: "Память", active: page === "memory", dot: false },
    { href: "/speaker", num: "06", label: "Настройки", active: isSettingsPage, dot: Boolean(sidebar?.updateAvailable) },
  ]);

  let activeLedColor = $derived.by(() => {
    const raw = String(activeProfile?.led?.color || "").trim();
    if (/^#[a-f\d]{6}$/i.test(raw)) return raw;
    const fallbacks = { 1: "#d99b70", 2: "#94d6b0", 3: "#e2b86d", 4: "#eb9e96", 5: "#9cc4f2", 6: "#c0aeec" };
    return fallbacks[Number(activeProfile?.color || 1)] || "#d99b70";
  });

  onMount(() => {
    const offMusic = subscribeMusic((state) => { playing = !!state?.playing && !state.paused; });
    return () => { offMusic(); };
  });

  $effect(() => {
    document.body.classList.toggle("hearth-lit", $activity.ambient?.active === "fireplace");
  });

  $effect(() => {
    const route = navigation;
    galleryNavOpen = false;
    if (active && route && view) {
      view.classList.remove("enter");
      void view.offsetWidth;
      view.classList.add("enter");
    }
  });

  function toggleGalleryNav() {
    cmdOpen = false;
    galleryNavOpen = !galleryNavOpen;
  }

  function closeGalleryNav() {
    galleryNavOpen = false;
  }

  function openSearch() {
    galleryNavOpen = false;
    cmdOpen = true;
  }

  function handleWindowKey(event) {
    if (active && (event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
      event.preventDefault();
      galleryNavOpen = false;
      cmdOpen = !cmdOpen;
      return;
    }
    if (event.key === "Escape") {
      if (cmdOpen) cmdOpen = false;
      else if (galleryNavOpen) galleryNavOpen = false;
    }
  }
</script>

<svelte:window onkeydown={handleWindowKey} />

<Gate {access} {login} {retry} />

<div
  id="app"
  class="app orbital-shell"
  class:hidden={!active}
  class:has-live={liveItems.length > 0 && page !== "home"}
  class:gallery-open={galleryNavOpen}
  class:is-home={page === "home"}
>
  <!-- Постоянная точка навигации в левом верхнем углу (единая для десктопа и мобильных) -->
  <button
    type="button"
    class="jarvis-anchor"
    class:open={galleryNavOpen}
    aria-expanded={galleryNavOpen}
    aria-controls="gallery-nav"
    aria-label={galleryNavOpen ? "Закрыть меню разделов" : "Открыть меню разделов"}
    title={orb.text || "Меню разделов"}
    onclick={toggleGalleryNav}
  >
    <span
      class="jarvis-anchor-dot"
      class:live={isTalking}
      id="orb"
      data-s={orb.state}
      style:--anchor-led={activeLedColor}
    ></span>
    <span class="jarvis-anchor-name">Jarvis</span>
    {#if pageLabel && !galleryNavOpen}
      <span class="jarvis-anchor-crumb">· {pageLabel}</span>
    {/if}
  </button>

  <!-- Полноэкранное галерейное меню разделов -->
  {#if galleryNavOpen}
    <!-- svelte-ignore a11y_click_events_have_key_events a11y_no_noninteractive_element_interactions -->
    <nav id="gallery-nav" class="gallery-nav" aria-label="Разделы" onclick={closeGalleryNav}>
      <div class="gal-links">
        {#each navItems as item, i (item.href)}
          <a
            href={item.href}
            class="gal-link"
            class:on={item.active}
            style:--gal-delay={`${20 + i * 35}ms`}
            onclick={(e) => { e.stopPropagation(); galleryNavOpen = false; }}
          >
            <span>{item.label}</span>
            <span class="gal-num">{item.num}</span>
            {#if item.dot}
              <span class="gal-live-dot" aria-hidden="true"></span>
            {/if}
          </a>
        {/each}
      </div>

      <!-- svelte-ignore a11y_click_events_have_key_events a11y_no_static_element_interactions -->
      <div class="gal-footer" onclick={(e) => e.stopPropagation()}>
        <button type="button" class="gal-foot-btn" onclick={toggleThemeMode}>
          {@html icon($themeState.mode === "dark" ? "sun" : "moon")}
          <span>{$themeState.mode === "dark" ? "Светлая тема" : "Тёмная тема"}</span>
        </button>

        <div class="gal-accents" role="group" aria-label="Оттенок">
          {#each ACCENTS as acc (acc.id)}
            <button
              type="button"
              class={"side-acc-dot ac-" + acc.id}
              class:on={$themeState.accent === acc.id}
              title={acc.label}
              aria-label={acc.label}
              aria-pressed={$themeState.accent === acc.id}
              onclick={() => setAccent(acc.id)}
            ></button>
          {/each}
        </div>

        <button type="button" class="gal-foot-btn" onclick={openSearch}>
          {@html icon("search")}
          <span>Поиск</span>
          <kbd class="gal-kbd">⌘K</kbd>
        </button>

        <span class="gal-foot-sep" aria-hidden="true">·</span>
        <span class="gal-foot-meta mono">v{sidebar?.version ?? "…"}</span>

        <button type="button" class="gal-foot-btn" id="logout" onclick={logout}>
          {@html icon("logOut")}
          <span>Выйти</span>
        </button>

        <span class="gal-foot-hint">Esc — закрыть</span>
      </div>
    </nav>
  {/if}

  <div class="stage-column">
    <main id="view" class="view stage-surface thin-scroll" use:observePills bind:this={view}>{@render children?.()}</main>

    {#if active && page !== "player" && page !== "home" && !isAssistantsPage}
      <SpeakerDock {orb} {liveItems} autoHide={true} activeProfileName={activeProfile?.name || "Jarvis"} />
    {/if}
  </div>

  {#if liveItems.length && page !== "home" && !isAssistantsPage}
    {@const topItem = liveItems[0]}
    <div class="live-mbar" aria-label="Активный режим">
      <span class="live-dot"></span>
      <a class="live-link" href={topItem.href}>
        <b>{topItem.title}</b>
        {#if topItem.subtitle}<small>{topItem.subtitle}</small>{/if}
      </a>
      <div class="live-acts">
        {#if topItem.canNext}
          <button type="button" class="ib" aria-label={topItem.nextLabel || "Далее"} onclick={() => void runActivityNext(topItem)}>{@html icon("skip")}</button>
        {/if}
        <button type="button" class="ib danger" aria-label="Остановить" onclick={() => void stopActivityItem(topItem)}>{@html icon("stop", "solid")}</button>
      </div>
    </div>
  {/if}
</div>

{#if active}
  <CommandPalette open={cmdOpen} onclose={() => { cmdOpen = false; }} {profiles} {activeProfileId} />
{/if}
<div id="toast" class="toast" role="status"></div>
