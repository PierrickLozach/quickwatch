// Recommendations that depend on when you watch.
//
// Every viewing session is weighted by how close it is to "now" in the week
// (same hour of the day, same day or same kind of day) and by how recent it
// is. That gives, for this moment: what you usually resume, whether you watch
// series or films, the genres you pick and how long you watch.

import type { Library, Title, WatchItem } from './types';
import { normalizeTitle } from './titles';

const HOUR = 3_600_000;
const DAY = 24 * HOUR;
const HALF_LIFE_DAYS = 60;

export type DayPart = 'morning' | 'afternoon' | 'evening' | 'night';

export function dayPart(date: Date): DayPart {
	const h = date.getHours();
	if (h >= 5 && h < 12) return 'morning';
	if (h >= 12 && h < 18) return 'afternoon';
	if (h >= 18 && h < 23) return 'evening';
	return 'night';
}

/** Friday evening counts as the weekend; Sunday evening does not. */
export function isWeekendMoment(date: Date): boolean {
	const day = date.getDay();
	const h = date.getHours();
	if (day === 6) return true;
	if (day === 0) return h < 18;
	if (day === 5) return h >= 18;
	return false;
}

function hourDistance(a: Date, b: Date): number {
	const ha = a.getHours() + a.getMinutes() / 60;
	const hb = b.getHours() + b.getMinutes() / 60;
	const d = Math.abs(ha - hb);
	return Math.min(d, 24 - d);
}

/** How much a past session at `then` tells about `now` (0..1). */
export function momentWeight(now: Date, then: Date): number {
	const hours = Math.exp(-(hourDistance(now, then) ** 2) / (2 * 1.5 ** 2));
	let day: number;
	if (now.getDay() === then.getDay()) day = 1;
	else if (isWeekendMoment(now) === isWeekendMoment(then)) day = 0.6;
	else day = 0.2;
	const ageDays = Math.max(0, (now.getTime() - then.getTime()) / DAY);
	const recency = Math.pow(0.5, ageDays / HALF_LIFE_DAYS);
	return hours * day * recency;
}

export interface MomentProfile {
	/** Weighted share of series (0..1) in this time slot. */
	seriesShare: number;
	/** Typical watching time in this slot, in minutes. */
	typicalMinutes: number;
	/** Genres by weight, best first. */
	genres: Array<{ genre: string; weight: number }>;
	/** Library items by affinity for this moment. */
	items: Array<{ key: string; weight: number }>;
	/** Sum of weights: how much evidence there is. */
	evidence: number;
	weekend: boolean;
	part: DayPart;
}

export function profileFor(library: Library, now: Date): MomentProfile {
	const items = new Map<string, number>();
	const genres = new Map<string, number>();
	let seriesWeight = 0;
	let movieWeight = 0;
	let minutesWeighted = 0;
	let evidence = 0;

	for (const session of library.sessions) {
		if (session.seconds < 120 || session.kind === 'live') continue;
		const weight = momentWeight(now, new Date(session.start)) * Math.min(1, session.seconds / 1800);
		if (weight < 0.01) continue;
		evidence += weight;
		items.set(session.key, (items.get(session.key) ?? 0) + weight);
		const item = library.items[session.key];
		const isSeries = session.kind === 'episode' || item?.objectType === 'SHOW';
		const isMovie = session.kind === 'movie' || item?.objectType === 'MOVIE';
		if (isSeries) seriesWeight += weight;
		else if (isMovie) movieWeight += weight;
		minutesWeighted += weight * (session.seconds / 60);
		for (const genre of item?.genres ?? []) {
			if (genre === 'eur') continue; // "made in Europe" is not a taste
			genres.set(genre, (genres.get(genre) ?? 0) + weight);
		}
	}

	const date = now;
	const typed = seriesWeight + movieWeight;
	return {
		seriesShare: typed > 0 ? seriesWeight / typed : defaultSeriesShare(date),
		typicalMinutes: evidence > 0 ? minutesWeighted / evidence : defaultMinutes(date),
		genres: [...genres.entries()].map(([genre, weight]) => ({ genre, weight })).sort((a, b) => b.weight - a.weight),
		items: [...items.entries()].map(([key, weight]) => ({ key, weight })).sort((a, b) => b.weight - a.weight),
		evidence,
		weekend: isWeekendMoment(date),
		part: dayPart(date)
	};
}

/** Without history: series on weekday evenings, films on weekend evenings. */
function defaultSeriesShare(date: Date): number {
	const part = dayPart(date);
	if (part === 'evening') return isWeekendMoment(date) ? 0.35 : 0.65;
	if (part === 'night') return 0.6;
	return 0.55;
}

function defaultMinutes(date: Date): number {
	const part = dayPart(date);
	if (part === 'evening') return isWeekendMoment(date) ? 110 : 60;
	return 45;
}

/** Continue Watching sorted for this moment: what you tend to resume now comes first. */
export function rankContinueWatching(items: WatchItem[], profile: MomentProfile, now: number): WatchItem[] {
	const affinity = new Map(profile.items.map((i) => [i.key, i.weight]));
	const maxAffinity = Math.max(0.0001, ...profile.items.map((i) => i.weight));
	return [...items].sort((a, b) => score(b) - score(a));

	function score(item: WatchItem): number {
		const recency = Math.pow(0.5, (now - item.updatedAt) / (3 * DAY));
		const slot = (affinity.get(item.key) ?? 0) / maxAffinity;
		const started = item.progress && item.progress > 0.02 && !item.finished ? 0.15 : 0;
		return recency * 0.55 + slot * 0.35 + started;
	}
}

export interface Reason {
	key: 'similar' | 'genreMoment' | 'kindMoment' | 'popular';
	params: Record<string, string>;
}

export interface Recommendation {
	title: Title;
	score: number;
	reason: Reason;
}

/** Score catalogue candidates for this moment and drop what was already watched. */
export function rankCandidates(
	candidates: Array<{ title: Title; from: 'similar' | 'genre' | 'popular'; because?: string }>,
	profile: MomentProfile,
	library: Library,
	enabledProviders: Set<string>,
	limit = 20
): Recommendation[] {
	const watchedIds = new Set<string>();
	const watchedNames = new Set<string>();
	for (const item of Object.values(library.items)) {
		if (item.jwId) watchedIds.add(item.jwId);
		watchedNames.add(normalizeTitle(item.title));
	}
	const genreWeight = new Map(profile.genres.map((g) => [g.genre, g.weight]));
	const topGenre = Math.max(0.0001, ...profile.genres.map((g) => g.weight));
	const seen = new Map<string, Recommendation>();

	for (const candidate of candidates) {
		const { title } = candidate;
		if (watchedIds.has(title.jwId) || watchedNames.has(normalizeTitle(title.title))) continue;
		const included = title.offers.some(
			(o) => o.providerId && enabledProviders.has(o.providerId) && ['FLATRATE', 'FREE', 'ADS'].includes(o.monetization)
		);
		if (!included) continue;

		const genreMatch = title.genres.reduce((sum, g) => sum + (genreWeight.get(g) ?? 0), 0) / topGenre;
		const kindMatch = title.objectType === 'SHOW' ? profile.seriesShare : 1 - profile.seriesShare;
		let lengthMatch = 0.5;
		if (title.runtime) {
			const minutes = title.objectType === 'SHOW' ? title.runtime : title.runtime;
			lengthMatch = Math.exp(-((minutes - profile.typicalMinutes) ** 2) / (2 * 45 ** 2));
		}
		const quality = title.imdbScore ? Math.max(0, (title.imdbScore - 5) / 4) : 0.3;
		const sourceBoost = candidate.from === 'similar' ? 0.6 : candidate.from === 'genre' ? 0.3 : 0;
		const score =
			sourceBoost + Math.min(1.5, genreMatch) * 0.5 + kindMatch * 0.6 + lengthMatch * 0.25 + quality * 0.4;

		let reason: Reason;
		if (candidate.from === 'similar' && candidate.because) {
			reason = { key: 'similar', params: { title: candidate.because } };
		} else if (profile.genres.length && title.genres.includes(profile.genres[0].genre)) {
			reason = { key: 'genreMoment', params: { genre: profile.genres[0].genre } };
		} else if (profile.evidence > 0) {
			reason = { key: 'kindMoment', params: { kind: title.objectType } };
		} else {
			reason = { key: 'popular', params: {} };
		}

		const previous = seen.get(title.jwId);
		if (!previous || previous.score < score) seen.set(title.jwId, { title, score, reason });
	}
	return [...seen.values()].sort((a, b) => b.score - a.score).slice(0, limit);
}

/** Titles to base "similar" lookups on: the most watched in this time slot. */
export function seedsFor(profile: MomentProfile, library: Library, count = 3): WatchItem[] {
	const out: WatchItem[] = [];
	for (const { key } of profile.items) {
		const item = library.items[key];
		if (item?.jwId && !out.includes(item)) out.push(item);
		if (out.length >= count) break;
	}
	if (out.length < count) {
		const recent = Object.values(library.items)
			.filter((i) => i.jwId && !out.includes(i))
			.sort((a, b) => b.updatedAt - a.updatedAt);
		out.push(...recent.slice(0, count - out.length));
	}
	return out;
}
