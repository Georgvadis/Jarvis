<script>
  import { onMount } from "svelte";
  import { api, icon, toast, upload } from "#helpers/core.js";
  import { activity, refreshActivity } from "#state/activity.js";

  const controller = new AbortController();
  const { signal } = controller;

  let books = $state([]);
  let loading = $state(true);
  let busy = $state(false);
  let dragOver = $state(false);
  let selectedBookId = $state("");
  let wingOpen = $state(false);
  let wingTab = $state("shelf"); // "shelf" | "toc" | "add"
  let bookUrl = $state("");
  let bookUrlTitle = $state("");
  let multiVoice = $state(false);
  let confirmId = $state("");
  let recapText = $state("");
  let tocBookId = $state("");
  let tocData = $state(null);
  let tocLoading = $state(false);

  let reader = $derived($activity.reader || {});
  let bookSleepS = $derived(Number(reader.sleep_s || 0));
  let focusedBook = $derived.by(() => {
    if (selectedBookId) {
      const picked = books.find((b) => b.id === selectedBookId);
      if (picked) return picked;
    }
    if (reader.running) {
      const live = books.find((b) => b.id === reader.book_id);
      if (live) return live;
    }
    return books[0] || null;
  });
  let isFocusedLive = $derived(Boolean(reader.running && focusedBook && reader.book_id === focusedBook.id));

  function coverTone(book) {
    const id = String(book?.id || book?.title || "");
    let hash = 0;
    for (let i = 0; i < id.length; i++) hash = (hash + id.charCodeAt(i)) % 4;
    return `cover-t${hash}`;
  }

  function coverMonogram(title) {
    return ((title || "К").trim()[0] || "К").toUpperCase();
  }

  function handleWindowKeydown(event) {
    if (event.key === "Escape" && wingOpen) {
      wingOpen = false;
    }
  }

  async function loadBooks() {
    loading = true;
    try {
      const res = await api("GET", "/api/books", undefined, { signal });
      if (!signal.aborted && Array.isArray(res?.books)) books = res.books;
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      if (!signal.aborted) loading = false;
    }
  }

  onMount(() => {
    void loadBooks();
    return () => controller.abort();
  });

  async function uploadFile(file) {
    if (!file || busy) return;
    busy = true;
    try {
      const qs = new URLSearchParams({ filename: file.name || "book.txt" }).toString();
      const res = await upload("POST", "/api/books/upload?" + qs, file, { signal });
      await loadBooks();
      if (res?.book?.id) selectedBookId = res.book.id;
      wingTab = "shelf";
      wingOpen = false;
      toast("Книга добавлена");
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  function onDrop(event) {
    event.preventDefault();
    dragOver = false;
    const f = event.dataTransfer?.files?.[0];
    if (f) void uploadFile(f);
  }

  async function submitBookUrl(event) {
    event.preventDefault();
    if (!bookUrl.trim() || busy) return;
    busy = true;
    try {
      const res = await api("POST", "/api/books/url", { url: bookUrl.trim(), title: bookUrlTitle.trim() }, { signal });
      bookUrl = "";
      bookUrlTitle = "";
      await loadBooks();
      if (res?.book?.id) selectedBookId = res.book.id;
      wingTab = "shelf";
      wingOpen = false;
      toast("Глава добавлена");
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  async function playBook(id) {
    if (busy || !id) return;
    busy = true;
    selectedBookId = id;
    try {
      await api("POST", "/api/books/play", { book_id: id, multi_voice: multiVoice }, { signal });
      await refreshActivity();
      toast("Читаю с закладки");
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  async function pauseBook() {
    try {
      await api("POST", "/api/books/stop", {}, { signal });
      await refreshActivity();
      toast("Книга на паузе");
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    }
  }

  async function navBook(delta) {
    try {
      const res = await api("POST", "/api/books/nav", { delta }, { signal });
      await Promise.all([refreshActivity(), loadBooks()]);
      toast(res.message || "Глава переключена");
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    }
  }

  async function recapBook() {
    if (busy) return;
    busy = true;
    try {
      const res = await api("POST", "/api/books/recap", {}, { signal });
      recapText = res.text || "";
      toast("Пересказ озвучен");
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  async function deleteBook(id) {
    confirmId = "";
    try {
      await api("DELETE", "/api/books/" + encodeURIComponent(id), undefined, { signal });
      books = books.filter((b) => b.id !== id);
      if (selectedBookId === id) selectedBookId = "";
      if (tocBookId === id) {
        tocBookId = "";
        tocData = null;
      }
      await refreshActivity();
      toast("Книга удалена");
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    }
  }

  async function ensureToc(id) {
    if (!id) return;
    if (tocBookId === id && tocData?.chapters?.length) return;
    tocLoading = true;
    try {
      const res = await api("GET", `/api/books/${encodeURIComponent(id)}/chapters`, undefined, { signal });
      if (!signal.aborted) {
        tocBookId = id;
        tocData = res;
      }
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      if (!signal.aborted) tocLoading = false;
    }
  }

  function openWing(tab) {
    wingTab = tab;
    wingOpen = true;
    if (tab === "toc" && focusedBook) {
      void ensureToc(focusedBook.id);
    }
  }

  async function jumpToChapter(bookId, chapter) {
    if (busy) return;
    busy = true;
    try {
      const res = await api("POST", "/api/books/jump", { book_id: bookId, chapter }, { signal });
      await Promise.all([refreshActivity(), loadBooks()]);
      wingOpen = false;
      toast(res.message || `Глава ${chapter + 1}`);
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  async function setBookSleep(mins) {
    if (busy) return;
    busy = true;
    try {
      await api("POST", "/api/books/sleep", { minutes: mins }, { signal });
      await refreshActivity();
      toast(mins ? `Таймер сна книги: ${mins} мин` : "Таймер сна книги отменён");
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  async function saveBookQuote() {
    if (busy) return;
    busy = true;
    try {
      const res = await api("POST", "/api/books/quote", {}, { signal });
      toast(res.message || "Цитата сохранена");
    } catch (error) {
      if (!signal.aborted) toast(error.message, true);
    } finally {
      busy = false;
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<section class="orbital-air-stage" aria-label="Читальный зал">
  <div class="orbital-air-ring" aria-hidden="true"></div>

  <!-- Top Bar -->
  <div class="book-stage-top-bar">
    <div class="orbital-air-status">
      {#if reader.running}
        <span class="studio-onair" aria-live="polite">
          <span class="studio-eq live" aria-hidden="true"><i></i><i></i><i></i></span>
          <span>Читаю сейчас</span>
        </span>
      {:else}
        <span class="meta">Читальный зал</span>
      {/if}
    </div>

    <div class="book-stage-controls">
      <label class="studio-sw-label">
        <span class="sw">
          <input type="checkbox" bind:checked={multiVoice}>
          <span class="tr"></span>
        </span>
        <span>Многоголосие</span>
      </label>

      <button
        type="button"
        class="orbital-archive-trigger"
        class:on={wingOpen}
        aria-expanded={wingOpen}
        onclick={() => { if (wingOpen) wingOpen = false; else openWing("shelf"); }}
      >
        {@html icon("book")}
        <span>Полка</span>
        <span class="studio-count">{books.length}</span>
      </button>
    </div>
  </div>

  <!-- Center 3D Book Stage -->
  <div class="orbital-air-center">
    {#if loading}
      <div class="studio-archive-empty">
        <span class="spin" aria-hidden="true"></span>
        <small>Загружаю библиотеку…</small>
      </div>
    {:else if !focusedBook}
      <div class="book-empty-stage">
        <label
          class="dropzone"
          class:over={dragOver}
          ondragover={(e) => { e.preventDefault(); dragOver = true; }}
          ondragleave={() => { dragOver = false; }}
          ondrop={onDrop}
        >
          {@html icon("upload")}
          <b>Перетащите EPUB, FB2, ZIP, PDF или TXT</b>
          <small>Закладка и прогресс по главам сохраняются автоматически</small>
          <input type="file" accept=".epub,.fb2,.zip,.txt,.md,.pdf" hidden onchange={(e) => { const f = e.currentTarget.files?.[0]; e.currentTarget.value = ""; if (f) void uploadFile(f); }}>
        </label>
        <div class="book-action-row">
          <button type="button" class="btn sm ghost" onclick={() => openWing("add")}>
            {@html icon("link")} Добавить по ссылке
          </button>
        </div>
      </div>
    {:else}
      <div class="book-center-row">
        <button
          type="button"
          class="book-step-btn"
          title="Предыдущая глава"
          aria-label="Предыдущая глава"
          disabled={busy || !reader.running}
          onclick={() => navBook(-1)}
        >
          {@html icon("prev")}
        </button>

        <div class={`book-plaque ${coverTone(focusedBook)}`} class:reading={isFocusedLive}>
          <span class="book-plaque-kicker">{focusedBook.chapter + 1}/{focusedBook.chapters_count}</span>
          <span class="book-plaque-monogram" aria-hidden="true">{coverMonogram(focusedBook.title)}</span>
          <div class="book-plaque-foot">
            <span class="book-plaque-title">{focusedBook.title}</span>
            <span class="book-plaque-pct">{focusedBook.progress_pct}%</span>
          </div>
        </div>

        <button
          type="button"
          class="book-step-btn"
          title="Следующая глава"
          aria-label="Следующая глава"
          disabled={busy || !reader.running}
          onclick={() => navBook(1)}
        >
          {@html icon("skip")}
        </button>
      </div>

      <div class="book-center-meta">
        <h2>{isFocusedLive ? reader.title : focusedBook.title}</h2>
        <small>
          {#if isFocusedLive}
            {reader.chapter_title || `Глава ${(reader.chapter || 0) + 1}`}
            {#if bookSleepS > 0} · сон через {Math.ceil(bookSleepS / 60)}м{/if}
          {:else}
            Глава {focusedBook.chapter + 1} из {focusedBook.chapters_count} · {focusedBook.progress_pct}%
          {/if}
        </small>
      </div>

      <div class="book-action-row">
        {#if isFocusedLive}
          <button type="button" class="btn primary" disabled={busy} onclick={pauseBook}>
            {@html icon("pause", "solid")} Пауза
          </button>
        {:else}
          <button type="button" class="btn primary" disabled={busy} onclick={() => playBook(focusedBook.id)}>
            {@html icon("play", "solid")} Слушать с закладки
          </button>
        {/if}

        <button type="button" class="btn ghost" onclick={() => openWing("toc")}>
          {@html icon("list")} Оглавление
        </button>

        <button type="button" class="btn ghost" disabled={busy} onclick={recapBook}>
          {@html icon("sparkles")} Суть
        </button>

        {#if isFocusedLive}
          <button type="button" class="btn ghost" disabled={busy} onclick={saveBookQuote}>
            {@html icon("note")} Цитата
          </button>
        {/if}
      </div>

      {#if recapText}
        <div class="book-recap-card">
          <div class="recap-box-h">
            <span>Краткий пересказ с закладки</span>
            <button type="button" class="ib" aria-label="Закрыть пересказ" onclick={() => { recapText = ""; }}>{@html icon("x")}</button>
          </div>
          <p>{recapText}</p>
        </div>
      {/if}
    {/if}
  </div>

  <!-- Bottom Floating Progress & Sleep Capsule -->
  {#if focusedBook}
    <div class="book-bottom-dock">
      <div class="book-dock-top">
        <span>Глава {focusedBook.chapter + 1} из {focusedBook.chapters_count}</span>
        <b>{focusedBook.progress_pct}%</b>
      </div>
      <progress class="bar book-dock-bar" value={focusedBook.progress_pct} max="100" aria-label="Прогресс чтения"></progress>
      <div class="book-dock-foot">
        <span class="book-sleep-lbl">
          {@html icon("moon")}
          <span>{bookSleepS > 0 ? `Сон книги: ${Math.ceil(bookSleepS / 60)} мин` : "Таймер сна книги"}</span>
        </span>
        <div class="book-sleep-acts">
          {#if reader.running}
            {#each [15, 30, 45] as m (m)}
              <button type="button" class="btn sm ghost" disabled={busy} onclick={() => setBookSleep(m)}>{m}м</button>
            {/each}
            {#if bookSleepS > 0}
              <button type="button" class="btn sm ghost danger" disabled={busy} aria-label="Отменить таймер сна" onclick={() => setBookSleep(0)}>{@html icon("x")}</button>
            {/if}
          {/if}
          <button type="button" class="btn sm ghost" onclick={() => openWing("add")}>
            {@html icon("plus")} Книга
          </button>
        </div>
      </div>
    </div>
  {:else}
    <div></div>
  {/if}

  <!-- Slide-Out Frosted Wing (Shelf / TOC / Add) -->
  {#if wingOpen}
    <button type="button" class="orbital-archive-scrim" aria-label="Закрыть панель книг" onclick={() => { wingOpen = false; }}></button>
  {/if}

  <aside class="orbital-archive-wing" class:open={wingOpen} aria-label="Полка и оглавление" aria-hidden={!wingOpen}>
    <div class="book-wing-head">
      <div class="studio-subtabs book-wing-tabs" role="tablist" aria-label="Разделы библиотеки">
        <button type="button" role="tab" aria-selected={wingTab === "shelf"} class="studio-subtab" class:on={wingTab === "shelf"} onclick={() => { wingTab = "shelf"; }}>
          Полка
        </button>
        <button type="button" role="tab" aria-selected={wingTab === "toc"} class="studio-subtab" class:on={wingTab === "toc"} onclick={() => openWing("toc")}>
          Главы
        </button>
        <button type="button" role="tab" aria-selected={wingTab === "add"} class="studio-subtab" class:on={wingTab === "add"} onclick={() => { wingTab = "add"; }}>
          Добавить
        </button>
      </div>
      <button type="button" class="ib book-wing-close" title="Закрыть" aria-label="Закрыть" onclick={() => { wingOpen = false; }}>
        {@html icon("x")}
      </button>
    </div>

    <div class="orbital-archive-body">
      {#if wingTab === "shelf"}
        {#if !books.length}
          <div class="studio-archive-empty">
            <small>Полка пуста. Добавьте EPUB, FB2, PDF или TXT во вкладке «Добавить».</small>
          </div>
        {:else}
          <div class="book-wing-list">
            {#each books as b (b.id)}
              {@const active = focusedBook?.id === b.id}
              {@const live = reader.running && reader.book_id === b.id}
              <article class="book-wing-item" class:on={active}>
                <button
                  type="button"
                  class="book-wing-pick"
                  onclick={() => { selectedBookId = b.id; recapText = ""; tocBookId = ""; tocData = null; }}
                >
                  <span class={`book-plaque mini ${coverTone(b)}`} aria-hidden="true">
                    <span class="book-plaque-monogram">{coverMonogram(b.title)}</span>
                  </span>
                  <span class="book-wing-meta">
                    <b title={b.title}>{b.title}</b>
                    <small>Глава {b.chapter + 1}/{b.chapters_count} · {b.progress_pct}%</small>
                    <progress class="bar" value={b.progress_pct} max="100" aria-label="Прогресс"></progress>
                  </span>
                </button>
                <div class="book-wing-acts">
                  {#if live}
                    <button type="button" class="ib on" title="Пауза" aria-label="Пауза" onclick={pauseBook}>{@html icon("pause")}</button>
                  {:else}
                    <button type="button" class="ib" title="Слушать" aria-label="Слушать книгу" onclick={() => playBook(b.id)}>{@html icon("play", "solid")}</button>
                  {/if}
                  {#if confirmId === b.id}
                    <button type="button" class="ib danger" aria-label="Подтвердить удаление" onclick={() => deleteBook(b.id)}>{@html icon("check")}</button>
                    <button type="button" class="ib" aria-label="Отмена" onclick={() => { confirmId = ""; }}>{@html icon("x")}</button>
                  {:else}
                    <button type="button" class="ib danger" title="Удалить" aria-label="Удалить книгу" onclick={() => { confirmId = b.id; }}>{@html icon("trash")}</button>
                  {/if}
                </div>
              </article>
            {/each}
          </div>
        {/if}
      {:else if wingTab === "toc"}
        {#if !focusedBook}
          <div class="studio-archive-empty"><small>Сначала выберите или добавьте книгу.</small></div>
        {:else if tocLoading}
          <div class="studio-archive-empty">
            <span class="spin" aria-hidden="true"></span>
            <small>Загружаю оглавление…</small>
          </div>
        {:else if tocData?.chapters?.length}
          <div class="book-toc-list">
            {#each tocData.chapters as ch (ch.index)}
              <button
                type="button"
                class="book-toc-btn"
                class:on={focusedBook.chapter === ch.index}
                disabled={busy}
                onclick={() => jumpToChapter(focusedBook.id, ch.index)}
              >
                <span>{ch.index + 1}. {ch.title}</span>
                {#if focusedBook.chapter === ch.index}
                  <span class="book-toc-now">Сейчас</span>
                {/if}
              </button>
            {/each}
          </div>
        {:else}
          <div class="studio-archive-empty"><small>Оглавление для этой книги не найдено.</small></div>
        {/if}
      {:else}
        <div class="book-add-stack">
          <label
            class="dropzone"
            class:over={dragOver}
            ondragover={(e) => { e.preventDefault(); dragOver = true; }}
            ondragleave={() => { dragOver = false; }}
            ondrop={onDrop}
          >
            {@html icon("upload")}
            <b>Перетащите EPUB, FB2, ZIP, PDF или TXT</b>
            <small>Закладка сохраняется автоматически</small>
            <input type="file" accept=".epub,.fb2,.zip,.txt,.md,.pdf" hidden onchange={(e) => { const f = e.currentTarget.files?.[0]; e.currentTarget.value = ""; if (f) void uploadFile(f); }}>
          </label>

          <form class="mode-drawer" onsubmit={submitBookUrl}>
            <input type="text" maxlength="400" placeholder="Ссылка на главу или текст…" bind:value={bookUrl} disabled={busy}>
            <div class="mode-row">
              <input type="text" maxlength="80" placeholder="Название (необяз.)" bind:value={bookUrlTitle} disabled={busy}>
              <button type="submit" class="btn sm primary" disabled={busy}>{@html icon("plus")} Добавить</button>
            </div>
          </form>
        </div>
      {/if}
    </div>
  </aside>
</section>
