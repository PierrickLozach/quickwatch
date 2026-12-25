<script lang="ts">
	import { app } from '../lib/app.svelte';
	import type { WatchItem } from '../lib/types';
	import ProviderIcon from './ProviderIcon.svelte';

	let { item }: { item: WatchItem } = $props();
	const provider = $derived(app.provider(item.providerId));
	let menu = $state(false);

	const subtitle = $derived(
		item.finished && item.kind === 'episode'
			? app.t('cw.nextEpisode')
			: [item.episodeLabel, item.episodeTitle].filter(Boolean).join(' · ')
	);
	const remaining = $derived(
		item.duration && !item.finished ? Math.max(1, Math.round((item.duration - item.position) / 60)) : null
	);
</script>

<div class="card-wrap">
	<button class="watch" onclick={() => app.openItem(item)} title={item.title}>
		<div class="art" style={item.artwork ? `background-image:url("${item.artwork}")` : ''}>
			{#if !item.artwork}<span class="placeholder">{item.title.slice(0, 1)}</span>{/if}
			<span class="play">▶</span>
			{#if provider}<span class="badge"><ProviderIcon {provider} size={18} /></span>{/if}
			{#if item.progress != null && !item.finished}
				<span class="bar"><span style="width:{Math.round(item.progress * 100)}%"></span></span>
			{/if}
		</div>
		<div class="meta">
			<div class="title">{item.title}</div>
			<div class="sub">
				{#if subtitle}{subtitle}{/if}
				{#if remaining}<span class="faint"> · {app.t('cw.minutesLeft', { n: remaining })}</span>{/if}
				{#if item.source === 'provider' && provider}<span class="faint"> · {app.t('cw.fromService', { service: provider.name })}</span>{/if}
			</div>
		</div>
	</button>
	<button class="more ghost" aria-label={app.t('cw.options')} onclick={() => (menu = !menu)}>⋯</button>
	{#if menu}
		<div class="menu" role="menu">
			<button class="ghost" onclick={() => { app.markFinished(item); menu = false; }}>{app.t('cw.markWatched')}</button>
			<button class="ghost" onclick={() => { app.hideItem(item); menu = false; }}>{app.t('cw.remove')}</button>
		</div>
	{/if}
</div>

<style>
	.card-wrap {
		position: relative;
		width: 260px;
		flex: none;
	}
	.watch {
		all: unset;
		cursor: pointer;
		display: block;
		width: 100%;
	}
	.art {
		position: relative;
		aspect-ratio: 16 / 9;
		border-radius: 10px;
		background: linear-gradient(135deg, #22284a, #141829) center / cover no-repeat;
		overflow: hidden;
		border: 1px solid var(--line);
		transition: transform 0.15s, border-color 0.15s;
	}
	.watch:hover .art,
	.watch:focus-visible .art {
		transform: translateY(-2px);
		border-color: #4a5080;
	}
	.watch:focus-visible {
		outline: none;
	}
	.placeholder {
		position: absolute;
		inset: 0;
		display: grid;
		place-items: center;
		font-size: 40px;
		font-weight: 800;
		color: #ffffff30;
	}
	.play {
		position: absolute;
		inset: 0;
		display: grid;
		place-items: center;
		font-size: 28px;
		color: white;
		opacity: 0;
		background: #0006;
		transition: opacity 0.15s;
	}
	.watch:hover .play,
	.watch:focus-visible .play {
		opacity: 1;
	}
	.badge {
		position: absolute;
		left: 8px;
		top: 8px;
	}
	.bar {
		position: absolute;
		left: 0;
		right: 0;
		bottom: 0;
		height: 4px;
		background: #ffffff30;
	}
	.bar span {
		display: block;
		height: 100%;
		background: var(--accent);
	}
	.meta {
		padding: 8px 2px 0;
	}
	.title {
		font-weight: 600;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		padding-right: 26px;
	}
	.sub {
		font-size: 12px;
		color: var(--fg-2);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		margin-top: 2px;
	}
	.more {
		position: absolute;
		right: -4px;
		bottom: 14px;
		padding: 2px 8px;
		color: var(--fg-3);
	}
	.menu {
		position: absolute;
		right: 0;
		bottom: -66px;
		z-index: 5;
		background: var(--bg-3);
		border: 1px solid var(--line);
		border-radius: 10px;
		padding: 4px;
		display: flex;
		flex-direction: column;
		box-shadow: 0 10px 30px #0009;
	}
	.menu button {
		text-align: left;
		white-space: nowrap;
	}
</style>
