<script lang="ts">
	import { app } from '../lib/app.svelte';
	import { MIN_CHOICES } from '../lib/scores';
	import type { ScoreSource } from '../lib/types';

	let { onchange }: { onchange?: () => void } = $props();
	const filter = $derived(app.settings.scores);

	async function update(patch: Partial<typeof app.settings.scores>) {
		const next = { ...app.settings.scores, ...patch };
		// A minimum on another scale does not carry over.
		if (patch.source && patch.source !== app.settings.scores.source) next.min = null;
		app.settings.scores = next;
		await app.saveSettings();
		onchange?.();
	}

	function label(source: ScoreSource, value: number) {
		return source === 'rottenTomatoes' ? `≥ ${value} %` : `≥ ${value.toFixed(1)}`;
	}
</script>

<div class="bar" role="group" aria-label={app.t('scores.title')}>
	<span class="muted">{app.t('scores.title')}</span>
	<select value={filter.source} onchange={(e) => update({ source: (e.target as HTMLSelectElement).value as ScoreSource })} aria-label={app.t('scores.source')}>
		<option value="imdb">IMDb</option>
		<option value="rottenTomatoes">Rotten Tomatoes</option>
		<option value="tmdb">TMDB</option>
	</select>
	<select
		value={filter.min == null ? '' : String(filter.min)}
		onchange={(e) => {
			const v = (e.target as HTMLSelectElement).value;
			update({ min: v === '' ? null : Number(v) });
		}}
		aria-label={app.t('scores.minimum')}
	>
		<option value="">{app.t('scores.any')}</option>
		{#each MIN_CHOICES[filter.source] as value}<option value={String(value)}>{label(filter.source, value)}</option>{/each}
	</select>
	{#if filter.source === 'imdb' && filter.min != null}
		<select value={String(filter.minVotes)} onchange={(e) => update({ minVotes: Number((e.target as HTMLSelectElement).value) })} aria-label={app.t('scores.votes')}>
			<option value="0">{app.t('scores.votesAny')}</option>
			<option value="1000">{app.t('scores.votesMin', { n: '1 000' })}</option>
			<option value="10000">{app.t('scores.votesMin', { n: '10 000' })}</option>
			<option value="100000">{app.t('scores.votesMin', { n: '100 000' })}</option>
		</select>
	{/if}
	<select value={filter.sort} onchange={(e) => update({ sort: (e.target as HTMLSelectElement).value as 'relevance' | 'score' })} aria-label={app.t('scores.sort')}>
		<option value="relevance">{app.t('scores.sortRelevance')}</option>
		<option value="score">{app.t('scores.sortScore')}</option>
	</select>
</div>

<style>
	.bar {
		display: flex;
		align-items: center;
		gap: 6px;
		flex-wrap: wrap;
		font-size: 13px;
	}
	select {
		padding: 5px 8px;
		font-size: 13px;
	}
</style>
