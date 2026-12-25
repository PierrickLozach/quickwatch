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
		<div class="area" bind:this={area}>
			<p class="faint loading">{app.t('provider.loading', { service: provider.name })}</p>
		</div>
	</div>
{/if}

<style>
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
