// Scores from IMDb, TMDB and Rotten Tomatoes (via JustWatch), which the
// streaming services themselves do not show.

import type { ScoreFilter, ScoreSource, Title } from './types';

export const DEFAULT_SCORES: ScoreFilter = { source: 'imdb', min: null, minVotes: 1000, sort: 'relevance' };

/** Choices offered for the minimum, per source. */
export const MIN_CHOICES: Record<ScoreSource, number[]> = {
	imdb: [6, 6.5, 7, 7.5, 8, 8.5],
	tmdb: [6, 6.5, 7, 7.5, 8, 8.5],
	rottenTomatoes: [60, 70, 80, 90, 95]
};

export function scoreOf(title: Title, source: ScoreSource): number | null {
	const s = title.scores;
	if (!s) return source === 'imdb' ? title.imdbScore : null;
	if (source === 'imdb') return s.imdb;
	if (source === 'tmdb') return s.tmdb;
	return s.rottenTomatoes;
}

export function formatScore(value: number | null, source: ScoreSource): string {
	if (value == null) return '–';
	return source === 'rottenTomatoes' ? `${Math.round(value)} %` : value.toFixed(1);
}

/** Does the title pass the filter? Titles without that score are left out once a minimum is set. */
export function passes(title: Title, filter: ScoreFilter): boolean {
	if (filter.min == null) return true;
	const value = scoreOf(title, filter.source);
	if (value == null || value < filter.min) return false;
	if (filter.source === 'imdb' && filter.minVotes > 0 && (title.scores?.imdbVotes ?? 0) < filter.minVotes) return false;
	return true;
}

/** Filter, then sort by score when asked (stable: equal scores keep their order). */
export function applyScores<T>(items: T[], filter: ScoreFilter, titleOf: (item: T) => Title): T[] {
	const kept = items.filter((item) => passes(titleOf(item), filter));
	if (filter.sort !== 'score') return kept;
	return kept
		.map((item, index) => ({ item, index, value: scoreOf(titleOf(item), filter.source) }))
		.sort((a, b) => (b.value ?? -1) - (a.value ?? -1) || a.index - b.index)
		.map((entry) => entry.item);
}

/** The same minimum as a JustWatch query filter, so the server returns enough matches. */
export function serverFilter(filter: ScoreFilter): Record<string, unknown> {
	if (filter.min == null) return {};
	if (filter.source === 'imdb') {
		return { imdbScore: { min: filter.min }, ...(filter.minVotes > 0 ? { imdbVotes: { min: filter.minVotes } } : {}) };
	}
	if (filter.source === 'rottenTomatoes') return { tomatoMeter: { min: filter.min } };
	return {};
}
