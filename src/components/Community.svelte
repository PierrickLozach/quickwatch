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
</div>

<style>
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
