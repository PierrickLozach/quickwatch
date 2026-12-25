<script lang="ts">
	import { app } from '../lib/app.svelte';
	import type { Title } from '../lib/types';
	import ProviderIcon from './ProviderIcon.svelte';
	import { formatScore, scoreOf } from '../lib/scores';

	let { title, note = null, compact = false }: { title: Title; note?: string | null; compact?: boolean } = $props();

	const mine = $derived(title.offers.filter((o) => o.providerId && app.enabledIds.has(o.providerId)));
	const others = $derived(
		title.offers.filter(
			(o) => !(o.providerId && app.enabledIds.has(o.providerId)) && (app.settings.showRentals || ['FLATRATE', 'FREE', 'ADS'].includes(o.monetization))
		)
	);

	const source = $derived(app.settings.scores.source);
	const badge = $derived(scoreOf(title, source));
	const s = $derived(title.scores);

	function monetization(kind: string) {
		return app.t(`offer.${kind.toLowerCase()}`);
	}
</script>

<div class="poster" class:compact>
	<button class="cover" onclick={() => app.watch(title)} title={title.title} disabled={!title.offers.length}>
		{#if title.poster}
			<img src={title.poster} alt="" loading="lazy" />
		{:else}
			<span class="placeholder">{title.title}</span>
		{/if}
		{#if badge != null}<span class="score" title={source === 'imdb' ? 'IMDb' : source === 'tmdb' ? 'TMDB' : 'Rotten Tomatoes'}>{source === 'rottenTomatoes' ? '🍅' : '★'} {formatScore(badge, source)}</span>{/if}
	</button>
	<div class="info">
		<div class="name">{title.title}</div>
		<div class="faint small">
			{title.objectType === 'SHOW' ? app.t('kind.show') : app.t('kind.movie')}{title.year ? ` · ${title.year}` : ''}
		</div>
		{#if s && (s.imdb != null || s.rottenTomatoes != null || s.tmdb != null)}
			<div class="scores">
				{#if s.imdb != null}<span title={s.imdbVotes ? app.t('scores.votesCount', { n: Math.round(s.imdbVotes).toLocaleString(app.lang) }) : 'IMDb'}>IMDb {s.imdb.toFixed(1)}</span>{/if}
				{#if s.rottenTomatoes != null}<span title="Rotten Tomatoes{s.certifiedFresh ? ' · Certified Fresh' : ''}">🍅 {Math.round(s.rottenTomatoes)} %{s.certifiedFresh ? ' ✓' : ''}</span>{/if}
				{#if s.tmdb != null && !compact}<span>TMDB {s.tmdb.toFixed(1)}</span>{/if}
			</div>
		{/if}
		{#if note}<div class="note">{note}</div>{/if}
		<div class="offers">
			{#each mine as offer (offer.technicalName)}
				{@const provider = app.provider(offer.providerId)}
				{#if provider}
					<button class="offer mine" onclick={() => app.openOffer(offer)} title="{provider.name} · {monetization(offer.monetization)}">
						<ProviderIcon {provider} size={16} />
						{#if !compact}<span>{provider.name}</span>{/if}
					</button>
				{/if}
			{/each}
			{#if !compact}
				{#each others.slice(0, 3) as offer (offer.technicalName)}
					<button class="offer" onclick={() => app.openOffer(offer)} title={monetization(offer.monetization)}>
						{offer.packageName}
					</button>
				{/each}
			{/if}
			{#if !title.offers.length}<span class="faint small">{app.t('offer.none')}</span>{/if}
		</div>
	</div>
</div>

<style>
	.poster {
		width: 172px;
		flex: none;
	}
	.poster.compact {
		width: 150px;
	}
	.cover {
		all: unset;
		cursor: pointer;
		display: block;
		position: relative;
		width: 100%;
		aspect-ratio: 2 / 3;
		border-radius: 10px;
		overflow: hidden;
		background: linear-gradient(160deg, #262c52, #12152a);
		border: 1px solid var(--line);
		transition: transform 0.15s, border-color 0.15s;
	}
	.cover:hover,
	.cover:focus-visible {
		transform: translateY(-2px);
		border-color: #4a5080;
	}
	.cover img {
		width: 100%;
		height: 100%;
		object-fit: cover;
		display: block;
	}
	.placeholder {
		position: absolute;
		inset: 0;
		display: grid;
		place-items: center;
		text-align: center;
		padding: 12px;
		font-weight: 700;
		color: var(--fg-2);
	}
	.score {
		position: absolute;
		right: 6px;
		top: 6px;
		font-size: 11px;
		background: #000b;
		padding: 2px 6px;
		border-radius: 6px;
		color: #ffd966;
	}
	.info {
		padding-top: 8px;
	}
	.name {
		font-weight: 600;
		line-height: 1.25;
		display: -webkit-box;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		-webkit-box-orient: vertical;
		overflow: hidden;
	}
	.small {
		font-size: 12px;
		margin-top: 2px;
	}
	.scores {
		display: flex;
		flex-wrap: wrap;
		gap: 4px 8px;
		font-size: 11px;
		color: var(--fg-2);
		margin-top: 3px;
	}
	.note {
		font-size: 12px;
		color: var(--fg-2);
		margin-top: 4px;
		display: -webkit-box;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		-webkit-box-orient: vertical;
		overflow: hidden;
	}
	.offers {
		display: flex;
		flex-wrap: wrap;
		gap: 4px;
		margin-top: 6px;
	}
	.offer {
		display: inline-flex;
		align-items: center;
		gap: 5px;
		font-size: 11px;
		padding: 3px 7px;
		border-radius: 6px;
		color: var(--fg-3);
		background: transparent;
	}
	.offer.mine {
		color: var(--fg);
		background: var(--bg-3);
	}
</style>
