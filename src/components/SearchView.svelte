<script lang="ts">
	import { app } from '../lib/app.svelte';
	import { search } from '../lib/justwatch';
	import { searchUrl } from '../lib/providers';
	import { normalizeTitle } from '../lib/titles';
	import type { Title } from '../lib/types';
	import PosterCard from './PosterCard.svelte';
	import ProviderIcon from './ProviderIcon.svelte';
	import WatchCard from './WatchCard.svelte';
	import ScoreBar from './ScoreBar.svelte';
	import { applyScores } from '../lib/scores';
	import type { JellyfinItem, JellyfinSource } from '../lib/jellyfin';

	let { query: initial }: { query: string } = $props();
	let query = $state('');
	let results = $state<Title[]>([]);
	let loading = $state(false);
	let error = $state<string | null>(null);
	let filter = $state<'all' | 'mine'>('mine');
	let input: HTMLInputElement | undefined = $state();
	let timer: ReturnType<typeof setTimeout> | null = null;
	let sequence = 0;
	// Results from the user's own Jellyfin servers.
	let mine = $state<Array<{ source: JellyfinSource; item: JellyfinItem }>>([]);
	async function searchJellyfin(q: string, id: number) {
		const sources = await app.jellyfinSources();
		const found = await Promise.all(
			sources.map((source) =>
				app
					.jellyfinClient(source)
					.search(q, 24)
					.then((items) => items.map((item) => ({ source, item })))
					.catch(() => [])
			)
		);
		if (id === sequence) mine = found.flat();
	}
	function openMine(source: JellyfinSource, item: JellyfinItem) {
		if (item.type === 'Series') {
			app.jellyfinView = { sourceId: source.id, library: '', seriesId: item.id, season: '', filter: '', scroll: 0 };
			app.sourcesView = { selected: source.id, folder: '', tab: 'live', category: '', filter: '', scroll: {} };
			app.go({ name: 'sources' });
		} else app.playJellyfin(source, item);
	}

	$effect(() => {
		query = initial;
		run(initial);
		input?.focus();
	});

	function onInput() {
		if (timer) clearTimeout(timer);
		timer = setTimeout(() => run(query), 280);
	}

	async function run(q: string) {
		const id = ++sequence;
		if (!q.trim()) {
			results = [];
			mine = [];
			return;
		}
		void searchJellyfin(q, id);
		loading = true;
		error = null;
		try {
			const found = await search(q, app.locale, app.providers, 40);
			if (id === sequence) results = found;
		} catch (e) {
			if (id === sequence) error = String(e);
		} finally {
			if (id === sequence) loading = false;
		}
	}

	const included = (title: Title) =>
		title.offers.some((o) => o.providerId && app.enabledIds.has(o.providerId) && ['FLATRATE', 'FREE', 'ADS'].includes(o.monetization));
	const byService = $derived(filter === 'mine' ? results.filter(included) : results);
	const shown = $derived(applyScores(byService, app.settings.scores, (t) => t));
	const hiddenByScore = $derived(byService.length - shown.length);
	const hiddenCount = $derived(results.length - results.filter(included).length);
	const local = $derived(
		query.trim().length >= 2
			? Object.values(app.library.items)
					.filter((i) => !i.hidden && normalizeTitle(i.title).includes(normalizeTitle(query)))
					.sort((a, b) => b.updatedAt - a.updatedAt)
					.slice(0, 8)
			: []
	);
	const direct = $derived(app.enabled.filter((p) => p.search));
</script>

<div class="page">
	<div class="bar">
		<input
			bind:this={input}
			type="search"
			placeholder={app.t('search.placeholder')}
			bind:value={query}
			oninput={onInput}
			onkeydown={(e) => e.key === 'Enter' && run(query)}
		/>
		<div class="seg">
			<button class:on={filter === 'mine'} onclick={() => (filter = 'mine')}>{app.t('search.onMyServices')}</button>
			<button class:on={filter === 'all'} onclick={() => (filter = 'all')}>{app.t('search.everywhere')}</button>
		</div>
	</div>

	<div class="scorebar"><ScoreBar /></div>
	{#if hiddenByScore > 0}<p class="faint small">{app.t('scores.hidden', { n: hiddenByScore })}</p>{/if}

	{#if query.trim() && direct.length}
		<div class="direct">
			<span class="muted">{app.t('search.directly')}</span>
			{#each direct as provider (provider.id)}
				<button class="chip" onclick={() => app.openProvider(provider, searchUrl(provider, query))}>
					<ProviderIcon {provider} size={16} />{provider.name}
				</button>
			{/each}
		</div>
	{/if}

	{#if mine.length}
		<h3>{app.t('search.inLibraries')}</h3>
		<div class="mine">
			{#each mine as { source, item } (source.id + item.id)}
				<button class="mine-card ghost" onclick={() => openMine(source, item)} title={item.overview || item.name}>
					<div class="mine-art" style={item.image ? `background-image:url("${item.image}")` : ''}>
						{#if !item.image}<span>{item.name.slice(0, 1)}</span>{/if}
					</div>
					<div class="mine-name">{item.type === 'Episode' ? item.seriesName : item.name}</div>
					<div class="faint small">
						{item.type === 'Episode' ? `S${item.season}:E${item.episode} · ${item.name}` : [item.year, item.type === 'Series' ? app.t('jellyfin.series') : ''].filter(Boolean).join(' · ')}
					</div>
					<div class="faint small">🎬 {source.name}</div>
				</button>
			{/each}
		</div>
	{/if}

	{#if local.length}
		<h3>{app.t('search.inHistory')}</h3>
		<div class="local">
			{#each local as item (item.key)}<WatchCard {item} />{/each}
		</div>
	{/if}

	{#if error}
		<p class="error">{app.t('search.error')} <span class="faint">({error})</span></p>
	{:else if loading && !results.length}
		<p class="muted">{app.t('common.loading')}</p>
	{:else if query.trim() && !shown.length}
		<p class="muted">{filter === 'mine' && results.length ? app.t('search.noneOnMine', { n: results.length }) : app.t('search.none')}</p>
	{/if}

	<div class="grid">
		{#each shown as title (title.jwId)}
			<PosterCard {title} />
		{/each}
	</div>
	{#if filter === 'mine' && hiddenCount > 0 && shown.length}
		<button class="ghost more" onclick={() => (filter = 'all')}>{app.t('search.showOthers', { n: hiddenCount })}</button>
	{/if}
	<p class="faint credit">{app.t('search.credit')}</p>
</div>

<style>
	.bar {
		display: flex;
		gap: 12px;
		align-items: center;
		margin-bottom: 14px;
	}
	.bar input {
		flex: 1;
		font-size: 18px;
		padding: 12px 14px;
	}
	.seg {
		display: flex;
		border: 1px solid var(--line);
		border-radius: 9px;
		overflow: hidden;
	}
	.seg button {
		border: 0;
		border-radius: 0;
		background: transparent;
		color: var(--fg-2);
	}
	.seg button.on {
		background: var(--bg-3);
		color: var(--fg);
	}
	.scorebar {
		margin-bottom: 12px;
	}
	.small {
		font-size: 12px;
		margin: 0 0 12px;
	}
	.direct {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
		align-items: center;
		margin-bottom: 22px;
	}
	.chip {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		padding: 5px 10px;
		font-size: 12px;
	}
	.mine {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(140px, 1fr));
		gap: 14px;
		margin-bottom: 20px;
	}
	.mine-card {
		text-align: left;
		padding: 0;
	}
	.mine-art {
		aspect-ratio: 2 / 3;
		border-radius: 10px;
		background: var(--surface-2, #1b1f2e) center / cover no-repeat;
		display: grid;
		place-items: center;
		font-size: 36px;
	}
	.mine-name {
		margin-top: 6px;
		font-weight: 600;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.local {
		display: flex;
		gap: 16px;
		overflow-x: auto;
		padding-bottom: 12px;
		margin-bottom: 20px;
	}
	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(172px, 1fr));
		gap: 22px 16px;
	}
	.error {
		color: var(--bad);
	}
	.more {
		margin-top: 18px;
	}
	.credit {
		margin-top: 30px;
		font-size: 11px;
	}
</style>
