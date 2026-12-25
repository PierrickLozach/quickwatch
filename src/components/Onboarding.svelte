<script lang="ts">
	import { app } from '../lib/app.svelte';
	import { LANGUAGES, regionName } from '../lib/i18n';
	import { availableIn, BUILTIN, defaultProviderState } from '../lib/providers';
	import { COUNTRIES } from '../lib/countries';
	import ProviderIcon from './ProviderIcon.svelte';

	let step = $state(0);
	let selected = $state(new Set(app.providerState.enabled));

	const offered = $derived(BUILTIN.filter((p) => availableIn(p, app.settings.country)));

	function setCountry(country: string) {
		app.settings.country = country;
		selected = new Set(defaultProviderState(country).enabled);
	}

	function toggle(id: string) {
		const next = new Set(selected);
		next.has(id) ? next.delete(id) : next.add(id);
		selected = next;
	}

	async function finish() {
		app.providerState.enabled = BUILTIN.map((p) => p.id).filter((id) => selected.has(id));
		app.settings.onboarded = true;
		await app.saveProviders();
		await app.saveSettings();
		app.view = { name: 'home' };
	}
</script>

<div class="onboarding">
	<div class="box card">
		<img src="/icon.png" alt="" width="64" height="64" />
		{#if step === 0}
			<h1>{app.t('onboarding.welcome')}</h1>
			<p class="muted">{app.t('onboarding.intro')}</p>
			<label>
				<span>{app.t('settings.language')}</span>
				<select bind:value={app.settings.language}>
					<option value="auto">{app.t('settings.languageAuto')}</option>
					{#each LANGUAGES as lang}<option value={lang.code}>{lang.name}</option>{/each}
				</select>
			</label>
			<label>
				<span>{app.t('settings.country')}</span>
				<select value={app.settings.country} onchange={(e) => setCountry((e.target as HTMLSelectElement).value)}>
					{#each COUNTRIES as code}<option value={code}>{regionName(app.lang, code)}</option>{/each}
				</select>
			</label>
			<div class="actions"><button class="primary" onclick={() => (step = 1)}>{app.t('common.next')}</button></div>
		{:else}
			<h1>{app.t('onboarding.services')}</h1>
			<p class="muted">{app.t('onboarding.servicesHint')}</p>
			<div class="grid">
				{#each offered as provider (provider.id)}
					<button class="svc" class:on={selected.has(provider.id)} onclick={() => toggle(provider.id)} aria-pressed={selected.has(provider.id)}>
						<ProviderIcon {provider} size={28} />
						<span>{provider.name}</span>
						<span class="check">{selected.has(provider.id) ? '✓' : ''}</span>
					</button>
				{/each}
			</div>
			<p class="faint small">{app.t('onboarding.signIn')}</p>
			<div class="actions">
				<button class="ghost" onclick={() => (step = 0)}>{app.t('common.back')}</button>
				<button class="primary" onclick={finish} disabled={!selected.size}>{app.t('onboarding.start')}</button>
			</div>
		{/if}
	</div>
</div>

<style>
	.onboarding {
		height: 100%;
		display: grid;
		place-items: center;
		overflow-y: auto;
		padding: 30px;
		background: radial-gradient(circle at 30% 20%, #2a1f4a, var(--bg) 60%);
	}
	.box {
		width: min(640px, 100%);
		padding: 30px;
		display: flex;
		flex-direction: column;
		gap: 14px;
	}
	label {
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	label span {
		color: var(--fg-2);
		font-size: 13px;
	}
	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(180px, 1fr));
		gap: 8px;
	}
	.svc {
		display: flex;
		align-items: center;
		gap: 10px;
		text-align: left;
	}
	.svc.on {
		border-color: var(--accent);
		background: #2a1830;
	}
	.check {
		margin-left: auto;
		color: var(--accent);
	}
	.actions {
		display: flex;
		justify-content: flex-end;
		gap: 10px;
		margin-top: 8px;
	}
	.small {
		font-size: 12px;
	}
</style>
