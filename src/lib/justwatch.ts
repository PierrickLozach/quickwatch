// JustWatch catalogue: one search across every service, with direct links.

import { api } from './api';
import { providerForPackage } from './providers';
import type { Offer, Provider, Title } from './types';
import { normalizeTitle, titleSimilarity } from './titles';

const TITLE_FIELDS = `
	id
	objectType
	content(country: $country, language: $language) {
		title originalReleaseYear posterUrl shortDescription runtime
		genres { shortName }
		scoring { imdbScore imdbVotes tmdbScore tomatoMeter certifiedFresh }
	}
	offers(country: $country, platform: WEB) {
		monetizationType standardWebURL
		package { technicalName clearName }
	}`;

const SEARCH = `query Search($country: Country!, $language: Language!, $first: Int!, $filter: TitleFilter) {
	popularTitles(country: $country, first: $first, filter: $filter) { edges { node { ${TITLE_FIELDS} } } }
}`;

const POPULAR = `query Popular($country: Country!, $language: Language!, $first: Int!, $filter: TitleFilter) {
	popularTitles(country: $country, first: $first, filter: $filter, sortBy: POPULAR) { edges { node { ${TITLE_FIELDS} } } }
}`;

const SIMILAR = `query Similar($id: ID!, $country: Country!, $language: Language!, $first: Int!) {
	node(id: $id) {
		... on Movie { similarTitlesV2(country: $country, first: $first) { edges { node { ${TITLE_FIELDS} } } } }
		... on Show { similarTitlesV2(country: $country, first: $first) { edges { node { ${TITLE_FIELDS} } } } }
	}
}`;

interface RawNode {
	id: string;
	objectType: string;
	content: {
		title: string;
		originalReleaseYear: number | null;
		posterUrl: string | null;
		shortDescription: string | null;
		runtime: number | null;
		genres: Array<{ shortName: string }>;
		scoring: { imdbScore?: number | null; imdbVotes?: number | null; tmdbScore?: number | null; tomatoMeter?: number | null; certifiedFresh?: boolean | null } | null;
	};
	offers: Array<{ monetizationType: string; standardWebURL: string; package: { technicalName: string; clearName: string } }>;
}

type Edges = { edges: Array<{ node: RawNode }> };

const MONETIZATION_RANK: Record<string, number> = { FLATRATE: 0, FREE: 1, ADS: 2, RENT: 3, BUY: 4 };

export function posterUrl(path: string | null, size: 's166' | 's332' | 's592' = 's332'): string | null {
	if (!path) return null;
	return `https://images.justwatch.com${path.replace('{profile}', size).replace('{format}', 'webp')}`;
}

export function toTitle(node: RawNode, providers: Provider[]): Title | null {
	if (!node?.content?.title || (node.objectType !== 'MOVIE' && node.objectType !== 'SHOW')) return null;
	const best = new Map<string, Offer>();
	for (const raw of node.offers ?? []) {
		if (!raw.standardWebURL?.startsWith('https://')) continue;
		// JustWatch's own channels are not streaming services.
		if (raw.package.technicalName.startsWith('justwatch')) continue;
		const provider = providerForPackage(providers, raw.package.technicalName);
		const key = provider?.id ?? raw.package.technicalName;
		const offer: Offer = {
			providerId: provider?.id ?? null,
			packageName: raw.package.clearName,
			technicalName: raw.package.technicalName,
			monetization: raw.monetizationType,
			url: raw.standardWebURL
		};
		const previous = best.get(key);
		if (!previous || (MONETIZATION_RANK[offer.monetization] ?? 9) < (MONETIZATION_RANK[previous.monetization] ?? 9)) {
			best.set(key, offer);
		}
	}
	return {
		jwId: node.id,
		objectType: node.objectType as 'MOVIE' | 'SHOW',
		title: node.content.title,
		year: node.content.originalReleaseYear ?? null,
		poster: posterUrl(node.content.posterUrl),
		description: node.content.shortDescription ?? null,
		runtime: node.content.runtime ?? null,
		genres: (node.content.genres ?? []).map((g) => g.shortName),
		imdbScore: node.content.scoring?.imdbScore ?? null,
		scores: {
			imdb: node.content.scoring?.imdbScore ?? null,
			imdbVotes: node.content.scoring?.imdbVotes ?? null,
			tmdb: node.content.scoring?.tmdbScore ?? null,
			rottenTomatoes: node.content.scoring?.tomatoMeter ?? null,
			certifiedFresh: node.content.scoring?.certifiedFresh === true
		},
		offers: [...best.values()].sort(
			(a, b) => (MONETIZATION_RANK[a.monetization] ?? 9) - (MONETIZATION_RANK[b.monetization] ?? 9)
		)
	};
}

function edgesToTitles(edges: Edges | undefined, providers: Provider[]): Title[] {
	return (edges?.edges ?? []).map((e) => toTitle(e.node, providers)).filter((t): t is Title => t !== null);
}

export interface Locale {
	country: string;
	language: string;
}

/** In-memory cache: the same search typed twice answers instantly. */
const cache = new Map<string, { at: number; value: Title[] }>();
const CACHE_MS = 30 * 60_000;

async function cached(key: string, run: () => Promise<Title[]>): Promise<Title[]> {
	const hit = cache.get(key);
	if (hit && Date.now() - hit.at < CACHE_MS) return hit.value;
	const value = await run();
	cache.set(key, { at: Date.now(), value });
	if (cache.size > 300) cache.delete(cache.keys().next().value as string);
	return value;
}

async function run<T>(query: string, variables: Record<string, unknown>, attempt = 0): Promise<T> {
	const response = await api.justwatch<T>(query, variables);
	if (response.errors?.length) {
		const message = response.errors[0].message;
		// JustWatch sometimes times out under load: one retry.
		if (attempt === 0 && /deadline|RST_STREAM|unavailable/i.test(message)) {
			await new Promise((r) => setTimeout(r, 800));
			return run<T>(query, variables, 1);
		}
		throw new Error(message);
	}
	if (!response.data) throw new Error('empty response');
	return response.data;
}

export function search(query: string, locale: Locale, providers: Provider[], first = 24): Promise<Title[]> {
	const q = query.trim();
	if (!q) return Promise.resolve([]);
	return cached(`s:${locale.country}:${locale.language}:${q.toLowerCase()}:${first}`, async () => {
		const data = await run<{ popularTitles: Edges }>(SEARCH, {
			country: locale.country,
			language: locale.language,
			first,
			filter: { searchQuery: q }
		});
		return edgesToTitles(data.popularTitles, providers);
	});
}

export interface PopularFilter {
	genres?: string[];
	objectTypes?: Array<'MOVIE' | 'SHOW'>;
	monetizationTypes?: string[];
	imdbScore?: { min: number };
	imdbVotes?: { min: number };
	tomatoMeter?: { min: number };
}

export function popular(filter: PopularFilter, locale: Locale, providers: Provider[], first = 30): Promise<Title[]> {
	const key = `p:${locale.country}:${locale.language}:${JSON.stringify(filter)}:${first}`;
	return cached(key, async () => {
		const data = await run<{ popularTitles: Edges }>(POPULAR, {
			country: locale.country,
			language: locale.language,
			first,
			filter
		});
		return edgesToTitles(data.popularTitles, providers);
	});
}

export function similar(jwId: string, locale: Locale, providers: Provider[], first = 12): Promise<Title[]> {
	return cached(`m:${locale.country}:${locale.language}:${jwId}:${first}`, async () => {
		const data = await run<{ node: { similarTitlesV2?: Edges } | null }>(SIMILAR, {
			id: jwId,
			country: locale.country,
			language: locale.language,
			first
		});
		return edgesToTitles(data.node?.similarTitlesV2, providers);
	});
}

/**
 * Find the catalogue entry for a title seen in a player or a comment.
 * Returns null unless the match is clear (same name, compatible type/year).
 */
export function bestMatch(
	candidates: Title[],
	name: string,
	options: { year?: number | null; objectType?: 'MOVIE' | 'SHOW' | null; providerId?: string | null } = {}
): Title | null {
	let best: { title: Title; score: number } | null = null;
	for (const title of candidates) {
		let score = titleSimilarity(name, title.title);
		if (normalizeTitle(name) === normalizeTitle(title.title)) score += 0.2;
		if (options.year && title.year) score += Math.abs(options.year - title.year) <= 1 ? 0.15 : -0.3;
		if (options.objectType && title.objectType !== options.objectType) score -= 0.25;
		if (options.providerId && title.offers.some((o) => o.providerId === options.providerId)) score += 0.1;
		if (!best || score > best.score) best = { title, score };
	}
	return best && best.score >= 0.95 ? best.title : null;
}

export function enabledPackages(providers: Provider[]): string[] {
	return [...new Set(providers.flatMap((p) => p.justwatch))];
}
