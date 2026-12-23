<script>
  import { onMount } from "svelte";
  import { api, icon, toast } from "#helpers/core.js";
  import { activity, refreshActivity } from "#state/activity.js";

  const STARTER_COURSES = [
    { label: "Английский B1", topic: "Английский язык для повседневного общения", level: "A2 → B1", goal: "Свободно говорить и понимать на слух" },
    { label: "Английский для IT", topic: "Английский для IT и собеседований", level: "B1", goal: "Уверенно проходить интервью и созвоны" },
    { label: "Японский с нуля", topic: "Разговорный японский язык", level: "С нуля", goal: "Базовые фразы, вежливая речь и путешествия" },
    { label: "История мира", topic: "Ключевые эпохи мировой истории", level: "Базовый", goal: "Понимать связи событий и эпох" },
  ];

  const LEVELS = ["С нуля", "A1", "A2", "A2 → B1", "B1", "B2", "C1", "Продвинутый"];

  let courses = $state([]);
  let nowTs = $state(0);
  let loading = $state(true);
  let busy = $state(false);
  let genBusy = $state(false);
  let selectedId = $state("");
  let stageMode = $state("lesson"); // "lesson" | "cards"
  let wingOpen = $state(false);
  let wingTab = $state("lessons"); // "lessons" | "cards" | "new"
  let confirmDelete = $state(false);

  let newTopic = $state("");
  let newLevel = $state("A2 → B1");
  let newGoal = $state("");

  let cardFront = $state("");
  let cardBack = $state("");
  let cardIdx = $state(0);
  let cardFlipped = $state(false);

  let activeMode = $derived($activity.modes || {});
  let tutorLive = $derived(activeMode.mode === "tutor");
  let selected = $derived(courses.find((c) => c.id === selectedId) || courses[0] || null);
  let lessons = $derived(selected?.lessons || []);
  let cards = $derived(selected?.cards || []);
  let doneCount = $derived(lessons.filter((l) => l.status === "done").length);
  let totalLessons = $derived(lessons.length);
  let progressPct = $derived(totalLessons ? Math.round((doneCount / totalLessons) * 100) : 0);
  let currentLessonIdx = $derived(
    selected ? (tutorLive && activeMode.course_id === selected.id ? Number(activeMode.lesson_idx ?? selected.current_lesson ?? 0) : Number(selected.current_lesson ?? 0)) : 0
  );
  let currentLesson = $derived(lessons[currentLessonIdx] || lessons[0] || null);
  let isCurrentCourseLive = $derived(Boolean(selected && tutorLive && activeMode.course_id === selected.id));
  let dueCount = $derived(
    cards.filter((c) => !c.next_review || c.next_review <= (nowTs || Date.now() / 1000)).length
  );
  let safeCardIdx = $derived(cards.length ? cardIdx % cards.length : 0);
  let activeCard = $derived(cards.length ? cards[safeCardIdx] : null);

  function handleWindowKeydown(event) {
    if (event.key === "Escape" && wingOpen) {
      wingOpen = false;
    }
  }

  onMount(() => {
    const ac = new AbortController();
    (async () => {
      try {
        const res = await api("GET", "/api/courses", undefined, { signal: ac.signal });
        courses = Array.isArray(res?.courses) ? res.courses : [];
        nowTs = Number(res?.now || 0);
        if (courses.length) {
          selectedId = activeMode.course_id && courses.some((c) => c.id === activeMode.course_id)
            ? activeMode.course_id
            : courses[0].id;
        }
      } catch (err) {
        if (!ac.signal.aborted) toast(err.message || "Не удалось загрузить курсы", true);
      } finally {
        if (!ac.signal.aborted) loading = false;
      }
    })();
    return () => ac.abort();
  });

  function selectCourse(id) {
    selectedId = id;
    confirmDelete = false;
    cardIdx = 0;
    cardFlipped = false;
    stageMode = "lesson";
  }

  function openWing(tab) {
    wingTab = tab;
    wingOpen = true;
  }

  function applyStarter(s) {
    newTopic = s.topic;
    newLevel = s.level;
    newGoal = s.goal;
  }

  async function generateCourse(event) {
    event?.preventDefault();
    if (!newTopic.trim()) {
      toast("Укажите предмет или тему курса", true);
      return;
    }
    if (genBusy || busy) return;
    genBusy = true;
    try {
      const res = await api("POST", "/api/courses/generate", {
        topic: newTopic.trim(),
        level: newLevel,
        goal: newGoal.trim(),
      });
      if (Array.isArray(res?.courses)) courses = res.courses;
      if (res?.course?.id) selectCourse(res.course.id);
      newTopic = "";
      newGoal = "";
      wingOpen = false;
      toast("Программа курса готова");
    } catch (err) {
      toast(err.message || "Не удалось составить курс", true);
    } finally {
      genBusy = false;
    }
  }

  async function startLesson(course, lessonIdx) {
    if (busy || !course) return;
    busy = true;
    try {
      const res = await api("POST", `/api/courses/${encodeURIComponent(course.id)}/start`, {
        lesson_idx: lessonIdx,
      });
      if (res?.course) {
        courses = courses.map((c) => (c.id === res.course.id ? res.course : c));
      }
      wingOpen = false;
      await refreshActivity();
      toast(`Урок ${lessonIdx + 1} запущен на колонке`);
    } catch (err) {
      toast(err.message, true);
    } finally {
      busy = false;
    }
  }

  async function finishLesson(course, sendTelegram = false) {
    if (busy || !course) return;
    busy = true;
    try {
      const idx = tutorLive && activeMode.course_id === course.id
        ? Number(activeMode.lesson_idx ?? course.current_lesson)
        : course.current_lesson;
      const res = await api("POST", `/api/courses/${encodeURIComponent(course.id)}/finish`, {
        lesson_idx: idx,
        telegram: sendTelegram,
      });
      if (Array.isArray(res?.courses)) courses = res.courses;
      await refreshActivity();
      toast(sendTelegram ? "Урок сохранён и отправлен в Telegram" : "Прогресс урока сохранён");
    } catch (err) {
      toast(err.message, true);
    } finally {
      busy = false;
    }
  }

  async function exportTelegram(course) {
    if (busy || !course) return;
    busy = true;
    try {
      await api("POST", `/api/courses/${encodeURIComponent(course.id)}/export`, {
        lesson_idx: course.current_lesson,
      });
      toast("Конспект отправлен в Telegram");
    } catch (err) {
      toast(err.message, true);
    } finally {
      busy = false;
    }
  }

  async function startBlitz(course) {
    if (busy || !course) return;
    busy = true;
    try {
      await api("POST", `/api/courses/${encodeURIComponent(course.id)}/blitz`, {});
      await refreshActivity();
      toast("Блиц-экзамен запущен на колонке");
    } catch (err) {
      toast(err.message, true);
    } finally {
      busy = false;
    }
  }

  async function deleteCourse(course) {
    if (busy || !course) return;
    busy = true;
    try {
      const res = await api("DELETE", `/api/courses/${encodeURIComponent(course.id)}`);
      courses = Array.isArray(res?.courses) ? res.courses : [];
      confirmDelete = false;
      selectedId = courses[0]?.id || "";
      wingOpen = false;
      toast("Курс удалён");
    } catch (err) {
      toast(err.message, true);
    } finally {
      busy = false;
    }
  }

  async function addCard(event) {
    event?.preventDefault();
    if (!selected || !cardFront.trim() || !cardBack.trim() || busy) return;
    busy = true;
    try {
      const res = await api("POST", `/api/courses/${encodeURIComponent(selected.id)}/card`, {
        op: "add",
        front: cardFront.trim(),
        back: cardBack.trim(),
      });
      if (Array.isArray(res?.courses)) courses = res.courses;
      cardFront = "";
      cardBack = "";
      toast("Карточка добавлена");
    } catch (err) {
      toast(err.message, true);
    } finally {
      busy = false;
    }
  }

  async function reviewCard(idx, ok) {
    if (!selected || busy) return;
    busy = true;
    try {
      const res = await api("POST", `/api/courses/${encodeURIComponent(selected.id)}/card`, {
        op: "review",
        index: idx,
        ok,
      });
      if (Array.isArray(res?.courses)) courses = res.courses;
      nowTs = Math.floor(Date.now() / 1000);
      cardFlipped = false;
      cardIdx += 1;
    } catch (err) {
      toast(err.message, true);
    } finally {
      busy = false;
    }
  }

  async function deleteCard(idx) {
    if (!selected || busy) return;
    busy = true;
    try {
      const res = await api("POST", `/api/courses/${encodeURIComponent(selected.id)}/card`, {
        op: "delete",
        index: idx,
      });
      if (Array.isArray(res?.courses)) courses = res.courses;
      cardFlipped = false;
    } catch (err) {
      toast(err.message, true);
    } finally {
      busy = false;
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

{#snippet creatorForm()}
  <form class="learn-empty-creator" onsubmit={generateCourse}>
    <div class="studio-sparks" aria-label="Готовые программы">
      {#each STARTER_COURSES as st (st.label)}
        <button type="button" class="studio-spark" disabled={genBusy} onclick={() => applyStarter(st)}>
          {st.label}
        </button>
      {/each}
    </div>

    <div class="learn-creator-fields">
      <div class="learn-creator-row">
        <input type="text" maxlength="120" placeholder="Что изучаем (напр.: Английский, Rust)" bind:value={newTopic} disabled={genBusy}>
        <select bind:value={newLevel} disabled={genBusy} aria-label="Уровень">
          {#each LEVELS as lv (lv)}
            <option value={lv}>{lv}</option>
          {/each}
        </select>
      </div>
      <input type="text" maxlength="200" placeholder="Цель (необяз.)" bind:value={newGoal} disabled={genBusy}>
    </div>

    <button type="submit" class="btn primary" disabled={genBusy}>
      {@html icon("wand")} {genBusy ? "Составляю программу…" : "Создать курс с ИИ"}
    </button>
  </form>
{/snippet}

<section class="orbital-air-stage" aria-label="Орбита знаний">
  <div class="orbital-air-ring" aria-hidden="true"></div>

  <!-- Top Bar -->
  <div class="book-stage-top-bar">
    <div class="learn-course-pills">
      {#if courses.length}
        {#each courses as c (c.id)}
          {@const isLive = tutorLive && activeMode.course_id === c.id}
          <button
            type="button"
            class="learn-course-pill"
            class:on={selected?.id === c.id}
            onclick={() => selectCourse(c.id)}
          >
            {#if isLive}<span class="sdot" aria-hidden="true"></span>{/if}
            <span>{c.title}</span>
          </button>
        {/each}
      {:else}
        <span class="meta">Орбита знаний</span>
      {/if}
    </div>

    <div class="book-stage-controls">
      <button type="button" class="btn sm ghost" onclick={() => openWing("new")}>
        {@html icon("plus")} Курс
      </button>
      {#if selected}
        <button
          type="button"
          class="orbital-archive-trigger"
          class:on={wingOpen}
          aria-expanded={wingOpen}
          onclick={() => { if (wingOpen) wingOpen = false; else openWing("lessons"); }}
        >
          {@html icon("list")}
          <span>Программа</span>
          <span class="studio-count">{totalLessons}</span>
        </button>
      {/if}
    </div>
  </div>

  <!-- Center Stage -->
  <div class="orbital-air-center">
    {#if loading}
      <div class="studio-archive-empty">
        <span class="spin" aria-hidden="true"></span>
        <small>Загружаю курсы…</small>
      </div>
    {:else if !selected}
      <div class="learn-hero">
        <h2>Создайте первый курс</h2>
        <p class="learn-hero-goal">ИИ соберёт пошаговую программу уроков и карточки для голосовых тренировок.</p>
      </div>
      <div class="game-center-sparks">{@render creatorForm()}</div>
    {:else if stageMode === "cards"}
      {#if activeCard}
        <div class="learn-flashcard">
          <div class="learn-fc-head">
            <span>Карточка {safeCardIdx + 1} / {cards.length}</span>
            <span class="badge">{activeCard.interval_days}д</span>
          </div>

          <div class="learn-fc-body">
            <div class="learn-fc-front">{activeCard.front}</div>
            {#if cardFlipped}
              <div class="learn-fc-back">{activeCard.back}</div>
            {:else}
              <div class="learn-fc-hint">Нажмите «Ответ», чтобы проверить себя</div>
            {/if}
          </div>

          <div class="learn-fc-acts">
            {#if !cardFlipped}
              <button type="button" class="btn ghost" onclick={() => { cardFlipped = true; }}>
                {@html icon("eye")} Ответ
              </button>
            {:else}
              <button type="button" class="btn primary" disabled={busy} onclick={() => reviewCard(safeCardIdx, true)}>
                {@html icon("check")} Знаю
              </button>
              <button type="button" class="btn ghost" disabled={busy} onclick={() => reviewCard(safeCardIdx, false)}>
                {@html icon("refresh")} Ещё раз
              </button>
            {/if}
          </div>
        </div>
      {:else}
        <div class="studio-archive-empty">
          <b>Карточек пока нет</b>
          <small>Они появятся после уроков или их можно добавить вручную в шторке «Программа».</small>
          <button type="button" class="btn sm ghost" onclick={() => openWing("cards")}>
            {@html icon("plus")} Добавить карточку
          </button>
        </div>
      {/if}
    {:else}
      <div class="learn-hero">
        <div class="learn-hero-kicker">
          <span>Урок {currentLessonIdx + 1} из {totalLessons || 1}</span>
          <span>· {selected.level}</span>
          {#if selected.bilingual}<span>· Whisper RU+EN</span>{/if}
          {#if dueCount > 0}<span>· {dueCount} на повтор</span>{/if}
        </div>

        <h2>{currentLesson?.title || selected.title}</h2>

        {#if currentLesson?.goal}
          <p class="learn-hero-goal">{currentLesson.goal}</p>
        {/if}

        {#if currentLesson?.key_points?.length}
          <div class="learn-hero-pts">{currentLesson.key_points.join(" · ")}</div>
        {/if}

        {#if currentLesson?.notes}
          <div class="learn-hero-notes">{currentLesson.notes}</div>
        {/if}
      </div>

      <div class="book-action-row">
        {#if isCurrentCourseLive}
          <button type="button" class="btn primary" disabled={busy} onclick={() => finishLesson(selected, false)}>
            {@html icon("check")} Завершить и сохранить
          </button>
          <button type="button" class="btn ghost" disabled={busy} onclick={() => finishLesson(selected, true)}>
            {@html icon("send")} В Telegram
          </button>
        {:else}
          <button type="button" class="btn primary" disabled={busy} onclick={() => startLesson(selected, currentLessonIdx)}>
            {@html icon("play", "solid")} Начать урок {currentLessonIdx + 1}
          </button>
          <button type="button" class="btn ghost" disabled={busy} onclick={() => startBlitz(selected)}>
            {@html icon("bolt")} Блиц
          </button>
          <button type="button" class="btn ghost" disabled={busy} onclick={() => exportTelegram(selected)}>
            {@html icon("send")} Конспект
          </button>
        {/if}
      </div>
    {/if}
  </div>

  <!-- Bottom Floating Progress & Mode Capsule -->
  {#if selected}
    <div class="book-bottom-dock">
      <div class="book-dock-top">
        <span>Пройдено {doneCount} из {totalLessons}</span>
        <b>{progressPct}%</b>
      </div>
      <progress class="bar book-dock-bar" value={progressPct} max="100" aria-label="Прогресс курса"></progress>
      <div class="book-dock-foot">
        <div class="seg sm" role="group" aria-label="Режим сцены">
          <button type="button" class:on={stageMode === "lesson"} onclick={() => { stageMode = "lesson"; }}>Урок</button>
          <button type="button" class:on={stageMode === "cards"} onclick={() => { stageMode = "cards"; cardFlipped = false; }}>Карточки ({cards.length})</button>
        </div>

        <div class="book-sleep-acts">
          {#if confirmDelete}
            <button type="button" class="btn sm danger" disabled={busy} aria-label="Подтвердить удаление" onclick={() => deleteCourse(selected)}>{@html icon("check")}</button>
            <button type="button" class="btn sm ghost" disabled={busy} aria-label="Отмена" onclick={() => { confirmDelete = false; }}>{@html icon("x")}</button>
          {:else}
            <button type="button" class="ib danger" disabled={busy} title="Удалить курс" aria-label="Удалить курс" onclick={() => { confirmDelete = true; }}>{@html icon("trash")}</button>
          {/if}
          <button type="button" class="btn sm ghost" onclick={() => openWing("lessons")}>Все уроки</button>
        </div>
      </div>
    </div>
  {:else}
    <div></div>
  {/if}

  <!-- Slide-Out Frosted Wing (Lessons / Cards / New Course) -->
  {#if wingOpen}
    <button type="button" class="orbital-archive-scrim" aria-label="Закрыть панель курса" onclick={() => { wingOpen = false; }}></button>
  {/if}

  <aside class="orbital-archive-wing" class:open={wingOpen} aria-label="Программа и карточки" aria-hidden={!wingOpen}>
    <div class="book-wing-head">
      <div class="studio-subtabs book-wing-tabs" role="tablist" aria-label="Разделы курса">
        <button type="button" role="tab" aria-selected={wingTab === "lessons"} class="studio-subtab" class:on={wingTab === "lessons"} onclick={() => { wingTab = "lessons"; }}>
          Программа
        </button>
        <button type="button" role="tab" aria-selected={wingTab === "cards"} class="studio-subtab" class:on={wingTab === "cards"} onclick={() => { wingTab = "cards"; }}>
          Карточки
        </button>
        <button type="button" role="tab" aria-selected={wingTab === "new"} class="studio-subtab" class:on={wingTab === "new"} onclick={() => { wingTab = "new"; }}>
          Новый
        </button>
      </div>
      <button type="button" class="ib book-wing-close" title="Закрыть" aria-label="Закрыть" onclick={() => { wingOpen = false; }}>
        {@html icon("x")}
      </button>
    </div>

    <div class="orbital-archive-body">
      {#if wingTab === "new"}
        {@render creatorForm()}
      {:else if !selected}
        <div class="studio-archive-empty"><small>Сначала создайте курс во вкладке «Новый».</small></div>
      {:else if wingTab === "lessons"}
        <div class="learn-wing-lessons">
          {#each lessons as lesson, idx (idx)}
            {@const isRunning = tutorLive && activeMode.course_id === selected.id && Number(activeMode.lesson_idx) === idx}
            <div class="learn-wing-lesson" class:done={lesson.status === "done"} class:on={isRunning || idx === selected.current_lesson}>
              <span class="learn-wing-num">{lesson.status === "done" ? "✓" : idx + 1}</span>
              <div class="learn-wing-copy">
                <b>{lesson.title}</b>
                {#if lesson.goal}<small>{lesson.goal}</small>{/if}
              </div>
              <button
                type="button"
                class="ib"
                title={lesson.status === "done" ? "Повторить" : "Начать"}
                aria-label={lesson.status === "done" ? "Повторить урок" : "Начать урок"}
                disabled={busy}
                onclick={() => startLesson(selected, idx)}
              >
                {@html icon(lesson.status === "done" ? "refresh" : "play", lesson.status === "done" ? "" : "solid")}
              </button>
            </div>
          {/each}
        </div>
      {:else}
        <form class="learn-wing-card-form" onsubmit={addCard}>
          <input type="text" maxlength="120" placeholder="Слово / вопрос" bind:value={cardFront} disabled={busy}>
          <input type="text" maxlength="200" placeholder="Перевод / ответ" bind:value={cardBack} disabled={busy}>
          <button type="submit" class="btn sm primary" disabled={busy}>{@html icon("plus")} Добавить</button>
        </form>

        {#if cards.length}
          <div class="learn-wing-lessons">
            {#each cards as card, idx (`${selected.id}:${card.front}:${card.back}`)}
              <div class="learn-wing-card-row">
                <div class="learn-wing-card-copy">
                  <b>{card.front}</b>
                  <small>{card.back} · {card.interval_days}д</small>
                </div>
                <button type="button" class="ib danger" disabled={busy} aria-label="Удалить карточку" onclick={() => deleteCard(idx)}>
                  {@html icon("trash")}
                </button>
              </div>
            {/each}
          </div>
        {:else}
          <div class="studio-archive-empty"><small>Карточек пока нет.</small></div>
        {/if}
      {/if}
    </div>
  </aside>
</section>
