<script lang="ts">
	import { onMount } from 'svelte';
	import { api } from '../lib/api';
	import { app } from '../lib/app.svelte';
	import { languageName } from '../lib/i18n';
	import PosterCard from './PosterCard.svelte';
	import ScoreBar from './ScoreBar.svelte';

	onMount(() => {
		app.refreshCommunity(false);
	});

	const updated = $derived(
		app.communityAt ? new Date(app.communityAt).toLocaleString(app.lang, { dateStyle: 'medium', timeStyle: 'short' }) : null
	);
	// Review sites whose terms only allow reading them on the site itself:
	// Quickwatch links to their community lists instead of copying them.
	// Addresses checked on 26/12/2026.
	const SITES: Record<string, Array<{ name: string; films: string; series?: string }>> = {
		fr: [
			{ name: 'AlloCiné', films: 'https://www.allocine.fr/film/meilleurs/', series: 'https://www.allocine.fr/series/meilleures/' },
			{ name: 'SensCritique', films: 'https://www.senscritique.com/films/tops/top111', series: 'https://www.senscritique.com/series/tops/top111' }
		],
		en: [{ name: 'Letterboxd', films: 'https://letterboxd.com/official/list/letterboxds-top-500-films/' }],
		de: [
			{ name: 'Moviepilot', films: 'https://www.moviepilot.de/filme/beste', series: 'https://www.moviepilot.de/serien/beste' },
			{ name: 'Filmstarts', films: 'https://www.filmstarts.de/kritiken/besten/filme/', series: 'https://www.filmstarts.de/serien/beste/' }
		],
		es: [
			{ name: 'SensaCine', films: 'https://www.sensacine.com/peliculas/mejores-peliculas/', series: 'https://www.sensacine.com/series/mejores/' },
			{ name: 'FilmAffinity', films: 'https://www.filmaffinity.com/es/topgen.php' }
		],
		it: [
			{ name: 'ComingSoon', films: 'https://www.comingsoon.it/film/', series: 'https://www.comingsoon.it/serietv/classifica/' },
			{ name: 'MYmovies', films: 'https://www.mymovies.it/film/davedere/?orderby=mymonetro' }
		],
		pt: [{ name: 'AdoroCinema', films: 'https://www.adorocinema.com/filmes/melhores/', series: 'https://www.adorocinema.com/series-tv/melhores/' }],
		nl: [
			{ name: 'MovieMeter', films: 'https://www.moviemeter.nl/toplijst/film/1/top-250-beste-films-aller-tijden', series: 'https://www.moviemeter.nl/toplijst/serie/1/top-100-beste-series-aller-tijden' }
		]
	};
	const sites = $derived(
		[...new Set(app.settings.recommendations.socialLanguages.length ? app.settings.recommendations.socialLanguages : [app.lang])].flatMap((l) => SITES[l] ?? [])
	);

	const languages = $derived(
		(app.settings.recommendations.socialLanguages.length ? app.settings.recommendations.socialLanguages : [app.lang])
			.map((l) => languageName(app.lang, l))
			.join(', ')
	);
</script>

<div class="page">
	<div class="row">
		<h1>{app.t('community.title')}</h1>
		<span class="spacer"></span>
		<button onclick={() => app.refreshCommunity(true)} disabled={app.communityLoading || !app.settings.recommendations.social}>
			{app.communityLoading ? app.t('community.reading') : app.t('common.refresh')}
		</button>
	</div>
	<p class="muted">{app.t('community.intro', { languages })}</p>
	{#if updated}<p class="faint small">{app.t('community.updated', { when: updated })}</p>{/if}
	<ScoreBar />
	{#if app.community.length > app.communityShown.length}<p class="faint small">{app.t('scores.hidden', { n: app.community.length - app.communityShown.length })}</p>{/if}

	{#if !app.settings.recommendations.social}
		<div class="card">
			<p>{app.t('community.disabled')}</p>
			<button onclick={() => app.go({ name: 'settings', tab: 'recommendations' })}>{app.t('nav.settings')}</button>
		</div>
	{:else if app.communityLoading && !app.community.length}
		<p class="muted">{app.t('community.reading')}</p>
	{:else if !app.community.length}
		<p class="muted">{app.communityError ?? app.t('community.notYet')}</p>
	{/if}

	<div class="list">
		{#each app.communityShown as pick (pick.title.jwId)}
			<div class="pick card">
				<PosterCard title={pick.title} compact />
				<div class="quotes">
					<div class="row">
						<strong>{pick.title.title}</strong>
						<span class="pill">{app.t(pick.mentions > 1 ? 'community.mentions' : 'community.mentionsOne', { n: pick.mentions })}</span>
					</div>
					{#if pick.title.description}<p class="muted desc">{pick.title.description}</p>{/if}
					{#each pick.quotes.slice(0, 3) as quote}
						<blockquote>
							“{quote.text}”
							<button class="source ghost" onclick={() => api.openExternal(quote.url)}>— {quote.source} ↗</button>
						</blockquote>
					{/each}
				</div>
			</div>
		{/each}
	</div>

	{#if sites.length}
		<section class="sites">
			<h2>{app.t('community.sites')}</h2>
			<p class="muted small">{app.t('community.sitesHint')}</p>
			<div class="site-list">
				{#each sites as site (site.name)}
					<div class="site">
						<strong>{site.name}</strong>
						<button class="ghost small" onclick={() => api.openExternal(site.films)}>{app.t('community.siteFilms')} ↗</button>
						{#if site.series}{@const series = site.series}<button class="ghost small" onclick={() => api.openExternal(series)}>{app.t('community.siteSeries')} ↗</button>{/if}
					</div>
				{/each}
			</div>
		</section>
	{/if}
</div>

<style>
	.sites {
		margin-top: 32px;
	}
	.site-list {
		display: flex;
		flex-wrap: wrap;
		gap: 10px;
	}
	.site {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 8px 12px;
		border: 1px solid var(--line);
		border-radius: 10px;
	}
	.small {
		font-size: 12px;
	}
	.list {
		display: flex;
		flex-direction: column;
		gap: 14px;
		margin-top: 18px;
	}
	.pick {
		display: flex;
		gap: 18px;
	}
	.quotes {
		flex: 1;
		min-width: 0;
	}
	.desc {
		font-size: 13px;
		display: -webkit-box;
		-webkit-line-clamp: 3;
		line-clamp: 3;
		-webkit-box-orient: vertical;
		overflow: hidden;
	}
	blockquote {
		margin: 10px 0 0;
		padding: 8px 12px;
		border-left: 3px solid var(--accent-2);
		background: var(--bg);
		border-radius: 0 8px 8px 0;
		color: var(--fg-2);
		font-size: 13px;
		user-select: text;
	}
	.source {
		font-size: 12px;
		padding: 2px 6px;
		color: var(--fg-3);
	}
</style>
