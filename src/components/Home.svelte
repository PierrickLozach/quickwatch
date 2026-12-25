<script lang="ts">
	import { onMount } from 'svelte';
	import { app } from '../lib/app.svelte';
	import type { Recommendation } from '../lib/recommend';
	import Shelf from './Shelf.svelte';
	import WatchCard from './WatchCard.svelte';
	import PosterCard from './PosterCard.svelte';
	import ProviderIcon from './ProviderIcon.svelte';
	import ScoreBar from './ScoreBar.svelte';

	onMount(() => {
		app.refreshRecommendations();
		const timer = setInterval(() => app.refreshRecommendations(), 15 * 60_000);
		return () => clearInterval(timer);
	});

	function reason(rec: Recommendation): string {
		const { key, params } = rec.reason;
		if (key === 'similar') return app.t('reco.because', { title: params.title });
		if (key === 'genreMoment') return app.t('reco.genreMoment', { genre: app.t(`genre.${params.genre}`) });
		if (key === 'kindMoment') return app.t(params.kind === 'SHOW' ? 'reco.seriesMoment' : 'reco.movieMoment');
		return app.t('reco.popular');
	}

	const moment = $derived(app.momentLabel());
</script>

<div class="page">
	<h1>{app.t('home.title')}</h1>
	<p class="muted lead">{moment}</p>

	{#if app.continueWatching.length}
		<Shelf title={app.t('home.continue')} subtitle={app.t('home.continueHint')}>
			{#each app.continueWatching as item (item.key)}
				<WatchCard {item} />
			{/each}
		</Shelf>
	{:else}
		<div class="card empty">
			<h2>{app.t('home.continue')}</h2>
			<p class="muted">{app.t('home.continueEmpty')}</p>
		</div>
	{/if}

	<Shelf title={app.t('home.forNow', { moment })} subtitle={app.t('home.forNowHint')}>
		{#snippet action()}
			<ScoreBar onchange={() => app.refreshRecommendations(true)} />
			<button class="ghost" onclick={() => app.refreshRecommendations(true)} disabled={app.recommendationsLoading}>
				{app.recommendationsLoading ? app.t('common.loading') : app.t('common.refresh')}
			</button>
		{/snippet}
		{#if app.recommendations.length}
			{#each app.recommendations as rec (rec.title.jwId)}
				<PosterCard title={rec.title} note={reason(rec)} />
			{/each}
		{:else if app.recommendationsLoading}
			{#each Array(6) as _}<div class="skeleton"></div>{/each}
		{:else}
			<p class="muted">{app.t('reco.none')}</p>
		{/if}
	</Shelf>

	{#if app.settings.recommendations.social}
		<Shelf title={app.t('home.community')} subtitle={app.t('home.communityHint')}>
			{#snippet action()}
				<button class="ghost" onclick={() => app.go({ name: 'community' })}>{app.t('common.seeAll')}</button>
			{/snippet}
			{#if app.communityShown.length}
				{#each app.communityShown.slice(0, 14) as pick (pick.title.jwId)}
					<PosterCard title={pick.title} note={app.t(pick.mentions > 1 ? 'community.mentions' : 'community.mentionsOne', { n: pick.mentions })} />
				{/each}
			{:else if app.communityLoading}
				{#each Array(6) as _}<div class="skeleton"></div>{/each}
			{:else}
				<p class="muted">{app.communityError ?? app.t('community.notYet')}</p>
			{/if}
		</Shelf>
	{/if}

	<h2 class="services-title">{app.t('home.services')}</h2>
	<div class="services">
		{#each app.enabled as provider (provider.id)}
			<button class="service" onclick={() => app.openProvider(provider)}>
				<ProviderIcon {provider} size={34} />
				<span>{provider.name}</span>
			</button>
		{/each}
	</div>
</div>

<style>
	.lead {
		margin: 0 0 26px;
		text-transform: none;
	}
	.empty {
		margin-bottom: 30px;
	}
	.empty p {
		margin: 6px 0 0;
	}
	.skeleton {
		width: 172px;
		aspect-ratio: 2 / 3;
		border-radius: 10px;
		flex: none;
		background: linear-gradient(90deg, var(--bg-2), var(--bg-3), var(--bg-2));
		background-size: 200% 100%;
		animation: shimmer 1.4s infinite;
	}
	@keyframes shimmer {
		from {
			background-position: 200% 0;
		}
		to {
			background-position: -200% 0;
		}
	}
	.services-title {
		margin: 6px 0 12px;
	}
	.services {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(170px, 1fr));
		gap: 10px;
	}
	.service {
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 12px;
		background: var(--bg-2);
		text-align: left;
		font-weight: 600;
	}
</style>
