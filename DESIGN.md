# Jarvis — DESIGN.md

Краткий паспорт оформления веб-панели **Jarvis** на базе **Design Compass v3** (`/srv/storage-1/projects/design-system/docs/compass.md`).

## Выбранные оси

- **Характер (Mood):** `Warm Obsidian` (Dark) & `Claude Paper` (Light Frosted Quartz & Smoked Onyx). High-luminance smoked `--tint-rgb` по умолчанию: `217 155 112` (Warm Quartz); альтернативные оттенки: Pure Smoked (`255 248 240`), Хвоя (`148 214 176`), Вечер (`156 196 242`), Сумерки (`192 174 236`), Угли (`235 158 150`).
- **Темы:** `Dark` и `Light` (`data-theme="dark" | "light"`).
- **Плотность:** `32px` (десктоп-стандарт: `--control-h: 32px`, `--control-r: 8px`, `--card-r: 12px`, `--panel-r: 14px`); на `< 640px` автоматически `≥ 36px`.
- **Топология окна:**
  - Десктоп (`> 860px`): компактная овальная **«Живая Капсула» (`L0`, со скользящей стеклянной линзой и круглыми кнопками утилит, без второго этажа чипов телеметрии)** и нижний компактный pill-**SpeakerDock (`L0`, `660px`, скрыт на `/player`)**. На «Очаге» оба бара автоматически скрываются в тонкие индикаторы у верхнего и нижнего краёв и выезжают при наведении (или при активной музыке/таймерах/речи). В центре «Очага» — симметричная **Сцена («Астролябия» с Canvas2D 3D-орбом, гравировкой роли по SVG-дуге орбиты, «Цветением Орбиты» при наведении, переключением ассистентов колёсиком/`←`/`→` и сворачиваемой строкой команды по `/`)**.
  - Внутренние разделы (`/assistants`, `/player`, `/studio`, `/memory`, `/speaker`, `/connections`, `/charts`, `/logs`, `/security`): единая центрированная pill-навигация `.hub-tabs` / `.seg`, кнопки-капсулы `.btn`, карточки `16–20px` с равномерной гранью `1px`; в галерее `/assistants` — 3D стеклянные сферы для всех профилей (`c1..c6`).
  - Мобильный (`≤ 860px` / `< 640px`): `height: 100dvh`, компактная шапка `.mbar`, нижняя панель вкладок `.btab` с `safe-area-inset-bottom`, `.ios-bottom-sheet` для поповеров и `⌘K`.

## Особые решения и инварианты

- **Двухзонное матовое стекло (`≤ 4` живых `backdrop-filter` слоёв):**
  - `L0` chrome (`.side-island`, `.dock`, мобильные `.mbar`/`.btab`): `blur(24px) saturate(165%)`, равномерная грань `1px`.
  - `L2` поповеры и модалки над плотным текстом (`.top-pop`, `.cmdk`, `.modal-box`, `.toast`, `.ios-bottom-sheet`): `.glass-over-media` с `brightness(0.82)` в Dark / `brightness(0.96)` в Light.
  - `L1` карточки (`.card`, `.sec`, `.kpi`, `.scene-tile`, `.tg`, `.lounge-card`): без `backdrop-filter`, плотный тональный слой `--bg-elevated` + `1px solid var(--glass-border)`.
- **Порядок префиксов Vite/esbuild:** `-webkit-backdrop-filter` всегда идёт **до** `backdrop-filter`, чтобы минификатор не вырезал стандартное свойство.
- **100% Smoked Acrylic & Frosted Quartz:** запрещены глухие непрозрачные наклейки (`alpha = 1.0`) на тёмном стекле, чёрный текст на оранжевом и односторонний `inset 0 1px 0 #fff` («белая бровь»). Переключатели `.sw` — концентричные `7px / 5px` акриловые тумблеры (`40×22px`).
- **Сегментные контролы:** `.seg`, `.hub-tabs`, `.lounge-tabs` — утопленная дорожка `--track-bg` + скользящая стеклянная каретка `--thumb-bg`.
- **Типографика, иконки и числа:** иконки `1.75px` outline → активный раздел с мягким `fill`; `tabular-nums` на всех часах, таймерах, громкости, метриках и KPI.
- **Инварианты Jarvis:** без `confirm()`/`alert()` (использовать `armConfirm` из `#helpers/core.js`), безопасный рендер Markdown через `#helpers/markdown.js`, обязательный бамп `CACHE` в `jarvisd/ui/static/sw.js` при каждом UI-изменении.

## Проверка

- Сборка: `npm run build:panel` + проверка наличия `-webkit-backdrop-filter` и `backdrop-filter` в `build/ui/panel/_app/immutable/assets/*.css`.
- Перед коммитом UI-правок: скилл `ui-visual-qa` (JS-аудит геометрии DOM + матрица скриншотов Light/Dark на `414×896`, `1440×900`, `2560×1440`, `3840×2160`).
