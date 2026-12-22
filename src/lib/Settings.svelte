<script lang="ts">
  import { onMount } from 'svelte'
  import { listen } from '@tauri-apps/api/event'
  import { api, uiScales, type ProxyConfig, type StorageInfo, type WarpStatus } from './api'
  import { LANGUAGES, i18n, setLanguage, stageText, t } from './i18n.svelte'
  import Select from './Select.svelte'
  import { formatBytes, formatDuration } from './meta'
  import { app, askConfirm, notify, reloadRuntimes, saveSettings } from './store.svelte'
  import JavaRuntimes from './JavaRuntimes.svelte'
  import SectionCards, { type SectionCard } from './SectionCards.svelte'
  import SectionHead from './SectionHead.svelte'
  import NavIcon from './NavIcon.svelte'
  import type { ComponentProps } from 'svelte'
  import Themes from './Themes.svelte'
  import Icon from './Icon.svelte'
  import { PRESETS, choosePreset, previewOf, themes as palette } from './palette.svelte'

  const minutes = (steps: number[], current: number) =>
    [0, ...new Set([...steps, current].filter((m) => m > 0))].sort((a, b) => a - b).map((m) => ({ value: m, label: m ? formatDuration(m * 60) : t('Off') }))

  let storage = $state<StorageInfo | null>(null)
  const loadStorage = async () => (storage = await api.storageInfo().catch(() => null))
  onMount(loadStorage)

  onMount(reloadRuntimes)

  const total = $derived(storage ? storage.items.reduce((n, i) => n + i.bytes, 0) : 0)
  const label = (key: string) =>
    ({ instances: t('Instances'), backups: t('World backups'), versions: t('Game versions'), libraries: t('Libraries'), assets: t('Assets'), runtimes: t('Java runtimes'), skins: t('Skin cache'), other: t('Other') })[key] ?? key

  const themes = [
    { id: 'system', label: () => t('System') },
    { id: 'light', label: () => t('Light') },
    { id: 'dark', label: () => t('Dark') },
  ] as const

  const syncKinds = [
    { key: 'controls', label: () => t('Controls'), hint: () => t('Keybinds, sensitivity, auto-jump, toggle crouch and sprint') },
    { key: 'audio', label: () => t('Audio'), hint: () => t('Volumes, output device, subtitles') },
    { key: 'interface', label: () => t('Language and interface'), hint: () => t('Language, GUI scale, chat, accessibility, skin layers') },
    { key: 'video', label: () => t('Video'), hint: () => t('Render distance, FOV, brightness, graphics. Modpacks often tune these, so it starts off.') },
  ]

  function toggleSyncKind(key: string, on: boolean) {
    const rest = app.settings.syncCategories.filter((c) => c !== key)
    app.settings.syncCategories = on ? [...rest, key] : rest
    saveSettings()
  }

  let copied = $state(false)
  async function copyDiagnostics() {
    try {
      await navigator.clipboard.writeText(await api.diagnostics())
      copied = true
      setTimeout(() => (copied = false), 2500)
    } catch (e) {
      notify(e)
    }
  }

  async function changeLanguage(code: string) {
    await setLanguage(code)
    app.settings.language = code
  }

  async function deleteRuntime(name: string) {
    if (!(await askConfirm(t('Delete {name}?', { name })))) return
    try {
      await api.deleteRuntime(name)
      await loadStorage()
    } catch (e) {
      notify(e)
    }
  }

  const options = [
    { key: 'accounts', label: () => t('Accounts') },
    { key: 'settings', label: () => t('Settings and language') },
    { key: 'stats', label: () => t('Playtime history') },
    { key: 'instances', label: () => t('Instances, mods and worlds') },
    { key: 'gamefiles', label: () => t('Downloaded game files') },
    { key: 'runtimes', label: () => t('Downloaded Java') },
    { key: 'skins', label: () => t('Skin cache') },
  ]
  type Section = 'general' | 'themes' | 'playtime' | 'sync' | 'java' | 'privacy' | 'security' | 'warp' | 'proxy' | 'storage' | 'help' | 'reset'
  let open = $state<Section | null>(app.section as Section | null)
  app.section = null

  function show(id: Section | null) {
    open = id
    document.querySelector('main')?.scrollTo({ top: 0 })
  }
  $effect(() => {
    if (!app.section) return
    show(app.section as Section)
    app.section = null
  })

  type Category = SectionCard & { id: Section; color: string }
  const cards = $derived<Category[]>([
    { id: 'general', icon: 'settings', color: '#4b6bd6', title: t('General'), sub: [t('Minimize while playing'), t('Back up worlds automatically'), t('Check for updates')].join(' · ') },
    { id: 'playtime', icon: 'clock', color: '#b7791f', title: t('Playtime'), sub: [t('Break reminder'), t('Daily limit')].join(' · ') },
    { id: 'sync', icon: 'sync', color: '#0f8b8d', title: t('Synced game settings'), sub: [t('Controls'), t('Audio'), t('Video')].join(' · ') },
    { id: 'java', icon: 'cup', color: '#c25a2c', title: t('Java'), sub: app.runtimes.filter((r) => r.installed).map((r) => `${r.label} ${r.major}`).join(' · ') || t('No Java downloaded yet.') },
    { id: 'privacy', icon: 'shield', color: '#7b52c7', title: t('Privacy'), sub: [t('Discord Rich Presence'), t('Look up skins on Mojang')].join(' · ') },
    { id: 'storage', icon: 'folder', color: '#3d7a46', title: t('Storage'), sub: storage ? `${t('Total')}: ${formatBytes(total)} · ${t('Data folder')}` : t('Data folder') },
    { id: 'help', icon: 'wrench', color: '#586174', title: t('Troubleshooting'), sub: [t('Copy diagnostics'), t('Launcher log'), t('Live console')].join(' · ') },
    { id: 'reset', icon: 'trash', color: '#c2373c', title: t('Reset launcher'), sub: t('Delete launcher data. After a restart, the launcher starts as if it were new.'), danger: true },
  ])
  const titles = $derived<Partial<Record<Section, string>>>({ themes: t('Themes'), security: t('Security') })
  let proxyForm = $state<ProxyConfig>({ enabled: false, kind: 'socks5', host: '', port: 1080, username: '', password: '' })
  const securityCards = $derived<(SectionCard & { id: Section })[]>([
    { id: 'warp', icon: 'cloud', title: 'Cloudflare WARP', sub: t('Free. Piuma installs and manages it for you, and it turns on only while you play.'), tag: app.settings.hideIp ? t('On') : undefined },
    { id: 'proxy', icon: 'route', title: t('Custom proxy'), sub: proxyForm.enabled && proxyForm.host ? `${proxyForm.kind.toUpperCase()} · ${proxyForm.host}:${proxyForm.port}` : t('Use your own SOCKS5, SOCKS4 or HTTP proxy.'), tag: proxyForm.enabled ? t('On') : undefined },
  ])
  const nested: Partial<Record<Section, Section>> = { warp: 'security', proxy: 'security' }
  const title = $derived(open ? (titles[open] ?? cards.find((c) => c.id === open)?.title ?? securityCards.find((c) => c.id === open)?.title ?? '') : '')
  const parent = $derived(open ? (nested[open] ?? null) : null)
  const parentTitle = $derived(parent ? (titles[parent] ?? t('Settings')) : t('Settings'))

  let proxyTest = $state<{ ok: boolean; text: string } | null>(null)
  let proxyTesting = $state(false)
  const loadProxy = async () => {
    const c = await api.getProxy().catch(() => null)
    if (!c) return
    proxyForm = { ...c }
  }
  onMount(loadProxy)
  $effect(() => {
    if (open === 'proxy' || open === 'security') loadProxy()
  })

  async function saveProxy(enabled = proxyForm.enabled) {
    try {
      const c = await api.saveProxy({ ...proxyForm, port: Number(proxyForm.port) || 0, enabled })
      proxyForm = { ...c }
      if (c.enabled) app.settings.hideIp = false
      return true
    } catch (e) {
      notify(e)
      return false
    }
  }

  async function testProxy() {
    proxyTesting = true
    proxyTest = null
    try {
      const ip = await api.testProxy({ ...proxyForm, port: Number(proxyForm.port) || 0 })
      proxyTest = { ok: true, text: t('Servers see {ip}.', { ip }) }
    } catch (e) {
      proxyTest = { ok: false, text: t(String(e)) }
    } finally {
      proxyTesting = false
    }
  }

  async function toggleProxy(e: Event & { currentTarget: HTMLInputElement }) {
    const on = e.currentTarget.checked
    e.currentTarget.checked = proxyForm.enabled
    if ((await saveProxy(on)) && on) testProxy()
  }
  const UNSUPPORTED = "Piuma can't install Cloudflare WARP on this system by itself. Download it from the Cloudflare website"
  let warp = $state<WarpStatus | null>(null)
  let warpStep = $state<{ stage: string; done: number; total: number } | null>(null)
  const THIRD_PARTY = "Cloudflare doesn't publish WARP for this system. There is a package by an independent maintainer: open Settings > Security to review it before installing"
  const AUR_PAGE = 'https://aur.archlinux.org/packages/cloudflare-warp-bin'
  let warpManual = $state(false)
  let askThirdParty = $state(false)
  const IP_CHANGE = 'When WARP turns on or off your IP changes, so Discord calls and other connections may drop for a few seconds.'
  const warpSource = $derived(warp?.installed ? null : (warp?.source ?? null))
  const manualOnly = $derived(warpManual || warpSource?.kind === 'unsupported')
  function startWarpInstall() {
    if (warpSource?.kind === 'thirdParty') askThirdParty = true
    else if (!manualOnly) installWarp()
  }
  const loadWarp = async () => (warp = await api.warpStatus().catch(() => null))
  onMount(() => {
    const off = listen<{ stage: string; done: number; total: number }>('warp-install', (e) => (warpStep = e.payload))
    return () => void off.then((f) => f())
  })
  let uninstalling = $state(false)
  const warpStepText = $derived(
    warpStep ? `${stageText(warpStep.stage)}${warpStep.total > 0 ? ` · ${Math.floor((warpStep.done / warpStep.total) * 100)}%` : '…'}` : t('Installing…'),
  )
  const warpBusy = $derived(!!warpStep || !!warp?.installing || uninstalling)
  const warpState = $derived.by(() => {
    if (warpBusy) return 'busy'
    if (!warp) return 'loading'
    if (!warp.installed) return manualOnly ? 'manual' : 'missing'
    if (warp.protected) return 'active'
    return app.settings.hideIp ? 'ready' : 'idle'
  })
  const warpLabel = $derived(
    ({ busy: uninstalling ? t('Uninstalling…') : t('Installing…'), loading: '', manual: t('Not installed'), missing: t('Not installed'), active: t('Active'), ready: t('Ready'), idle: t('Installed') })[warpState],
  )
  const warpDetail = $derived(
    ({
      busy: uninstalling ? '' : warpStepText,
      loading: '…',
      manual: t(UNSUPPORTED),
      missing: t('Piuma installs it for you, for free. Your system asks for permission once.'),
      active: t('Servers see a Cloudflare address, not yours.'),
      ready: t('It turns on by itself when you start the game and off when you close it.'),
      idle: t('Not in use. Turn on Hide my IP to use it.'),
    })[warpState],
  )
  const gameStates = $derived(Object.values(app.games).map((g) => g.state).join())
  $effect(() => {
    void gameStates
    if (open === 'security') loadWarp()
  })

  async function uninstallWarp() {
    const ok = await askConfirm(t('Uninstall Cloudflare WARP from this computer? Hide my IP gets turned off, and other apps that use WARP stop working too.'), t('Uninstall'))
    if (!ok) return
    uninstalling = true
    try {
      await api.uninstallWarp()
      app.settings.hideIp = false
      saveSettings()
      notify(t('Cloudflare WARP uninstalled'))
    } catch (e) {
      notify(e)
    } finally {
      uninstalling = false
      await loadWarp()
    }
  }

  async function installWarp(thirdParty = false) {
    askThirdParty = false
    warpStep = { stage: 'Downloading Cloudflare WARP', done: 0, total: 0 }
    try {
      await api.installWarp(thirdParty)
    } catch (e) {
      if (String(e).includes(THIRD_PARTY)) askThirdParty = true
      else {
        if (String(e).includes(UNSUPPORTED)) warpManual = true
        notify(e)
      }
    } finally {
      warpStep = null
      await loadWarp()
    }
  }

  async function toggleHideIp(e: Event & { currentTarget: HTMLInputElement }) {
    const box = e.currentTarget
    if (!box.checked) {
      app.settings.hideIp = false
      saveSettings()
      return
    }
    box.checked = false
    const ok = await askConfirm(
      `${t('Hide my IP uses Cloudflare WARP, a free service by Cloudflare. By turning it on you accept the Cloudflare WARP terms of service and privacy policy.')} ${t(IP_CHANGE)}`,
      t('Accept'),
      false,
    )
    if (!ok) return
    app.settings.hideIp = true
    saveSettings()
    if (proxyForm.enabled) proxyForm.enabled = false
    if (!warp) await loadWarp()
    if (warp && !warp.installed && !warpBusy) startWarpInstall()
  }

  let showReset = $state(false)
  let resetting = $state(false)
  let chosen: Record<string, boolean> = $state(Object.fromEntries(options.map((o) => [o.key, true])))
  const allChosen = $derived(options.every((o) => chosen[o.key]))
  const anyChosen = $derived(options.some((o) => chosen[o.key]))

  async function doReset() {
    resetting = true
    try {
      await api.resetData(allChosen ? ['all'] : options.filter((o) => chosen[o.key]).map((o) => o.key))
      await api.restartApp()
    } catch (e) {
      notify(e)
      resetting = false
    }
  }
</script>

<svelte:window onkeydown={(e) => { if (e.key === 'Escape') { if (!resetting) showReset = false; askThirdParty = false } }} />

<div class="settings">
{#if open === null}
  <header class="top">
    <h1>{t('Settings')}</h1>
    <span class="about">{t('Version {v}', { v: __APP_VERSION__ })} · {t('Open source · GPL-3.0')}</span>
  </header>

  <section class="card">
    <div class="chead">
      <h2><NavIcon name="palette" size={18} bare />{t('Themes')}</h2>
      <button class="more" onclick={() => show('themes')}>{t('Colors')}<Icon name="chevron" size={14} /></button>
    </div>
    <div class="swatches">
      {#each PRESETS as p (p.id)}
        {@const c = previewOf(p.id)}
        {@const on = palette.preset === p.id && !palette.custom}
        <button class="swatch" class:on aria-pressed={on} onclick={() => choosePreset(p.id)}>
          <span class="demo" style:background={c.bg}>
            <span class="ink" style:background={c.text}></span>
            <span class="acc" style:background={c.accent}></span>
          </span>
          <span class="pn">{t(p.name)}</span>
        </button>
      {/each}
    </div>
    <div class="quick">
      <div class="q">
        <span class="ql">{t('Theme')}</span>
        <div class="seg" role="group" aria-label={t('Theme')}>
          {#each themes as th}
            <button aria-pressed={app.settings.theme === th.id} onclick={() => { app.settings.theme = th.id; saveSettings() }}>{th.label()}</button>
          {/each}
        </div>
      </div>
      <div class="q">
        <span class="ql">{t('Language')}</span>
        <Select value={i18n.lang} width="100%" label={t('Language')} onchange={(c) => changeLanguage(c)} options={LANGUAGES.map((l) => ({ value: l.code as string, label: l.name }))} />
      </div>
      <div class="q">
        <span class="ql">{t('Interface size')}</span>
        <Select
          bind:value={app.settings.uiScale}
          width="100%"
          label={t('Interface size')}
          onchange={saveSettings}
          options={[{ value: 'auto', label: t('Automatic') }, ...uiScales.map((s) => ({ value: s, label: `${s}%` }))]}
        />
      </div>
    </div>
  </section>

  <section class="card guard" class:safe={app.settings.hideIp || proxyForm.enabled}>
    <span class="big"><NavIcon name="lock" size={30} bare /></span>
    <div class="gtext">
      <h2>{t('Security')}</h2>
      <p>{t("Servers see a Cloudflare address instead of yours, so they can't find you or attack your connection.")}</p>
      {#if warpBusy}<p class="busy">{warpStepText}</p>{/if}
    </div>
    <div class="gact">
      <label class="hide">
        <span>{t('Hide my IP while playing')}</span>
        <span class="switch">
          <input type="checkbox" checked={app.settings.hideIp} onchange={toggleHideIp} aria-label={t('Hide my IP while playing')} />
          <span class="track"></span>
        </span>
      </label>
      <button class="more" onclick={() => show('security')}>Cloudflare WARP · {t('Custom proxy')}<Icon name="chevron" size={14} /></button>
    </div>
  </section>

  <div class="tiles">
    {#each cards as c (c.id)}
      <button class="tile" class:danger={c.danger} onclick={() => show(c.id)}>
        <span class="ti" style:background={c.color}><NavIcon name={c.icon} size={22} bare /></span>
        <span class="txt"><span class="tt">{c.title}</span><span class="ts">{c.sub}</span></span>
      </button>
    {/each}
  </div>
{:else}
<div class="pane">
  <SectionHead {title} back={parentTitle} onback={() => show(parent)} />

{#if open === 'themes'}
  <Themes />
{:else}
<div class="groups">
  {#if open === 'general'}
  <section class="group">
    <div class="item">
      <div class="txt">
        <div class="n">{t('Minimize while playing')}</div>
        <div class="d">{t('The launcher reappears when you close the game.')}</div>
      </div>
      <label class="switch">
        <input type="checkbox" bind:checked={app.settings.minimizeOnLaunch} onchange={saveSettings} aria-label={t('Minimize while playing')} />
        <span class="track"></span>
      </label>
    </div>
    <div class="item">
      <div class="txt">
        <div class="n">{t('Back up worlds automatically')}</div>
        <div class="d">{t('Before playing and before changing mods, only for worlds that changed. Keeps the last 5 automatic backups of each world; the ones you make yourself are never deleted.')}</div>
      </div>
      <label class="switch">
        <input type="checkbox" bind:checked={app.settings.autoBackup} onchange={saveSettings} aria-label={t('Back up worlds automatically')} />
        <span class="track"></span>
      </label>
    </div>
    <div class="item">
      <div class="txt">
        <div class="n">{t('Check for updates')}</div>
        <div class="d">{t('Looks on GitHub for a new version when the launcher starts.')}</div>
      </div>
      <label class="switch">
        <input type="checkbox" bind:checked={app.settings.checkUpdates} onchange={saveSettings} aria-label={t('Check for updates')} />
        <span class="track"></span>
      </label>
    </div>
  </section>
  {/if}

  {#if open === 'playtime'}
  <section class="group">
    <div class="item">
      <div class="txt">
        <div class="n">{t('Break reminder')}</div>
        <div class="d">{t('A notification when you have been playing for this long without closing the game.')}</div>
      </div>
      <Select
        bind:value={app.settings.breakReminderMinutes}
        width="190px"
        label={t('Break reminder')}
        onchange={saveSettings}
        options={minutes([30, 45, 60, 90, 120], app.settings.breakReminderMinutes)}
      />
    </div>
    <div class="item">
      <div class="txt">
        <div class="n">{t('Daily limit')}</div>
        <div class="d">{t('When you reach it you get a notification, and Play asks before starting again. The game is never closed for you.')}</div>
      </div>
      <Select
        bind:value={app.settings.dailyLimitMinutes}
        width="190px"
        label={t('Daily limit')}
        onchange={saveSettings}
        options={minutes([60, 90, 120, 180, 240, 360], app.settings.dailyLimitMinutes)}
      />
    </div>
  </section>
  {/if}

  {#if open === 'sync'}
  <section class="group">
    <div class="item">
      <div class="txt">
        <div class="n">{t('Share settings between instances')}</div>
        <div class="d">{t('Change an option in one instance and the others get it the next time they start. New instances start with your settings instead of the defaults.')}</div>
      </div>
      <label class="switch">
        <input type="checkbox" bind:checked={app.settings.syncOptions} onchange={saveSettings} aria-label={t('Share settings between instances')} />
        <span class="track"></span>
      </label>
    </div>
    {#if app.settings.syncOptions}
      <div class="kinds">
        {#each syncKinds as k}
          <label class="opt kind">
            <input type="checkbox" checked={app.settings.syncCategories.includes(k.key)} onchange={(e) => toggleSyncKind(k.key, e.currentTarget.checked)} />
            <span class="txt"><span class="n">{k.label()}</span><span class="d">{k.hint()}</span></span>
          </label>
        {/each}
        <p class="muted small">{t('Resource packs and per-instance choices are never touched. Versions before 1.13 share settings only among themselves.')}</p>
      </div>
    {/if}
  </section>
  {/if}

  {#if open === 'java'}
  <section class="group">
    <p class="muted small intro">{t('Install the Java you prefer. The default one is used whenever the game version allows it, otherwise the launcher picks a compatible one on its own.')}</p>

    <JavaRuntimes onchange={loadStorage} />
  </section>
  {/if}

  {#if open === 'privacy'}
  <section class="group">
    <div class="item">
      <div class="txt">
        <div class="n">{t('Discord Rich Presence')}</div>
        <div class="d">{t('Shows on your Discord profile that you are using PiumaLauncher, with your player name and whether you are in singleplayer or on a server.')}</div>
      </div>
      <label class="switch">
        <input type="checkbox" bind:checked={app.settings.discordPresence} onchange={saveSettings} aria-label={t('Discord Rich Presence')} />
        <span class="track"></span>
      </label>
    </div>
    <div class="item">
      <div class="txt">
        <div class="n">{t('Look up skins on Mojang')}</div>
        <div class="d">{t('Sends the player name you type to Mojang to show its skin. Turn off to use generated skins only.')}</div>
      </div>
      <label class="switch">
        <input type="checkbox" bind:checked={app.settings.lookupSkins} onchange={saveSettings} aria-label={t('Look up skins on Mojang')} />
        <span class="track"></span>
      </label>
    </div>
  </section>
  {/if}

  {#if open === 'security'}
  <div class="pair">
    <SectionCards cards={securityCards} onselect={(id) => show(id as Section)} />
  </div>
  {/if}

  {#if open === 'proxy'}
  <section class="group">
    <div class="item">
      <div class="txt">
        <div class="n">{t('Use my proxy while playing')}</div>
        <div class="d">{t("Only the game goes through your proxy. Servers see the proxy's address instead of yours.")}</div>
        {#if app.settings.hideIp && !proxyForm.enabled}<div class="d note">{t('Turns off Cloudflare WARP.')}</div>{/if}
      </div>
      <label class="switch">
        <input type="checkbox" checked={proxyForm.enabled} onchange={toggleProxy} aria-label={t('Use my proxy while playing')} />
        <span class="track"></span>
      </label>
    </div>

    <div class="item">
      <div class="txt"><div class="n">{t('Type')}</div></div>
      <Select
        bind:value={proxyForm.kind}
        width="190px"
        label={t('Type')}
        onchange={() => saveProxy()}
        options={[
          { value: 'socks5', label: 'SOCKS5' },
          { value: 'socks4', label: 'SOCKS4' },
          { value: 'http', label: 'HTTP' },
        ]}
      />
    </div>

    <div class="item">
      <div class="txt"><div class="n">{t('Server')}</div></div>
      <div class="fields">
        <input class="fhost" bind:value={proxyForm.host} onchange={() => saveProxy()} placeholder="proxy.example.net" aria-label={t('Address')} autocomplete="off" spellcheck="false" />
        <span class="colon">:</span>
        <input class="fport" type="number" min="1" max="65535" bind:value={proxyForm.port} onchange={() => saveProxy()} aria-label={t('Port')} />
      </div>
    </div>

    <div class="item">
      <div class="txt">
        <div class="n">{t('Login')}</div>
        <div class="d">{t('Only if your proxy asks for one.')}</div>
      </div>
      <div class="fields">
        <input class="fcred" bind:value={proxyForm.username} onchange={() => saveProxy()} placeholder={t('Username')} aria-label={t('Username')} autocomplete="off" spellcheck="false" />
        {#if proxyForm.kind !== 'socks4'}
          <input class="fcred" type="password" bind:value={proxyForm.password} onchange={() => saveProxy()} placeholder={t('Password')} aria-label={t('Password')} autocomplete="new-password" />
        {/if}
      </div>
    </div>

    <div class="item">
      <div class="txt">
        <div class="n warpname">
          {t('Connection')}
          {#if proxyTest?.ok}<span class="state on"><span class="dot"></span>{t('Works')}</span>{/if}
        </div>
        <div class="d" class:bad={proxyTest && !proxyTest.ok}>{proxyTesting ? t('Testing…') : (proxyTest?.text ?? t('Not tested yet.'))}</div>
      </div>
      <button class="ghost" onclick={testProxy} disabled={proxyTesting || !proxyForm.host.trim()}>{t('Test')}</button>
    </div>

    <p class="foot">{t("The proxy runs only while you play. If it stops answering, the game disconnects instead of using your real IP. Local worlds, servers on your home network and voice chat don't go through it. Use a free public proxy only if you trust whoever runs it.")}</p>
  </section>
  {/if}

  {#if open === 'warp'}
  <section class="group">
    <div class="item">
      <div class="txt">
        <div class="n">{t('Hide my IP while playing')}</div>
        <div class="d">{t("Servers see a Cloudflare address instead of yours, so they can't find you or attack your connection.")}</div>
        {#if proxyForm.enabled && !app.settings.hideIp}<div class="d note">{t('Turns off your custom proxy.')}</div>{/if}
      </div>
      <label class="switch">
        <input type="checkbox" checked={app.settings.hideIp} onchange={toggleHideIp} aria-label={t('Hide my IP while playing')} />
        <span class="track"></span>
      </label>
    </div>

    <div class="item">
      <div class="txt">
        <div class="n warpname">
          Cloudflare WARP
          {#if warpState !== 'loading'}<span class="state" class:on={warpState === 'active'}><span class="dot"></span>{warpLabel}</span>{/if}
        </div>
        <div class="d">{warpDetail}</div>
        {#if warpSource?.kind === 'distro' && warpState === 'missing'}
          <div class="d note">{t('From the {repo} repository: packaged by your distribution, not by Cloudflare.', { repo: warpSource.repo })}</div>
        {/if}
      </div>
      {#if warpState === 'busy'}
        <button disabled>{uninstalling ? t('Uninstalling…') : t('Installing…')}</button>
      {:else if warpState === 'manual'}
        <button onclick={() => api.openUrl('https://one.one.one.one/').catch(notify)}>{t('Download')}</button>
      {:else if warpState === 'missing'}
        <button onclick={startWarpInstall}>{t('Install')}</button>
      {:else if warp?.installed}
        <button class="ghost" onclick={uninstallWarp}>{t('Uninstall')}</button>
      {/if}
    </div>

    <p class="foot">
      {t("While it's on, the whole computer goes through WARP, and the game doesn't start without it. Switching it on or off can drop Discord calls for a few seconds, and some servers block VPN addresses.")}
      <button class="link" onclick={() => api.openUrl('https://www.cloudflare.com/application/terms/').catch(notify)}>{t('Cloudflare WARP terms')}</button>
      ·
      <button class="link" onclick={() => api.openUrl('https://www.cloudflare.com/application/privacypolicy/').catch(notify)}>{t('Cloudflare WARP privacy policy')}</button>
    </p>
  </section>
  {/if}

  {#if open === 'storage'}
  <section class="group">
    <div class="item">
      <div class="txt">
        <div class="n">{t('Data folder')}</div>
        <div class="d path">{storage?.root ?? '…'}</div>
      </div>
      <button onclick={() => api.openDataDir().catch(notify)}>{t('Open folder')}</button>
    </div>

    {#if storage}
      <div class="usage">
        {#each storage.items.filter((i) => i.bytes > 0) as it}
          <div class="u"><span>{label(it.key)}</span><span class="muted">{formatBytes(it.bytes)}</span></div>
        {/each}
        <div class="u tot"><span>{t('Total')}</span><span>{formatBytes(total)}</span></div>
      </div>

      <div class="rt">
        <div class="n">{t('Java runtimes')}</div>
        {#each storage.runtimes as r (r.name)}
          <div class="item slim">
            <div class="txt"><div class="n">{r.name}</div><div class="d">{formatBytes(r.bytes)}</div></div>
            <button class="ghost" onclick={() => deleteRuntime(r.name)}>{t('Delete')}</button>
          </div>
        {:else}
          <p class="muted small">{t('No Java downloaded yet.')}</p>
        {/each}
      </div>
    {/if}
  </section>
  {/if}

  {#if open === 'help'}
  <section class="group">
    <div class="item">
      <div class="txt">
        <div class="n">{t('Copy diagnostics')}</div>
        <div class="d">{t('Copies the launcher version, your system, your instances and the recent launcher log, ready to paste into a bug report. Account tokens are never included.')}</div>
      </div>
      <button onclick={copyDiagnostics}>{copied ? t('Copied') : t('Copy')}</button>
    </div>
    <div class="item">
      <div class="txt">
        <div class="n">{t('Launcher log')}</div>
        <div class="d">{t('What the launcher did on each launch, with any errors.')}</div>
      </div>
      <button onclick={() => api.openLogs().catch(notify)}>{t('Open folder')}</button>
    </div>
    <div class="item">
      <div class="txt">
        <div class="n">{t('Live console')}</div>
        <div class="d">{t('Opens a separate window with the live game log every time you play. Turned off, nothing runs and nothing is stored. Takes effect from the next launch.')}</div>
      </div>
      <label class="switch">
        <input type="checkbox" bind:checked={app.settings.liveConsole} onchange={saveSettings} aria-label={t('Live console')} />
        <span class="track"></span>
      </label>
    </div>
  </section>
  {/if}

  {#if open === 'reset'}
  <section class="group danger">
    <div class="item">
      <div class="txt"><div class="d">{t('Delete launcher data. After a restart, the launcher starts as if it were new.')}</div></div>
      <button class="danger-btn" onclick={() => (showReset = true)}>{t('Reset…')}</button>
    </div>
  </section>
  {/if}
</div>
{/if}
</div>
{/if}
</div>

{#if askThirdParty}
  <div class="backdrop" role="presentation" onclick={() => (askThirdParty = false)}></div>
  <div class="modal" role="dialog" aria-modal="true" aria-labelledby="aur-title">
    <h1 id="aur-title">{t('Package by an independent maintainer')}</h1>
    <p class="muted">{t("Cloudflare doesn't publish WARP for your system, and it isn't in your system's repositories. On the AUR there is cloudflare-warp-bin, made by an independent maintainer, not by Cloudflare or by Piuma. It repackages the official Cloudflare download, but it installs with administrator rights.")}</p>
    <button class="ghost sel" onclick={() => api.openUrl(AUR_PAGE).catch(notify)}>{t('View the package')} ↗</button>
    <p class="warn small">{t('Install it only if you trust it.')}</p>
    <div class="row end">
      <button class="ghost" onclick={() => (askThirdParty = false)}>{t('Cancel')}</button>
      <button class="primary" onclick={() => installWarp(true)}>{t('Install')}</button>
    </div>
  </div>
{/if}

{#if showReset}
  <div class="backdrop" role="presentation" onclick={() => !resetting && (showReset = false)}></div>
  <div class="modal" role="dialog" aria-modal="true" aria-labelledby="reset-title">
    <h1 id="reset-title">{t('Reset the launcher')}</h1>
    <p class="muted">{t('Choose what to delete. The launcher restarts afterwards.')}</p>

    <div class="opts">
      {#each options as o}
        <label class="opt"><input type="checkbox" bind:checked={chosen[o.key]} disabled={resetting} />{o.label()}</label>
      {/each}
      <button class="ghost sel" onclick={() => options.forEach((o) => (chosen[o.key] = !allChosen))} disabled={resetting}>{t('Select all')}</button>
    </div>

    <p class="warn small">{t("This can't be undone. Worlds inside the instances are deleted too.")}</p>
    <div class="row end">
      <button class="ghost" onclick={() => (showReset = false)} disabled={resetting}>{t('Cancel')}</button>
      <button class="danger-btn solid" onclick={doReset} disabled={resetting || !anyChosen}>{resetting ? t('Deleting…') : t('Delete and restart')}</button>
    </div>
  </div>
{/if}

<style>
  .settings { display: grid; grid-template-columns: minmax(0, 1fr); gap: 12px; width: 100%; max-width: 1080px; margin-inline: auto; }
  .top { display: flex; align-items: baseline; justify-content: space-between; flex-wrap: wrap; gap: 6px 16px; }
  .about { font-size: 12px; color: var(--faint); }
  h2 { display: flex; align-items: center; gap: 9px; margin: 0; font-size: 16px; font-weight: 800; color: var(--text); }
  .card { display: grid; grid-template-columns: minmax(0, 1fr); gap: 14px; padding: 18px; background: var(--surface); border-radius: 6px; }
  .chead { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
  .more { display: inline-flex; align-items: center; justify-content: center; gap: 6px; font-size: 13px; font-weight: 600; }
  .swatches { display: grid; grid-template-columns: repeat(auto-fill, minmax(100px, 1fr)); gap: 8px; }
  .swatch { display: grid; grid-template-columns: minmax(0, 1fr); gap: 6px; padding: 5px; background: transparent; border: 2px solid transparent; }
  .swatch.on { border-color: var(--text); }
  .demo { display: grid; align-content: end; justify-items: start; gap: 5px; height: 54px; padding: 8px; border-radius: 4px; box-shadow: inset 0 0 0 1px rgba(128, 128, 128, 0.28); }
  .ink { width: 55%; height: 4px; border-radius: 1px; }
  .acc { width: 100%; height: 14px; border-radius: 2px; }
  .pn { font-size: 11.5px; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .quick { display: grid; grid-template-columns: repeat(auto-fit, minmax(210px, 1fr)); gap: 12px; }
  .q { display: grid; align-content: start; justify-items: start; gap: 6px; min-width: 0; }
  .ql { font-size: 12.5px; color: var(--muted); }

  .guard { grid-template-columns: auto minmax(0, 1fr) auto; align-items: center; gap: 18px; }
  .big { display: grid; place-items: center; width: 64px; height: 64px; border-radius: 6px; background: #c2373c; color: #fff; }
  .safe .big { background: #3f9142; }
  .gtext { display: grid; gap: 4px; min-width: 0; }
  .gtext p { margin: 0; max-width: 460px; font-size: 13px; line-height: 1.45; color: var(--muted); }
  .gtext .busy { color: var(--text); }
  .gact { display: grid; justify-items: stretch; gap: 10px; }
  .hide { display: flex; flex-direction: row; align-items: center; justify-content: space-between; gap: 14px; margin: 0; font-size: 13.5px; font-weight: 700; color: var(--text); }

  .tiles { display: grid; grid-template-columns: repeat(auto-fill, minmax(240px, 1fr)); gap: 12px; }
  .tile { display: flex; align-items: flex-start; gap: 14px; min-width: 0; padding: 16px; text-align: left; background: var(--surface); }
  .tile:hover:not(:disabled) { background: var(--surface-2); }
  .ti { display: grid; place-items: center; width: 46px; height: 46px; flex: none; border-radius: 6px; color: #fff; box-shadow: inset 0 -4px 0 rgba(0, 0, 0, 0.25); }
  .tile .txt { display: grid; gap: 3px; min-width: 0; }
  .tt { font-size: 15px; font-weight: 800; }
  .ts { font-size: 12.5px; line-height: 1.45; color: var(--muted); }
  .tile.danger .tt { color: #e5484d; }
  .pane { display: grid; align-content: start; gap: 14px; min-width: 0; max-width: 820px; }
  @media (max-width: 900px) { .guard { grid-template-columns: auto minmax(0, 1fr); } .gact { grid-column: 1 / -1; } }
  .groups { display: grid; gap: 34px; max-width: 820px; }
  .intro { margin-bottom: 4px; }
  .item { display: flex; align-items: center; justify-content: space-between; gap: 24px; padding: 16px 0; border-bottom: 1px solid var(--line); }
  .item.slim { padding: 10px 0; }
  .txt { min-width: 0; }
  .n { font-weight: 500; }
  .d { margin-top: 2px; color: var(--muted); font-size: 13px; line-height: 1.45; max-width: 520px; }
  .path { font-family: inherit; font-size: 12px; word-break: break-all; }
  .usage { display: grid; gap: 2px; padding: 14px 0; border-bottom: 1px solid var(--line); }
  .u { display: flex; justify-content: space-between; font-size: 14px; padding: 3px 0; }
  .u.tot { margin-top: 6px; padding-top: 10px; border-top: 1px solid var(--line); font-weight: 600; }
  .rt { padding-top: 16px; }
  .danger-btn { color: #e5484d; border-color: rgba(229, 72, 77, 0.55); }
  .danger-btn:hover:not(:disabled) { background: rgba(229, 72, 77, 0.12); border-color: #e5484d; }
  .danger-btn.solid { background: #e5484d; border-color: #e5484d; color: #fff; font-weight: 600; }
  .danger-btn.solid:hover:not(:disabled) { background: #d23c41; border-color: #d23c41; }
  .danger-btn.solid:disabled { background: var(--surface-2); border-color: var(--line); color: var(--faint); }

  .backdrop { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.62); z-index: 20; animation: fade 200ms ease both; }
  @keyframes fade { from { opacity: 0; } }
  .modal { position: fixed; z-index: 21; top: 50%; left: 50%; transform: translate(-50%, -50%); width: min(520px, calc(100vw - 32px)); max-height: calc(100vh - 32px); overflow: auto; display: grid; gap: 16px; padding: 28px; background: var(--surface); border: 1px solid var(--line-strong); border-radius: 6px; box-shadow: 0 30px 90px rgba(0, 0, 0, 0.55); animation: pop 260ms var(--spring) both; }
  .modal h1 { font-size: 22px; }
  .opts { display: grid; gap: 10px; }
  .kinds { display: grid; gap: 12px; padding: 14px 0; border-bottom: 1px solid var(--line); }
  .kind { align-items: flex-start; }
  .kind .txt { display: grid; gap: 2px; }
  .kind input { margin-top: 3px; }
  .opt { display: flex; flex-direction: row; align-items: center; gap: 12px; color: var(--text); font-size: 14px; }
  .sel { justify-self: start; padding-left: 0; }
  .fields { display: flex; align-items: center; gap: 8px; flex-shrink: 0; }
  .fhost { width: 220px; }
  .fport { width: 88px; }
  .fcred { width: 150px; }
  .colon { color: var(--faint); }
  .d.bad { color: #e5484d; }
  .foot { margin: 18px 0 0; max-width: 620px; font-size: 12.5px; line-height: 1.6; color: var(--faint); }
  .foot .link { font-size: 12.5px; }
  .note { margin-top: 6px; font-size: 12.5px; color: var(--faint); }
  .warpname { display: flex; align-items: center; gap: 10px; }
  .state { display: inline-flex; align-items: center; gap: 6px; font-size: 12.5px; font-weight: 400; color: var(--muted); }
  .state .dot { width: 6px; height: 6px; border-radius: 50%; background: var(--faint); }
  .state.on { color: var(--text); }
  .state.on .dot { background: #3ecf6e; }
  .link { padding: 0; border: 0; background: transparent; color: var(--muted); font-size: 12.5px; }
  .link:hover:not(:disabled) { background: transparent; color: var(--text); text-decoration: underline; }
  .warn { color: var(--text); background: var(--surface-2); border-radius: 5px; padding: 10px 14px; }
  .end { justify-content: flex-end; }
  @keyframes pop { from { opacity: 0; transform: translate(-50%, -48%) scale(0.97); } }
</style>
