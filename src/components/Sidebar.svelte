<script lang="ts">
	import { app } from '../lib/app.svelte';
	import ProviderIcon from './ProviderIcon.svelte';

	let { onsearch }: { onsearch: () => void } = $props();

	const nav = [
		{ name: 'home', icon: '⌂', label: 'nav.home' },
		{ name: 'community', icon: '✦', label: 'nav.community' },
		{ name: 'sources', icon: '▤', label: 'nav.sources' },
		{ name: 'history', icon: '◷', label: 'nav.history' },
		{ name: 'settings', icon: '⚙', label: 'nav.settings' }
	] as const;

	const isMac = $derived(app.info.platform === 'macos');
</script>

<aside>
	<div class="brand" class:mac={isMac}>
		<img src="/icon.png" alt="" width="26" height="26" />
		<span>Quickwatch</span>
	</div>

	<button class="search" onclick={onsearch} aria-label={app.t('search.placeholder')}>
		<span>⌕</span>
		<span class="text">{app.t('search.short')}</span>
		<kbd>{isMac ? '⌘' : 'Ctrl'} K</kbd>
	</button>

	<nav>
		{#each nav as item}
			<button
				class="nav ghost"
				class:active={app.view.name === item.name}
				onclick={() => app.go({ name: item.name } as never)}
			>
				<span class="glyph">{item.icon}</span>{app.t(item.label)}
			</button>
		{/each}
	</nav>

	<h4>{app.t('nav.services')}</h4>
	<div class="services">
		{#each app.enabled as provider (provider.id)}
			<button
				class="nav ghost"
				class:active={app.view.name === 'provider' && app.activeProvider === provider.id}
				onclick={() => app.openProvider(provider)}
				title={provider.name}
			>
				<ProviderIcon {provider} size={20} />
				<span class="name">{provider.name}</span>
				{#if app.playing[provider.id]}<span class="live" aria-label={app.t('provider.playing')}>●</span>{/if}
			</button>
		{/each}
		<button class="nav ghost add" onclick={() => app.go({ name: 'settings', tab: 'services' })}>
			<span class="glyph">＋</span>{app.t('nav.addServices')}
		</button>
	</div>
</aside>

<style>
	aside {
		background: var(--bg-2);
		border-right: 1px solid var(--line);
		display: flex;
		flex-direction: column;
		padding: 14px 10px;
		gap: 4px;
		overflow-y: auto;
	}
	.brand {
		display: flex;
		align-items: center;
		gap: 10px;
		font-weight: 700;
		font-size: 16px;
		padding: 4px 8px 12px;
	}
	.brand.mac {
		padding-top: 6px;
	}
	.search {
		display: flex;
		align-items: center;
		gap: 8px;
		margin-bottom: 10px;
		background: var(--bg);
		color: var(--fg-3);
		text-align: left;
	}
	.search .text {
		flex: 1;
	}
	kbd {
		font-family: inherit;
		font-size: 11px;
		border: 1px solid var(--line);
		border-radius: 5px;
		padding: 1px 5px;
	}
	nav,
	.services {
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.nav {
		display: flex;
		align-items: center;
		gap: 10px;
		text-align: left;
		padding: 8px 10px;
		color: var(--fg-2);
	}
	.nav.active {
		background: var(--bg-3);
		color: var(--fg);
	}
	.glyph {
		width: 20px;
		text-align: center;
		font-size: 15px;
	}
	.name {
		flex: 1;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.live {
		color: var(--accent);
		font-size: 10px;
	}
	.add {
		color: var(--fg-3);
	}
	h4 {
		margin: 16px 10px 6px;
		font-size: 11px;
		text-transform: uppercase;
		letter-spacing: 0.08em;
		color: var(--fg-3);
	}
</style>
