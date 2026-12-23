<script>
  import { api, icon, toast } from "#helpers/core.js";
  import { activity, refreshActivity } from "#state/activity.js";

  const PARTY_STORAGE = "jarvis.partyPlayers";
  const melodyThemes = ["Аниме-опенинги", "Хиты 2000-х", "Рок", "Игры", "Саундтреки кино", "Ретро 80–90-х"];
  const melodyRoundsList = [3, 5, 8];
  const melodySnippetList = [5, 8, 12, 15];

  const rpgPresets = ["Тёмное фэнтези", "Киберпанк 2099", "Космоопера", "Выживание в бункере", "Мистика Японии"];
  const quizPresets = ["Обо всём", "Аниме и манга", "Кино и сериалы", "Игры", "Наука и космос", "История"];
  const detectivePresets = ["Особняк 1940-х", "Поезд в метель", "Неоновый Токио", "Космическая станция"];

  const customTemplates = [
    {
      title: "Данетки",
      rules: "Загадай короткую загадочную ситуацию (данетку). Игрок задаёт вопросы, на которые ты отвечаешь только «да», «нет» или «не важно», пока он не разгадает всю историю.",
    },
    {
      title: "Акинатор наоборот",
      rules: "Игрок загадывает персонажа из аниме, кино или игр, а ты задаёшь по одному наводящему вопросу (да/нет) и пытаешься угадать за 10 вопросов.",
    },
    {
      title: "Суд присяжных",
      rules: "Придумай абсурдное и смешное дело (например, кот украл сосиску и нанял адвоката). Игрок — судья или адвокат, ты ведёшь процесс, опрашиваешь свидетелей и реагируешь на его аргументы.",
    },
    {
      title: "Интервью с пришельцем",
      rules: "Ты пришелец с далёкой планеты, который впервые прилетел на Землю и ничего не понимает в обычных человеческих вещах. Игрок пытается объяснить тебе, как устроен мир.",
    },
  ];

  const GAME_CARDS = [
    { id: "melody", title: "Угадай мелодию", short: "Мелодия", hint: "Отрывки · счёт", ic: "music", hasParams: true },
    { id: "rpg", title: "RPG-квест", short: "RPG", hint: "Любой сеттинг", ic: "shield", hasParams: false },
    { id: "quiz", title: "Викторина", short: "Викторина", hint: "Вопросы по теме", ic: "sparkles", hasParams: false },
    { id: "detective", title: "Нуар-детектив", short: "Детектив", hint: "Улики и допрос", ic: "eye", hasParams: false },
    { id: "custom", title: "Своя игра", short: "Своя", hint: "Конструктор + ИИ", ic: "wand", hasParams: false },
    { id: "party", title: "Мафия / Бункер", short: "Мафия", hint: "Компания 3+", ic: "users", hasParams: true },
  ];

  function loadPlayers() {
    try {
      const raw = JSON.parse(localStorage.getItem(PARTY_STORAGE) || "null");
      if (Array.isArray(raw) && raw.length >= 3) return raw;
    } catch { /* ignore */ }
    return [
      { name: "Игрок 1", chat_id: "" },
      { name: "Игрок 2", chat_id: "" },
      { name: "Игрок 3", chat_id: "" },
      { name: "Игрок 4", chat_id: "" },
    ];
  }

  let selectedGame = $state("melody");
  let wingOpen = $state(false);
  let melodyTheme = $state("Аниме-опенинги");
  let melodyRounds = $state(5);
  let melodySnippet = $state(8);
  let melodyFromStart = $state(false);
  let rpgTopic = $state("Тёмное фэнтези");
  let quizTopic = $state("Обо всём");
  let detectiveTheme = $state("");
  let customTitle = $state("");
  let customRules = $state("");
  let partyGame = $state("mafia");
  let partyDiscussion = $state(60);
  let partyPlayers = $state(loadPlayers());
  let revealedRoles = $state({});
  let busy = $state(false);
  let ideaBusy = $state(false);

  function savePlayers(list = partyPlayers) {
    try {
      localStorage.setItem(PARTY_STORAGE, JSON.stringify(list));
    } catch { /* ignore */ }
  }

  let games = $derived($activity.games || { active_game: "", melody: {}, detective: {}, party: {} });
  let mode = $derived($activity.modes?.mode || "normal");
  let modeTopic = $derived($activity.modes?.topic || "");
  let current = $derived(GAME_CARDS.find((c) => c.id === selectedGame) || GAME_CARDS[0]);
  let currentLive = $derived(isLive(selectedGame));

  function isLive(id) {
    if (id === "rpg") return mode === "rpg";
    if (id === "quiz") return mode === "quiz";
    if (id === "custom") return mode === "custom";
    return games.active_game === id;
  }

  function selectGame(id) {
    selectedGame = id;
    wingOpen = false;
  }

  function handleWindowKeydown(event) {
    if (event.key === "Escape" && wingOpen) {
      wingOpen = false;
    }
  }

  async function generateIdea(kind) {
    if (ideaBusy || busy) return;
    ideaBusy = true;
    try {
      const res = await api("POST", "/api/games/idea", { kind });
      if (kind === "melody" && res.theme) melodyTheme = res.theme;
      else if (kind === "rpg" && res.theme) rpgTopic = res.theme;
      else if (kind === "quiz" && res.theme) quizTopic = res.theme;
      else if (kind === "detective" && res.theme) detectiveTheme = res.theme;
      else if (kind === "custom") {
        if (res.title) customTitle = res.title;
        if (res.rules) customRules = res.rules;
      }
      toast("Идея придумана");
    } catch (error) {
      toast(error.message, true);
    } finally {
      ideaBusy = false;
    }
  }

  async function startMelody(theme = melodyTheme) {
    if (busy) return;
    busy = true;
    try {
      await api("POST", "/api/games/melody", {
        theme,
        rounds: melodyRounds,
        snippet_s: melodySnippet,
        from_start: melodyFromStart,
      });
      await refreshActivity();
      toast("Угадай мелодию запущена");
    } catch (error) {
      toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  async function skipMelody() {
    if (busy) return;
    busy = true;
    try {
      await api("POST", "/api/games/melody/skip", {});
      await refreshActivity();
      toast("Трек пропущен");
    } catch (error) {
      toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  async function startMode(target, payload = {}) {
    if (busy) return;
    busy = true;
    try {
      await api("POST", "/api/modes", { mode: target, ...payload });
      await refreshActivity();
      toast(target === "off" ? "Режим выключен" : "Игра запущена на колонке");
    } catch (error) {
      toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  async function startDetective(event) {
    event?.preventDefault();
    if (busy) return;
    busy = true;
    try {
      await api("POST", "/api/games/detective", { theme: detectiveTheme.trim() });
      await refreshActivity();
      toast("Нуарный детектив начат");
    } catch (error) {
      toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  async function startCustomGame(event) {
    event?.preventDefault();
    if (busy) return;
    const prompt = customRules.trim();
    if (!prompt) return toast("Опишите правила или сгенерируйте идею", true);
    await startMode("custom", { title: customTitle.trim() || "Своя игра", prompt });
  }

  async function startParty(event) {
    event?.preventDefault();
    if (busy) return;
    const players = partyPlayers.map((p) => ({ name: p.name.trim(), chat_id: p.chat_id.trim() })).filter((p) => p.name);
    if (players.length < 3) return toast("Нужно минимум 3 игрока", true);
    busy = true;
    try {
      revealedRoles = {};
      await api("POST", "/api/games/party/start", { game: partyGame, discussion_s: partyDiscussion, players });
      wingOpen = false;
      await refreshActivity();
      toast("Роли розданы");
    } catch (error) {
      toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  async function nextPartyPhase() {
    if (busy) return;
    busy = true;
    try {
      const res = await api("POST", "/api/games/party/next", {});
      await refreshActivity();
      toast(res.message || "Следующая фаза");
    } catch (error) {
      toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  async function stopGames() {
    if (busy) return;
    busy = true;
    try {
      await api("POST", "/api/games/stop", {});
      await api("POST", "/api/modes", { mode: "off" }).catch(() => {});
      await refreshActivity();
      toast("Игра остановлена");
    } catch (error) {
      toast(error.message || "Не удалось остановить игру", true);
    } finally {
      busy = false;
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<section class="orbital-air-stage" aria-label="Игровая орбита">
  <div class="orbital-air-ring" aria-hidden="true"></div>

  <!-- Top Bar -->
  <div class="book-stage-top-bar">
    <div class="orbital-air-status">
      {#if currentLive}
        <span class="studio-onair" aria-live="polite">
          <span class="studio-eq live" aria-hidden="true"><i></i><i></i><i></i></span>
          <span>Идёт игра</span>
        </span>
      {:else}
        <span class="meta">Игровая орбита</span>
      {/if}
    </div>

    <div class="book-stage-controls">
      {#if current.hasParams}
        <button
          type="button"
          class="orbital-archive-trigger"
          class:on={wingOpen}
          aria-expanded={wingOpen}
          onclick={() => { wingOpen = !wingOpen; }}
        >
          {@html icon("tune")}
          <span>{selectedGame === "party" ? "Игроки" : "Параметры"}</span>
          {#if selectedGame === "party"}
            <span class="studio-count">{partyPlayers.length}</span>
          {/if}
        </button>
      {/if}
    </div>
  </div>

  <!-- Center Emblem & Live HUD -->
  <div class="orbital-air-center">
    <div class="game-orb" class:live={currentLive} aria-hidden="true">
      {@html icon(current.ic)}
    </div>

    <div class="game-hero-meta">
      <h2>{current.title}</h2>
      <small>{current.hint}</small>
    </div>

    {#if selectedGame === "melody" && games.active_game === "melody"}
      <div class="game-live-hud">
        <div class="game-live-row">
          <div class="game-live-stats">
            <b>{games.melody.theme}</b>
            <small>Раунд {games.melody.round}/{games.melody.total} · Счёт {games.melody.score}</small>
          </div>
          <div class="game-live-acts">
            <button type="button" class="btn sm ghost" disabled={busy} onclick={skipMelody}>{@html icon("skip")} Пропустить</button>
            <button type="button" class="ib danger" onclick={stopGames} aria-label="Завершить">{@html icon("stop", "solid")}</button>
          </div>
        </div>
      </div>
    {:else if selectedGame === "detective" && games.active_game === "detective"}
      <div class="game-live-hud">
        <div class="game-live-row">
          <div class="game-live-stats">
            <b>{games.detective.title}</b>
            <small>Улик открыто: {games.detective.clues_shown}/{games.detective.clues_total}</small>
          </div>
          <button type="button" class="ib danger" onclick={stopGames} aria-label="Завершить">{@html icon("stop", "solid")}</button>
        </div>
        {#if games.detective.suspects?.length}
          <div class="suspect-pills">
            {#each games.detective.suspects as s (s.name)}
              <span class="suspect-pill">{s.name} · {s.role}</span>
            {/each}
          </div>
        {/if}
      </div>
    {:else if selectedGame === "party" && games.active_game === "party"}
      <div class="game-live-hud">
        <div class="game-live-row">
          <div class="game-live-stats">
            <b>{games.party.game === "bunker" ? "Бункер" : "Мафия"} · Раунд {games.party.round}</b>
            <small>Фаза: {games.party.phase}</small>
          </div>
          <div class="game-live-acts">
            <button type="button" class="btn sm primary" disabled={busy} onclick={nextPartyPhase}>{@html icon("skip")} Дальше</button>
            <button type="button" class="ib danger" onclick={stopGames} aria-label="Завершить">{@html icon("stop", "solid")}</button>
          </div>
        </div>
        {#if games.party.game === "bunker" && games.party.scenario}
          <div class="bunker-banner"><b>Катастрофа:</b> {games.party.scenario}</div>
        {/if}
      </div>
      {#if games.party.roles?.length}
        <div class="game-party-roles">
          {#each games.party.roles as r (r.name)}
            <button
              type="button"
              class="game-role-chip"
              class:open={Boolean(revealedRoles[r.name])}
              onclick={() => { revealedRoles = { ...revealedRoles, [r.name]: !revealedRoles[r.name] }; }}
            >
              <b>{r.name}</b>
              {#if r.dm_sent}
                <small>В Telegram</small>
              {:else if revealedRoles[r.name]}
                <small>{r.role}</small>
                {#if r.detail}<span class="game-role-detail">{r.detail}</span>{/if}
              {:else}
                <small>Открыть карту</small>
              {/if}
            </button>
          {/each}
        </div>
      {/if}
    {:else if currentLive}
      <div class="game-live-hud">
        <div class="game-live-row">
          <div class="game-live-stats">
            <b>{modeTopic || current.title}</b>
            <small>Игра запущена — говорите с колонкой</small>
          </div>
          <button type="button" class="btn sm ghost danger" onclick={stopGames}>{@html icon("stop", "solid")} Завершить</button>
        </div>
      </div>
    {/if}

    <!-- Preset Sparks -->
    {#if selectedGame === "melody"}
      <div class="studio-sparks game-center-sparks">
        {#each melodyThemes as theme (theme)}
          <button type="button" class="studio-spark" class:game-spark-on={melodyTheme === theme} disabled={busy} onclick={() => { melodyTheme = theme; }}>{theme}</button>
        {/each}
      </div>
    {:else if selectedGame === "rpg"}
      <div class="studio-sparks game-center-sparks">
        {#each rpgPresets as preset (preset)}
          <button type="button" class="studio-spark" class:game-spark-on={rpgTopic === preset} disabled={busy} onclick={() => { rpgTopic = preset; }}>{preset}</button>
        {/each}
      </div>
    {:else if selectedGame === "quiz"}
      <div class="studio-sparks game-center-sparks">
        {#each quizPresets as preset (preset)}
          <button type="button" class="studio-spark" class:game-spark-on={quizTopic === preset} disabled={busy} onclick={() => { quizTopic = preset; }}>{preset}</button>
        {/each}
      </div>
    {:else if selectedGame === "detective"}
      <div class="studio-sparks game-center-sparks">
        {#each detectivePresets as preset (preset)}
          <button type="button" class="studio-spark" class:game-spark-on={detectiveTheme === preset} disabled={busy} onclick={() => { detectiveTheme = preset; }}>{preset}</button>
        {/each}
      </div>
    {:else if selectedGame === "custom"}
      <div class="studio-sparks game-center-sparks">
        {#each customTemplates as tpl (tpl.title)}
          <button type="button" class="studio-spark" class:game-spark-on={customTitle === tpl.title} disabled={busy} onclick={() => { customTitle = tpl.title; customRules = tpl.rules; }}>{tpl.title}</button>
        {/each}
      </div>
    {/if}
  </div>

  <!-- Bottom Floating Launch Capsule + 6-Game Roster Strip -->
  <div class="orbital-composer-wrap">
    {#if selectedGame === "melody"}
      <form class="orbital-composer-capsule" onsubmit={(e) => { e.preventDefault(); startMelody(melodyTheme); }}>
        <div class="game-launch-row">
          <input class="game-launch-input" type="text" maxlength="100" placeholder="Любая тема…" bind:value={melodyTheme} disabled={busy}>
          <button type="button" class="btn sm ghost" disabled={busy || ideaBusy} onclick={() => generateIdea("melody")}>
            {@html icon("sparkles")} {ideaBusy ? "…" : "Идея"}
          </button>
          <button type="submit" class="btn primary" disabled={busy}>{@html icon("play", "solid")} Старт</button>
        </div>
      </form>
    {:else if selectedGame === "rpg"}
      <form class="orbital-composer-capsule" onsubmit={(e) => { e.preventDefault(); startMode("rpg", { topic: rpgTopic.trim() }); }}>
        <div class="game-launch-row">
          <input class="game-launch-input" type="text" maxlength="120" placeholder="Свой сеттинг (напр.: нуарный Токио 2080)…" bind:value={rpgTopic} disabled={busy}>
          <button type="button" class="btn sm ghost" disabled={busy || ideaBusy} onclick={() => generateIdea("rpg")}>
            {@html icon("sparkles")} {ideaBusy ? "…" : "Идея"}
          </button>
          <button type="submit" class="btn primary" disabled={busy}>{@html icon("play", "solid")} Старт</button>
        </div>
      </form>
    {:else if selectedGame === "quiz"}
      <form class="orbital-composer-capsule" onsubmit={(e) => { e.preventDefault(); startMode("quiz", { topic: quizTopic.trim() === "Обо всём" ? "" : quizTopic.trim() }); }}>
        <div class="game-launch-row">
          <input class="game-launch-input" type="text" maxlength="120" placeholder="Любая тема викторины…" bind:value={quizTopic} disabled={busy}>
          <button type="button" class="btn sm ghost" disabled={busy || ideaBusy} onclick={() => generateIdea("quiz")}>
            {@html icon("sparkles")} {ideaBusy ? "…" : "Идея"}
          </button>
          <button type="submit" class="btn primary" disabled={busy}>{@html icon("play", "solid")} Старт</button>
        </div>
      </form>
    {:else if selectedGame === "detective"}
      <form class="orbital-composer-capsule" onsubmit={startDetective}>
        <div class="game-launch-row">
          <input class="game-launch-input" type="text" maxlength="120" placeholder="Сеттинг дела (напр.: особняк 1940-х)…" bind:value={detectiveTheme} disabled={busy}>
          <button type="button" class="btn sm ghost" disabled={busy || ideaBusy} onclick={() => generateIdea("detective")}>
            {@html icon("sparkles")} {ideaBusy ? "…" : "Идея"}
          </button>
          <button type="submit" class="btn primary" disabled={busy}>{@html icon("play", "solid")} Новое дело</button>
        </div>
      </form>
    {:else if selectedGame === "custom"}
      <form class="orbital-composer-capsule" onsubmit={startCustomGame}>
        <textarea class="orbital-composer-input" rows="2" maxlength="1000" placeholder="Правила, роль ассистента и сеттинг…" bind:value={customRules} disabled={busy}></textarea>
        <div class="orbital-composer-bar">
          <input class="game-launch-input" type="text" maxlength="80" placeholder="Название игры…" bind:value={customTitle} disabled={busy}>
          <div class="orbital-composer-cta">
            <button type="button" class="btn sm ghost" disabled={busy || ideaBusy} onclick={() => generateIdea("custom")}>
              {@html icon("sparkles")} {ideaBusy ? "…" : "Идея"}
            </button>
            <button type="submit" class="btn primary" disabled={busy || !customRules.trim()}>
              {@html icon("play", "solid")} Старт
            </button>
          </div>
        </div>
      </form>
    {:else}
      <div class="orbital-composer-capsule">
        <div class="orbital-composer-bar">
          <div class="seg sm" role="group" aria-label="Игра">
            <button type="button" class:on={partyGame === "mafia"} onclick={() => { partyGame = "mafia"; }}>Мафия</button>
            <button type="button" class:on={partyGame === "bunker"} onclick={() => { partyGame = "bunker"; }}>Бункер</button>
          </div>
          <div class="orbital-composer-cta">
            <button type="button" class="btn sm ghost" onclick={() => { wingOpen = true; }}>
              {@html icon("users")} Игроки ({partyPlayers.length})
            </button>
            <button type="button" class="btn primary" disabled={busy} onclick={startParty}>
              {@html icon("play", "solid")} Раздать роли
            </button>
          </div>
        </div>
      </div>
    {/if}

    <div class="game-roster-strip" role="tablist" aria-label="Выбор игры">
      {#each GAME_CARDS as card (card.id)}
        <button
          type="button"
          role="tab"
          aria-selected={selectedGame === card.id}
          class="game-roster-pill"
          class:on={selectedGame === card.id}
          onclick={() => selectGame(card.id)}
        >
          {@html icon(card.ic)}
          <span>{card.short}</span>
          {#if isLive(card.id)}<span class="sdot" aria-hidden="true"></span>{/if}
        </button>
      {/each}
    </div>
  </div>

  <!-- Slide-Out Frosted Wing (Melody Params / Party Roster) -->
  {#if wingOpen && current.hasParams}
    <button type="button" class="orbital-archive-scrim" aria-label="Закрыть параметры" onclick={() => { wingOpen = false; }}></button>
  {/if}

  <aside class="orbital-archive-wing" class:open={wingOpen && current.hasParams} aria-label="Параметры игры" aria-hidden={!(wingOpen && current.hasParams)}>
    <div class="orbital-archive-head">
      <h2>{@html icon("tune")} {selectedGame === "party" ? "Состав игроков" : "Параметры · Мелодия"}</h2>
      <button type="button" class="ib" title="Закрыть" aria-label="Закрыть" onclick={() => { wingOpen = false; }}>
        {@html icon("x")}
      </button>
    </div>

    <div class="orbital-archive-body">
      {#if selectedGame === "melody"}
        <div class="game-wing-stack">
          <div class="f">
            <span class="lbl">Раундов</span>
            <div class="seg" role="group" aria-label="Количество раундов">
              {#each melodyRoundsList as n (n)}
                <button type="button" class:on={melodyRounds === n} disabled={busy} onclick={() => { melodyRounds = n; }}>{n}</button>
              {/each}
            </div>
          </div>

          <div class="f">
            <span class="lbl">Длина отрывка</span>
            <div class="seg" role="group" aria-label="Длина отрывка">
              {#each melodySnippetList as s (s)}
                <button type="button" class:on={melodySnippet === s} disabled={busy} onclick={() => { melodySnippet = s; }}>{s} с</button>
              {/each}
            </div>
          </div>

          <div class="f">
            <span class="lbl">Откуда включать</span>
            <div class="seg" role="group" aria-label="Позиция старта трека">
              <button type="button" class:on={!melodyFromStart} disabled={busy} onclick={() => { melodyFromStart = false; }}>С середины</button>
              <button type="button" class:on={melodyFromStart} disabled={busy} onclick={() => { melodyFromStart = true; }}>С начала</button>
            </div>
          </div>
        </div>
      {:else if selectedGame === "party"}
        <form class="game-wing-stack" onsubmit={startParty}>
          <div class="f">
            <span class="lbl">Таймер обсуждения</span>
            <div class="seg sm" role="group" aria-label="Таймер обсуждения">
              {#each [60, 90, 120] as sec (sec)}
                <button type="button" class:on={partyDiscussion === sec} onclick={() => { partyDiscussion = sec; }}>{sec}с</button>
              {/each}
            </div>
          </div>

          <div class="studio-stack">
            {#each partyPlayers as pl, idx (idx)}
              <div class="game-player-row">
                <input type="text" maxlength="24" placeholder="Имя" bind:value={pl.name} oninput={() => savePlayers()}>
                <input type="text" maxlength="24" placeholder="TG ID (необяз.)" bind:value={pl.chat_id} oninput={() => savePlayers()}>
                {#if partyPlayers.length > 3}
                  <button type="button" class="ib danger" aria-label="Удалить игрока" onclick={() => { partyPlayers = partyPlayers.filter((_, i) => i !== idx); savePlayers(); }}>
                    {@html icon("x")}
                  </button>
                {/if}
              </div>
            {/each}
          </div>

          <button type="button" class="btn sm ghost" onclick={() => { partyPlayers = [...partyPlayers, { name: `Игрок ${partyPlayers.length + 1}`, chat_id: "" }]; savePlayers(); }}>
            {@html icon("plus")} Добавить игрока
          </button>

          <button type="submit" class="btn primary" disabled={busy}>
            {@html icon("play", "solid")} Раздать роли
          </button>
        </form>
      {/if}
    </div>
  </aside>
</section>
