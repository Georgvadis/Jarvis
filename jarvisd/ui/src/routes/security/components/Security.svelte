<script>
  import SystemNav from "#components/Shell/SystemNav.svelte";
  import { act, api, icon, tip } from "#helpers/core.js";
  import { S, reload } from "#state/panelState.js";
  import { wizOpen } from "#state/wizard.js";
  import Backup from "./Backup/Backup.svelte";
  import Updates from "./Updates/Updates.svelte";

  let currentPassword = $state("");
  let newPassword = $state("");
  let changingPassword = $state(false);
  let lanOnly = $state(!!S.settings.lan_only);
  let changingAccess = $state(false);
  let confirmLanOpen = $state(false);
  let checks = $state.raw(S.security);

  let openCount = $derived((checks || []).filter((c) => c.open).length);
  let closedCount = $derived((checks || []).length - openCount);
  let shieldState = $derived(!lanOnly ? "danger" : openCount > 0 ? "warn" : "ok");
  let shieldTitle = $derived(
    shieldState === "danger"
      ? "Доступ извне LAN"
      : shieldState === "warn"
        ? "Открыты служебные входы"
        : "Периметр защищён",
  );
  let shieldMeta = $derived(
    shieldState === "warn"
      ? `${openCount} открыто (ADB/SSH в LAN) · v${S.version || S.speaker?.version || "1.0.0"}`
      : `${openCount} открыто · ${closedCount} закрыто · v${S.version || S.speaker?.version || "1.0.0"}`,
  );

  async function changePassword(event) {
    event.preventDefault();
    if (changingPassword) return;
    changingPassword = true;
    await act(null, async () => {
      await api("PUT", "/api/password", { old: currentPassword, new: newPassword });
      currentPassword = "";
      newPassword = "";
    }, "Пароль сменён");
    changingPassword = false;
  }

  async function applyAccess(allowedOnlyFromLan) {
    confirmLanOpen = false;
    changingAccess = true;
    await act(null, async () => {
      await api("PUT", "/api/settings", { lan_only: allowedOnlyFromLan });
      lanOnly = allowedOnlyFromLan;
      await reload();
      checks = S.security;
    });
    changingAccess = false;
  }

  async function changeAccess(event) {
    const input = event.currentTarget;
    const allowedOnlyFromLan = input.checked;
    if (!allowedOnlyFromLan) {
      input.checked = lanOnly;
      confirmLanOpen = true;
      return;
    }
    confirmLanOpen = false;
    await applyAccess(true);
    input.checked = lanOnly;
  }
</script>

<SystemNav current="security" />

<section class={["vault-room", { open: !lanOnly, warn: lanOnly && openCount > 0 }]} aria-label="Бэкап и доступ">
  <aside class="vault-rail">
    <div class={["vault-shield-orb", shieldState]} aria-hidden="true">
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">
        <path d="M12 3l7 3v5c0 4.8-3 8.8-7 10-4-1.2-7-5.2-7-10V6l7-3z" />
        {#if shieldState === "ok"}
          <path d="M9 12.2l2 2 4-4.2" />
        {:else}
          <path d="M12 8.5v4" />
          <path d="M12 15.5h.01" />
        {/if}
      </svg>
    </div>

    <h1 class="vault-title">{shieldTitle}</h1>
    <p class="vault-meta">{shieldMeta}</p>

    <div class="vault-lan-box">
      <label class="sw vault-sw">
        <input type="checkbox" checked={lanOnly} disabled={changingAccess} onchange={changeAccess}>
        <span class="tr"></span>
        Только из LAN
        {@html tip("Настройки открываются только с устройств в вашей Wi-Fi сети. После 5 неверных паролей вход временно блокируется.")}
      </label>

      {#if confirmLanOpen}
        <div class="vault-confirm" role="alert">
          <span>Разрешить вход не только из домашней сети?</span>
          <div class="vault-confirm-actions">
            <button class="btn danger sm" type="button" disabled={changingAccess} onclick={() => applyAccess(false)}>
              {@html icon("check")}Разрешить
            </button>
            <button class="btn ghost sm" type="button" disabled={changingAccess} onclick={() => { confirmLanOpen = false; }}>
              {@html icon("x")}Отмена
            </button>
          </div>
        </div>
      {/if}
    </div>

    <button class="btn sm ghost vault-wiz-btn" type="button" onclick={() => wizOpen(0)}>
      {@html icon("wand")}<span>Мастер настройки</span>
    </button>
  </aside>

  <div class="vault-stack">
    <section class="vault-card">
      <h2 class="vault-card-title">{@html icon("archive")} Резервная копия</h2>
      <Backup />
    </section>

    <section class="vault-card">
      <h2 class="vault-card-title">{@html icon("refresh")} Обновления</h2>
      <Updates />
    </section>

    <section class="vault-card">
      <h2 class="vault-card-title">{@html icon("lock")} Пароль и служебные входы</h2>
      <form class="vault-pw-grid" onsubmit={changePassword}>
        <div class="f">
          <label for="pw-old">Текущий</label>
          <input type="password" id="pw-old" autocomplete="current-password" bind:value={currentPassword} disabled={changingPassword}>
        </div>
        <div class="f">
          <label for="pw-new">Новый {@html tip("Минимум 6 символов.")}</label>
          <input type="password" id="pw-new" autocomplete="new-password" bind:value={newPassword} disabled={changingPassword}>
        </div>
        <button class="btn sm primary vault-pw-btn" type="submit" disabled={changingPassword}>
          {@html icon("save")}Сменить
        </button>
      </form>

      <div class="vault-sep"></div>

      <div class="vault-audits">
        {#each checks as check}
          <div class="vault-audit-row">
            <div class="vault-audit-copy">
              <b>{check.title}</b>
              <small>{check.hint}</small>
            </div>
            <span class={["vault-st-pill", check.open ? "warn" : "ok"]}>{check.open ? "открыт" : "закрыт"}</span>
          </div>
        {:else}
          <p class="note">Проверять нечего</p>
        {/each}
      </div>
    </section>
  </div>
</section>
