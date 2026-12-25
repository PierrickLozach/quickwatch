<script lang="ts">
	import { onMount } from 'svelte';
	import { api } from '../lib/api';
	import { app } from '../lib/app.svelte';
	import ProviderIcon from './ProviderIcon.svelte';

	let { id }: { id: string } = $props();
	let area: HTMLDivElement | undefined = $state();
	const provider = $derived(app.provider(id));
	const url = $derived(app.pageUrl[id] ?? provider?.homeUrl ?? '');
	const host = $derived.by(() => {
		try {
			return new URL(url).hostname.replace(/^www\./, '');
		} catch {
			return '';
		}
	});

	// macOS hides DRM video (black picture, sound plays) while DisplayLink
	// captures the screen. Tell the user why, and offer to pause DisplayLink.
	let displayLink = $state(false);
	let displayLinkPaused = $state(false);
	let displayLinkDismissed = $state(false);
	let displayLinkError = $state('');
	async function checkDisplayLink() {
		if (app.info.platform !== 'macos') return;
		displayLink = await api.displayLinkStatus().catch(() => false);
	}
	$effect(() => {
		if (app.protectedPlaying[id]) checkDisplayLink();
	});
	async function pauseDisplayLink(on: boolean) {
		displayLinkError = '';
		try {
			await api.displayLinkSet(on);
			displayLinkPaused = !on;
			setTimeout(checkDisplayLink, 2500);
		} catch (e) {
			displayLinkError = String(e);
		}
	}

	function report() {
		if (!area) return;
		const r = area.getBoundingClientRect();
		api.bounds({ x: r.left, y: r.top, width: r.width, height: r.height, viewportHeight: window.innerHeight }).catch(() => {});
	}

	onMount(() => {
		report();
		const observer = new ResizeObserver(report);
		if (area) observer.observe(area);
		window.addEventListener('resize', report);
		return () => {
			observer.disconnect();
			window.removeEventListener('resize', report);
		};
	});

	$effect(() => {
		void id;
		report();
	});
</script>

{#if provider}
	<div class="wrap">
		<div class="toolbar">
			<button class="ghost" onclick={() => app.leaveProvider()} title={app.t('provider.backToApp')}>‹ {app.t('nav.home')}</button>
			<span class="sep"></span>
			<button class="ghost icon" onclick={() => api.nav(id, 'back')} title={app.t('provider.back')}>←</button>
			<button class="ghost icon" onclick={() => api.nav(id, 'forward')} title={app.t('provider.forward')}>→</button>
			<button class="ghost icon" onclick={() => api.nav(id, 'reload')} title={app.t('provider.reload')}>↻</button>
			<button class="ghost icon" onclick={() => api.nav(id, 'home')} title={app.t('provider.home')}>⌂</button>
			<div class="where">
				<ProviderIcon {provider} size={18} />
				<strong>{provider.name}</strong>
				<span class="faint host">{host}</span>
				{#if app.loading[id]}<span class="spinner" aria-label={app.t('common.loading')}></span>{/if}
			</div>
			{#if app.info.platform === 'windows'}
				<button class="ghost small" onclick={() => api.openExternal(url, true)} title={app.t('provider.edgeHint')}>
					{app.t('provider.openInEdge')}
				</button>
			{:else}
				<button class="ghost small" onclick={() => api.openExternal(url)}>{app.t('provider.openInBrowser')}</button>
			{/if}
		</div>
		{#if (displayLink && app.protectedPlaying[id] && !displayLinkDismissed) || displayLinkPaused}
			<div class="banner" role="status">
				{#if displayLinkPaused}
					<span>{app.t('provider.displayLinkPaused')}</span>
					<button onclick={() => pauseDisplayLink(true)}>{app.t('provider.displayLinkRestart')}</button>
				{:else}
					<span>{app.t('provider.displayLinkBlack')}</span>
					<button onclick={() => pauseDisplayLink(false)}>{app.t('provider.displayLinkQuit')}</button>
					<button class="ghost" onclick={() => (displayLinkDismissed = true)}>{app.t('common.dismiss')}</button>
				{/if}
				{#if displayLinkError}<span class="error">{displayLinkError}</span>{/if}
			</div>
		{/if}
		<div class="area" bind:this={area}>
			<p class="faint loading">{app.t('provider.loading', { service: provider.name })}</p>
		</div>
	</div>
{/if}

<style>
	.banner {
		display: flex;
		align-items: center;
		gap: 10px;
		padding: 8px 12px;
		background: #3b2f0b;
		color: #ffe7a3;
		font-size: 13px;
		border-bottom: 1px solid var(--line);
		flex: none;
	}
	.banner span {
		flex: 1;
	}
	.banner button {
		flex: none;
		padding: 4px 10px;
	}
	.wrap {
		display: flex;
		flex-direction: column;
		height: 100%;
	}
	.toolbar {
		height: var(--toolbar);
		display: flex;
		align-items: center;
		gap: 2px;
		padding: 0 8px;
		border-bottom: 1px solid var(--line);
		background: var(--bg-2);
		flex: none;
	}
	.toolbar button {
		padding: 5px 9px;
		white-space: nowrap;
		flex: none;
	}
	.icon {
		font-size: 15px;
		color: var(--fg-2);
	}
	.sep {
		width: 1px;
		height: 20px;
		background: var(--line);
		margin: 0 6px;
	}
	.where {
		display: flex;
		align-items: center;
		gap: 8px;
		margin-left: 10px;
		min-width: 0;
		flex: 1;
		overflow: hidden;
	}
	.where strong {
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		max-width: 40%;
	}
	.host {
		font-size: 12px;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.small {
		font-size: 12px;
		color: var(--fg-2);
	}
	.area {
		flex: 1;
		position: relative;
		background: #000;
	}
	.loading {
		position: absolute;
		inset: 0;
		display: grid;
		place-items: center;
		margin: 0;
	}
	.spinner {
		width: 12px;
		height: 12px;
		border: 2px solid var(--fg-3);
		border-top-color: transparent;
		border-radius: 50%;
		animation: spin 0.8s linear infinite;
	}
	@keyframes spin {
		to {
			transform: rotate(360deg);
		}
	}
</style>
