<script lang="ts">
	import { onMount } from 'svelte';
	import { api } from '../lib/api';
	import { app } from '../lib/app.svelte';
	import { languageName, LANGUAGES, regionName } from '../lib/i18n';
	import { COUNTRIES } from '../lib/countries';
	import { availableIn, customProvider } from '../lib/providers';
	import ProviderIcon from './ProviderIcon.svelte';
	import DisplaySettings from './DisplaySettings.svelte';

	let { tab: initialTab }: { tab?: string } = $props();
	let tab = $state('general');
	$effect(() => {
		tab = initialTab ?? 'general';
	});

	const tabs = ['general', 'services', 'display', 'recommendations', 'about'];

	let customName = $state('');
	let customUrl = $state('');
	let customSearch = $state('');
	let customError = $state<string | null>(null);

	onMount(() => {
		api.updateStatus().then((s) => (app.update = s)).catch(() => {});
	});

	async function saveGeneral() {
		await app.saveSettings();
	}

	/** Playback options need the services to reload (sign-ins are kept). */
	async function savePlayback() {
		await app.saveSettings(true);
	}

	// VPN / proxy per service
	let proxyService = $state('');
	let proxyValue = $state('');
	let proxyResult = $state('');
	let proxyBusy = $state(false);
	const proxied = $derived(Object.entries(app.settings.native.proxies ?? {}));
	async function testProxy() {
		proxyBusy = true;
		proxyResult = '';
		try {
			const r = await api.proxyTest(proxyValue.trim());
			proxyResult = app.t('vpn.ok', { ip: r.ip, country: r.country });
		} catch (e) {
			proxyResult = String(e);
		} finally {
			proxyBusy = false;
		}
	}
	async function saveProxy() {
		if (!proxyService || !proxyValue.trim()) return;
		app.settings.native.proxies = { ...(app.settings.native.proxies ?? {}), [proxyService]: proxyValue.trim() };
		await savePlayback();
		proxyValue = '';
		proxyResult = '';
	}
	async function removeProxy(id: string) {
		const next = { ...(app.settings.native.proxies ?? {}) };
		delete next[id];
		app.settings.native.proxies = next;
		await savePlayback();
	}

	function toggleAds(id: string) {
		const except = new Set(app.settings.native.blockAdsExcept);
		if (except.has(id)) except.delete(id);
		else except.add(id);
		app.settings.native.blockAdsExcept = [...except];
		savePlayback();
	}

	function toggleProvider(id: string) {
		const enabled = new Set(app.providerState.enabled);
		if (enabled.has(id)) {
			enabled.delete(id);
			api.close(id).catch(() => {});
		} else {
			enabled.add(id);
		}
		app.providerState.enabled = app.providers.map((p) => p.id).filter((pid) => enabled.has(pid));
		app.saveProviders();
	}

	function move(id: string, delta: number) {
		const order = app.providers.map((p) => p.id);
		const index = order.indexOf(id);
		const target = index + delta;
		if (index < 0 || target < 0 || target >= order.length) return;
		[order[index], order[target]] = [order[target], order[index]];
		app.providerState.order = order;
		app.providerState.enabled = order.filter((pid) => app.providerState.enabled.includes(pid));
		app.saveProviders();
	}

	function addCustom() {
		customError = null;
		try {
			const provider = customProvider(customName, customUrl, customSearch.trim() || null);
			if (app.providers.some((p) => p.id === provider.id)) throw new Error('exists');
			app.providerState.custom = [...app.providerState.custom, provider];
			app.providerState.enabled = [...app.providerState.enabled, provider.id];
			app.providerState.order = [...app.providerState.order, provider.id];
			app.saveProviders();
			customName = customUrl = customSearch = '';
		} catch (error) {
			const code = String((error as Error).message);
			customError = app.t(code === 'search' ? 'services.badSearch' : code === 'exists' ? 'services.exists' : 'services.badUrl');
		}
	}

	function removeCustom(id: string) {
		api.close(id).catch(() => {});
		app.providerState.custom = app.providerState.custom.filter((p) => p.id !== id);
		app.providerState.enabled = app.providerState.enabled.filter((p) => p !== id);
		app.providerState.order = app.providerState.order.filter((p) => p !== id);
		app.saveProviders();
	}

	function toggleSocialLanguage(code: string) {
		const list = new Set(app.settings.recommendations.socialLanguages);
		list.has(code) ? list.delete(code) : list.add(code);
		app.settings.recommendations.socialLanguages = LANGUAGES.map((l) => l.code).filter((c) => list.has(c));
		app.saveSettings();
	}

	const status = $derived(app.update);
	const lastCheck = $derived(status?.lastCheck ? new Date(status.lastCheck).toLocaleString(app.lang) : null);
</script>

<div class="page">
	<h1>{app.t('nav.settings')}</h1>
	<div class="tabs" role="tablist">
		{#each tabs as name}
			<button role="tab" aria-selected={tab === name} class:on={tab === name} onclick={() => (tab = name)}>{app.t(`settings.tab.${name}`)}</button>
		{/each}
	</div>

	{#if tab === 'general'}
		<div class="card form">
			<label>
				<span>{app.t('settings.language')}</span>
				<select bind:value={app.settings.language} onchange={saveGeneral}>
					<option value="auto">{app.t('settings.languageAuto')}</option>
					{#each LANGUAGES as lang}<option value={lang.code}>{lang.name}</option>{/each}
				</select>
			</label>
			<label>
				<span>{app.t('settings.country')}</span>
				<select bind:value={app.settings.country} onchange={saveGeneral}>
					{#each COUNTRIES as code}<option value={code}>{regionName(app.lang, code)}</option>{/each}
				</select>
				<small class="faint">{app.t('settings.countryHint')}</small>
			</label>
			<label class="check">
				<input type="checkbox" bind:checked={app.settings.native.keepAwake} onchange={saveGeneral} />
				<span>{app.t('settings.keepAwake')}</span>
			</label>
			<label class="check">
				<input type="checkbox" bind:checked={app.settings.showRentals} onchange={saveGeneral} />
				<span>{app.t('settings.showRentals')}</span>
			</label>
		</div>

		<h3 class="section">{app.t('settings.playback')}</h3>
		<div class="card form">
			<label class="check">
				<input type="checkbox" bind:checked={app.settings.native.keepPlaying} onchange={savePlayback} />
				<span>{app.t('settings.keepPlaying')}</span>
			</label>
			<small class="faint">{app.t('settings.keepPlayingHint')}</small>
			<label class="check">
				<input type="checkbox" bind:checked={app.settings.native.blockAds} onchange={savePlayback} />
				<span>{app.t('settings.blockAds')}</span>
			</label>
			<small class="faint">{app.t('settings.blockAdsHint', { n: app.info.adblockDomains.toLocaleString(app.lang) })}</small>
		</div>

		<h3 class="section">{app.t('settings.updates')}</h3>
		<div class="card form">
			<label class="check">
				<input type="checkbox" bind:checked={app.settings.native.autoUpdate} onchange={saveGeneral} />
				<span>{app.t('settings.autoUpdate')}</span>
			</label>
			<small class="faint">{app.t('settings.autoUpdateHint')}</small>
			{#if app.info.updateNeedsPassword}<small class="error">{app.t('settings.macLocation')}</small>{/if}
			<div class="row">
				<span>{app.t('settings.version', { version: app.info.version })}</span>
				{#if status}
					<span class="pill" class:ok={status.phase === 'upToDate' || status.phase === 'installed'} class:bad={status.phase === 'error'}>
						{app.t(`update.phase.${status.phase}`, { version: status.available ?? '' })}
					</span>
				{/if}
				<span class="spacer"></span>
				<button onclick={() => api.updateCheck().then((s) => (app.update = s))} disabled={status?.phase === 'checking' || status?.phase === 'downloading'}>
					{app.t('settings.checkNow')}
				</button>
			</div>
			{#if status?.error}<small class="error">{status.error}</small>{/if}
			{#if lastCheck}<small class="faint">{app.t('settings.lastCheck', { when: lastCheck })}</small>{/if}
		</div>
	{:else if tab === 'services'}
		<p class="muted">{app.t('services.intro')}</p>
		<div class="card list">
			{#each app.providers as provider, index (provider.id)}
				{@const on = app.enabledIds.has(provider.id)}
				<div class="svc" class:off={!on}>
					<input type="checkbox" checked={on} onchange={() => toggleProvider(provider.id)} aria-label={provider.name} />
					<ProviderIcon {provider} size={24} />
					<div class="grow">
						<strong>{provider.name}</strong>
						<div class="faint small">
							{provider.hosts[0]}
							{#if !availableIn(provider, app.settings.country)} · {app.t('services.notInCountry')}{/if}
							{#if provider.cw} · {app.t('services.importsRow')}{/if}
						</div>
					</div>
					{#if app.settings.native.blockAds && on}
						<label class="ads" title={app.t('services.blockAdsHint')}>
							<input
								type="checkbox"
								checked={!app.settings.native.blockAdsExcept.includes(provider.id)}
								onchange={() => toggleAds(provider.id)}
							/>
							<span class="small">{app.t('services.blockAds')}</span>
						</label>
					{/if}
					<button class="ghost" onclick={() => move(provider.id, -1)} disabled={index === 0} aria-label="↑">↑</button>
					<button class="ghost" onclick={() => move(provider.id, 1)} disabled={index === app.providers.length - 1} aria-label="↓">↓</button>
					{#if provider.custom}<button class="ghost" onclick={() => removeCustom(provider.id)}>{app.t('common.remove')}</button>{/if}
				</div>
			{/each}
		</div>
		<h3 class="section">{app.t('vpn.title')}</h3>
		<div class="card form">
			<p class="muted small">{app.t('vpn.intro')}</p>
			{#each proxied as [id, value] (id)}
				<div class="row">
					<strong>{app.provider(id)?.name ?? id}</strong>
					<code class="small">{value}</code>
					<span class="spacer"></span>
					<button class="ghost small" onclick={() => removeProxy(id)}>{app.t('common.remove')}</button>
				</div>
			{/each}
			<div class="row wrap">
				<select bind:value={proxyService} aria-label={app.t('vpn.service')}>
					<option value="">{app.t('vpn.service')}</option>
					{#each app.enabled as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
				</select>
				<input type="text" bind:value={proxyValue} placeholder="socks5://127.0.0.1:40000" aria-label={app.t('vpn.address')} />
				<button onclick={testProxy} disabled={!proxyValue.trim() || proxyBusy}>{proxyBusy ? app.t('common.loading') : app.t('vpn.test')}</button>
				<button class="primary" onclick={saveProxy} disabled={!proxyService || !proxyValue.trim()}>{app.t('vpn.use')}</button>
			</div>
			{#if proxyResult}<small>{proxyResult}</small>{/if}
			<details>
				<summary class="small">{app.t('vpn.freeTitle')}</summary>
				<ul class="small free">
					<li>{app.t('vpn.warp')}</li>
					<li>{app.t('vpn.proton')}</li>
					<li>{app.t('vpn.own')}</li>
				</ul>
			</details>
			<small class="faint">{app.t('vpn.note')}</small>
		</div>

		<h3 class="section">{app.t('services.addCustom')}</h3>
		<div class="card form">
			<label><span>{app.t('services.name')}</span><input type="text" bind:value={customName} placeholder="Molotov" /></label>
			<label><span>{app.t('services.url')}</span><input type="url" bind:value={customUrl} placeholder="https://www.molotov.tv/" /></label>
			<label>
				<span>{app.t('services.searchUrl')}</span>
				<input type="url" bind:value={customSearch} placeholder="https://example.com/search?q={'{query}'}" />
			</label>
			{#if customError}<small class="error">{customError}</small>{/if}
			<div><button class="primary" onclick={addCustom} disabled={!customUrl.trim()}>{app.t('services.add')}</button></div>
		</div>
	{:else if tab === 'display'}
		<DisplaySettings />
	{:else if tab === 'recommendations'}
		<div class="card form">
			<label class="check">
				<input type="checkbox" bind:checked={app.settings.recommendations.timeAware} onchange={() => app.saveSettings()} />
				<span>{app.t('settings.timeAware')}</span>
			</label>
			<small class="faint">{app.t('settings.timeAwareHint')}</small>
			<label class="check">
				<input type="checkbox" bind:checked={app.settings.recommendations.social} onchange={() => app.saveSettings()} />
				<span>{app.t('settings.social')}</span>
			</label>
			<small class="faint">{app.t('settings.socialHint')}</small>
			<div>
				<span class="muted">{app.t('settings.socialLanguages')}</span>
				<div class="langs">
					{#each LANGUAGES as lang}
						<label class="check">
							<input
								type="checkbox"
								checked={app.settings.recommendations.socialLanguages.length
									? app.settings.recommendations.socialLanguages.includes(lang.code)
									: lang.code === app.lang}
								onchange={() => toggleSocialLanguage(lang.code)}
							/>
							<span>{languageName(app.lang, lang.code)}</span>
						</label>
					{/each}
				</div>
			</div>
			<div><button onclick={() => app.refreshCommunity(true)} disabled={app.communityLoading}>{app.t('community.refreshNow')}</button></div>
		</div>
	{:else if tab === 'about'}
		<div class="card form">
			<p><strong>Quickwatch {app.info.version}</strong> · {app.info.platform} {app.info.arch} · {app.info.webview}</p>
			<p class="muted">{app.t('about.based')}</p>
			<p class="muted">{app.t('about.data')}</p>
			<p class="muted">{app.t('about.privacy')}</p>
			<p class="faint small">GPL-3.0-or-later · © 2026 Pierrick Lozach · Wianu © Tim Wehrle</p>
		</div>
	{/if}
</div>

<style>
	.tabs {
		display: flex;
		gap: 4px;
		margin: 14px 0 20px;
		border-bottom: 1px solid var(--line);
	}
	.tabs button {
		background: transparent;
		border: 0;
		border-bottom: 2px solid transparent;
		border-radius: 0;
		color: var(--fg-2);
		padding: 10px 14px;
	}
	.tabs button.on {
		color: var(--fg);
		border-bottom-color: var(--accent);
	}
	.form {
		display: flex;
		flex-direction: column;
		gap: 14px;
		max-width: 760px;
	}
	label {
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	label > span {
		color: var(--fg-2);
		font-size: 13px;
	}
	label.check {
		flex-direction: row;
		align-items: center;
		gap: 10px;
	}
	label.check > span {
		color: var(--fg);
		font-size: 14px;
	}
	.section {
		margin: 26px 0 10px;
	}
	.list {
		max-width: 760px;
		padding: 6px;
	}
	.svc {
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 8px 10px;
		border-radius: 8px;
	}
	.svc:hover {
		background: var(--bg-3);
	}
	.svc.off {
		opacity: 0.6;
	}
	.grow {
		flex: 1;
	}
	.small {
		font-size: 12px;
	}
	.error {
		color: var(--bad);
	}
	.langs {
		display: flex;
		flex-wrap: wrap;
		gap: 8px 18px;
		margin-top: 8px;
	}
	.ads {
		display: flex;
		align-items: center;
		gap: 4px;
		white-space: nowrap;
	}
	.wrap {
		flex-wrap: wrap;
	}
	.wrap input {
		flex: 1;
		min-width: 220px;
	}
	.free {
		margin: 6px 0 0;
		padding-left: 18px;
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
</style>
