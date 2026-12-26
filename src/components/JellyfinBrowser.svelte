<script lang="ts">
	import { onDestroy, onMount, tick } from 'svelte';
	import { app } from '../lib/app.svelte';
	import { displayTitle, type Jellyfin, type JellyfinItem, type JellyfinSource } from '../lib/jellyfin';

	let { source, content }: { source: JellyfinSource; content?: HTMLElement } = $props();

	const client: Jellyfin = app.jellyfinClient(source);
	let libraries = $state<JellyfinItem[]>([]);
	let library = $state<string>('');
	let items = $state<JellyfinItem[]>([]);
	let total = $state(0);
	let resume = $state<JellyfinItem[]>([]);
	let filter = $state('');
	let busy = $state(false);
	let error = $state('');
	// A series being browsed.
	let series = $state<JellyfinItem | null>(null);
	/** The library the series was opened from (null: from the search or Continue watching). */
	let seriesFrom = $state<string | null>(null);
	let seasons = $state<JellyfinItem[]>([]);
	let season = $state('');
	let episodes = $state<JellyfinItem[]>([]);

	const shown = $derived(filter.trim() ? items.filter((i) => i.name.toLowerCase().includes(filter.trim().toLowerCase())) : items);

	function message(e: unknown): string {
		const text = String(e instanceof Error ? e.message : e);
		const unreachable = /^(.+) cannot be reached/.exec(text);
		if (unreachable) return app.t('sources.err.unreachable', { server: unreachable[1] });
		if (/password was refused/.test(text)) return app.t('jellyfin.expired');
		return text;
	}

	// Coming back where you were (same library, series, season, scroll).
	const saved = app.jellyfinView?.sourceId === source.id ? app.jellyfinView : null;
	onDestroy(() => {
		app.jellyfinView = { sourceId: source.id, library: series ? (seriesFrom ?? '') : library, seriesId: series?.id ?? null, season, filter, scroll: content?.scrollTop ?? 0 };
	});

	onMount(async () => {
		busy = true;
		try {
			const [libs, started, next] = await Promise.all([client.libraries(), client.resume(20).catch(() => []), client.nextUp(20).catch(() => [])]);
			libraries = libs;
			const seen = new Set(started.map((i) => i.id));
			resume = [...started, ...next.filter((i) => !seen.has(i.id))];
			const wanted = saved?.library && libs.some((l) => l.id === saved.library) ? saved.library : (libs[0]?.id ?? '');
			if (wanted) await openLibrary(wanted);
			if (saved?.seriesId) {
				const s = items.find((i) => i.id === saved.seriesId) ?? (await client.item(saved.seriesId).catch(() => null));
				if (s) await openSeries(s, saved.season, saved.library || null);
			}
			if (saved) filter = saved.filter;
			await tick();
			requestAnimationFrame(() => content && saved && (content.scrollTop = saved.scroll));
		} catch (e) {
			error = message(e);
		} finally {
			busy = false;
		}
	});

	async function openLibrary(id: string) {
		library = id;
		series = null;
		busy = true;
		error = '';
		try {
			const r = await client.items(id, 0, 200);
			items = r.items;
			total = r.total;
		} catch (e) {
			error = message(e);
		} finally {
			busy = false;
		}
	}

	async function more() {
		busy = true;
		try {
			const r = await client.items(library, items.length, 200);
			items = [...items, ...r.items];
		} finally {
			busy = false;
		}
	}

	async function openSeries(s: JellyfinItem, wantedSeason = '', from: string | null = null) {
		series = s;
		seriesFrom = from;
		busy = true;
		try {
			seasons = await client.seasons(s.id);
			season = seasons.some((x) => x.id === wantedSeason) ? wantedSeason : (seasons.find((x) => !x.played)?.id ?? seasons[0]?.id ?? '');
			episodes = season ? await client.episodes(s.id, season) : await client.episodes(s.id);
		} catch (e) {
			error = message(e);
		} finally {
			busy = false;
		}
	}

	async function chooseSeason(id: string) {
		season = id;
		episodes = await client.episodes(series!.id, id);
	}

	function open(item: JellyfinItem) {
		if (item.type === 'Series') return openSeries(item, '', library);
		if (item.type === 'Folder' || item.type === 'BoxSet' || item.type === 'CollectionFolder') return openLibrary(item.id);
		app.playJellyfin(source, item);
	}

	const minutes = (s: number | null) => (s ? `${Math.round(s / 60)} min` : '');
	const left = (i: JellyfinItem) => (i.duration && i.position && !i.played ? Math.max(1, Math.round((i.duration - i.position) / 60)) : null);
</script>

{#if error}<p class="error">{error}</p>{/if}

{#if resume.length && !series}
	<h3>{app.t('jellyfin.resume')}</h3>
	<div class="row-scroll">
		{#each resume as item (item.id)}
			<button class="wide ghost" onclick={() => app.playJellyfin(source, item)} title={displayTitle(item)}>
				<div class="thumb" style={item.backdrop || item.image ? `background-image:url("${item.backdrop ?? item.image}")` : ''}>
					<span class="play">▶</span>
					{#if item.duration && item.position}<span class="bar"><span style="width:{Math.round((item.position / item.duration) * 100)}%"></span></span>{/if}
				</div>
				<div class="name">{item.type === 'Episode' ? item.seriesName : item.name}</div>
				<div class="faint small">
					{#if item.type === 'Episode'}S{item.season}:E{item.episode} · {item.name}{/if}
					{#if left(item)} · {app.t('cw.minutesLeft', { n: left(item) ?? 0 })}{:else if !item.position}{app.t('jellyfin.next')}{/if}
				</div>
			</button>
		{/each}
	</div>
{/if}

{#if series}
	<nav class="crumbs">
		<button class="ghost small" onclick={() => (series = null)}>‹ {(seriesFrom && libraries.find((l) => l.id === seriesFrom)?.name) || app.t('jellyfin.library')}</button>
	</nav>
	<div class="series-head">
		{#if series.image}<img src={series.image} alt="" />{/if}
		<div>
			<h2>{series.name} {#if series.year}<span class="faint">({series.year})</span>{/if}</h2>
			{#if series.overview}<p class="muted small overview">{series.overview}</p>{/if}
			{#if seasons.length > 1}
				<select value={season} onchange={(e) => chooseSeason((e.target as HTMLSelectElement).value)} aria-label={app.t('sources.season')}>
					{#each seasons as s (s.id)}<option value={s.id}>{s.name}</option>{/each}
				</select>
			{/if}
		</div>
	</div>
	<div class="episodes">
		{#each episodes as ep (ep.id)}
			<button class="episode ghost" onclick={() => app.playJellyfin(source, ep)}>
				<div class="thumb small-thumb" style={ep.image ? `background-image:url("${ep.image}")` : ''}>
					<span class="play">▶</span>
					{#if ep.duration && ep.position && !ep.played}<span class="bar"><span style="width:{Math.round((ep.position / ep.duration) * 100)}%"></span></span>{/if}
				</div>
				<div class="ep-text">
					<div class="name">{ep.episode ?? ''}. {ep.name} {#if ep.played}<span class="seen" title={app.t('jellyfin.watched')}>✓</span>{/if}</div>
					<div class="faint small">{minutes(ep.duration)}{#if left(ep)} · {app.t('cw.minutesLeft', { n: left(ep) ?? 0 })}{/if}</div>
					{#if ep.overview}<div class="muted small clamp">{ep.overview}</div>{/if}
				</div>
			</button>
		{:else}
			{#if !busy}<p class="muted">{app.t('sources.emptyFolder')}</p>{/if}
		{/each}
	</div>
{:else}
	<div class="tabs">
		{#each libraries as lib (lib.id)}
			<button class="ghost" class:active={library === lib.id} onclick={() => openLibrary(lib.id)}>{lib.name}</button>
		{/each}
		<span class="spacer"></span>
		<input type="search" bind:value={filter} placeholder={app.t('sources.filter')} />
	</div>
	{#if busy && !items.length}<p class="muted">{app.t('common.loading')}</p>{/if}
	<div class="grid">
		{#each shown as item (item.id)}
			<button class="poster ghost" onclick={() => open(item)} title={item.overview || item.name}>
				<div class="art" style={item.image ? `background-image:url("${item.image}")` : ''}>
					{#if !item.image}<span class="placeholder">{item.name.slice(0, 1)}</span>{/if}
					{#if item.played}<span class="seen badge" title={app.t('jellyfin.watched')}>✓</span>{/if}
					{#if item.duration && item.position && !item.played}<span class="bar"><span style="width:{Math.round((item.position / item.duration) * 100)}%"></span></span>{/if}
				</div>
				<div class="name">{item.name}</div>
				<div class="faint small">
					{[item.year, item.type === 'Series' ? app.t('jellyfin.series') : minutes(item.duration), item.rating ? `★ ${item.rating.toFixed(1)}` : ''].filter(Boolean).join(' · ')}
				</div>
			</button>
		{:else}
			{#if !busy && !error}<p class="muted">{app.t('sources.emptyFolder')}</p>{/if}
		{/each}
	</div>
	{#if items.length < total && !filter}
		<button class="ghost" onclick={more} disabled={busy}>{app.t('jellyfin.more', { n: total - items.length })}</button>
	{/if}
{/if}

<style>
	h3 {
		margin: 8px 0 10px;
	}
	.row-scroll {
		display: flex;
		gap: 14px;
		overflow-x: auto;
		padding-bottom: 8px;
		margin-bottom: 18px;
	}
	.wide {
		flex: 0 0 240px;
		text-align: left;
		padding: 0;
	}
	.thumb {
		position: relative;
		aspect-ratio: 16 / 9;
		border-radius: 10px;
		background: var(--surface-2, #1b1f2e) center / cover no-repeat;
		overflow: hidden;
	}
	.small-thumb {
		flex: 0 0 180px;
		width: 180px;
	}
	.play {
		position: absolute;
		inset: 0;
		display: grid;
		place-items: center;
		font-size: 26px;
		opacity: 0;
		background: rgba(0, 0, 0, 0.35);
		transition: opacity 0.15s;
	}
	.wide:hover .play,
	.episode:hover .play {
		opacity: 1;
	}
	.bar {
		position: absolute;
		left: 0;
		right: 0;
		bottom: 0;
		height: 4px;
		background: rgba(255, 255, 255, 0.25);
	}
	.bar span {
		display: block;
		height: 100%;
		background: var(--accent, #e0457b);
	}
	.name {
		margin-top: 6px;
		font-weight: 600;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.tabs {
		display: flex;
		gap: 6px;
		align-items: center;
		flex-wrap: wrap;
		margin-bottom: 14px;
	}
	.tabs .active {
		background: var(--surface-2, #262b3d);
	}
	.spacer {
		flex: 1;
	}
	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
		gap: 18px 14px;
		margin-bottom: 16px;
	}
	.poster {
		text-align: left;
		padding: 0;
	}
	.art {
		position: relative;
		aspect-ratio: 2 / 3;
		border-radius: 10px;
		background: var(--surface-2, #1b1f2e) center / cover no-repeat;
		overflow: hidden;
		display: grid;
		place-items: center;
	}
	.placeholder {
		font-size: 42px;
		opacity: 0.4;
	}
	.badge {
		position: absolute;
		top: 6px;
		right: 6px;
		background: rgba(0, 0, 0, 0.6);
		border-radius: 999px;
		padding: 0 7px;
	}
	.seen {
		color: #6fd08c;
	}
	.series-head {
		display: flex;
		gap: 18px;
		margin: 8px 0 18px;
	}
	.series-head img {
		width: 140px;
		border-radius: 10px;
	}
	.overview {
		max-width: 720px;
	}
	.episodes {
		display: flex;
		flex-direction: column;
		gap: 10px;
	}
	.episode {
		display: flex;
		gap: 14px;
		text-align: left;
		align-items: flex-start;
		padding: 6px;
	}
	.ep-text {
		min-width: 0;
	}
	.clamp {
		display: -webkit-box;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		-webkit-box-orient: vertical;
		overflow: hidden;
	}
	.crumbs {
		margin-bottom: 4px;
	}
</style>
