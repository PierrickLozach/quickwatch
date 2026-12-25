// Community picks: what people recommend to each other on Reddit and Lemmy,
// read in the user's language, matched to the catalogue and to their services.

import { api } from './api';
import { bestMatch, search, type Locale } from './justwatch';
import type { CommunityPick, Library, Provider, Title } from './types';
import { normalizeTitle } from './titles';

// ---------------------------------------------------------------------------
// Language detection (stop words; good enough to keep comments in a language)

const STOPWORDS: Record<string, string[]> = {
	en: ['the', 'and', 'is', 'you', 'that', 'it', 'of', 'to', 'this', 'with', 'watch', 'was', 'for', 'but', 'have', 'great', 'show'],
	fr: ['le', 'la', 'les', 'et', 'est', 'une', 'des', 'du', 'que', 'pas', 'pour', 'qui', 'je', 'vous', 'très', 'avec', 'série', 'c\'est', 'mais', 'sur'],
	de: ['der', 'die', 'das', 'und', 'ist', 'nicht', 'ich', 'mit', 'ein', 'eine', 'auch', 'sehr', 'aber', 'wenn', 'auf', 'serie'],
	es: ['el', 'la', 'los', 'las', 'y', 'es', 'que', 'una', 'por', 'con', 'muy', 'pero', 'para', 'serie', 'película', 'lo'],
	it: ['il', 'lo', 'la', 'gli', 'e', 'è', 'che', 'una', 'non', 'per', 'con', 'molto', 'ma', 'serie', 'anche', 'sono'],
	pt: ['o', 'a', 'os', 'as', 'e', 'é', 'que', 'uma', 'não', 'para', 'com', 'muito', 'mas', 'série', 'filme', 'você'],
	nl: ['de', 'het', 'een', 'en', 'is', 'niet', 'ik', 'met', 'maar', 'ook', 'heel', 'serie', 'zijn', 'van', 'je', 'dat']
};

export function detectLanguage(text: string): string | null {
	const words = text
		.toLowerCase()
		.replace(/[^\p{L}'\s]/gu, ' ')
		.split(/\s+/)
		.filter(Boolean);
	if (words.length < 4) return null;
	let best: string | null = null;
	let bestScore = 0;
	let second = 0;
	for (const [lang, list] of Object.entries(STOPWORDS)) {
		const set = new Set(list);
		const score = words.filter((w) => set.has(w)).length / words.length;
		if (score > bestScore) {
			second = bestScore;
			bestScore = score;
			best = lang;
		} else if (score > second) {
			second = score;
		}
	}
	return bestScore >= 0.08 && bestScore > second * 1.2 ? best : null;
}

// ---------------------------------------------------------------------------
// Title candidates in free text

export interface Candidate {
	name: string;
	year: number | null;
	/** Found in plain text (capitalised words) rather than marked as a title. */
	weak?: boolean;
}

const NOT_TITLES = new Set(
	[
		'netflix', 'prime', 'prime video', 'amazon', 'disney', 'disney+', 'hbo', 'max', 'hbo max', 'canal+', 'canal', 'apple tv', 'hulu',
		'youtube', 'edit', 'spoiler', 'spoilers', 'imdb', 'reddit', 'tl;dr', 'update', 'thanks', 'merci', 'lol', 'ps', 'nsfw', 'saison',
		'season', 'episode', 'film', 'films', 'movie', 'movies', 'serie', 'series', 'série', 'séries', 'oui', 'non', 'yes', 'no', 'this', 'that'
	].map((s) => s.toLowerCase())
);

function plausible(name: string): boolean {
	const trimmed = name.trim();
	if (trimmed.length < 2 || trimmed.length > 70) return false;
	if (NOT_TITLES.has(trimmed.toLowerCase())) return false;
	if (/^(https?:|www\.|u\/|r\/|@)/i.test(trimmed)) return false;
	const words = trimmed.split(/\s+/);
	if (words.length > 9) return false;
	// Titles start with a capital letter, a digit or a quote.
	return /^[\p{Lu}\d"«“'(]/u.test(trimmed);
}

function cleanCandidate(raw: string): Candidate | null {
	let name = raw
		.replace(/^[\s\-–—*•·>#\d.)]+/, '')
		.replace(/[«»“”"]/g, '')
		.trim();
	let year: number | null = null;
	const yearMatch = name.match(/\((19[0-9]{2}|20[0-9]{2})\)/) || name.match(/\b(19[0-9]{2}|20[0-9]{2})\s*$/);
	if (yearMatch) {
		year = Number(yearMatch[1]);
		name = name.replace(yearMatch[0], '').trim();
	}
	// "Title - why it is good", "Title: description", "Title, easily".
	name = name.split(/\s[-–—]\s|:\s|\s\/\s|,\s|\s\|\s|!|\?/)[0].replace(/[.;,]+$/, '').trim();
	name = name.replace(/\s*\((?:tv|series|série|mini-?série|miniseries|film|movie|doc)[^)]*\)$/i, '').trim();
	return plausible(name) ? { name, year } : null;
}

// Words that join the words of a title ("Lord of the Rings", "Le Bureau des légendes").
const CONNECTORS = new Set(
	'of the and a an in on to for at by with from de la le les des du et à au aux en sur y el los las del con di il lo e da do dos das der die das und von im vom zum van het een op met &'.split(' ')
);
// Capitalised words that start sentences without being titles.
const STARTERS = new Set(
	('i it its this that these those the you your we my me he she they if but and so or also just edit thanks thank yes no ok okay maybe honestly ' +
		'definitely personally lol imo imho also anything everything nothing some any try check watch seen love loved great good best ' +
		'je j il elle on ce cet cette ces les le la un une moi perso merci oui non mais et donc sinon franchement personnellement regarde essaie ' +
		'ich du er sie es wir das die der ein eine aber und auch ja nein danke ' +
		'yo tu el ella eso esto pero y si no gracias ' +
		'io tu lui lei questo quello ma e si no grazie ' +
		'eu tu ele ela isso isto mas e sim não obrigado ' +
		'ik jij hij zij het dat maar en ja nee bedankt').split(' ')
);

function stripToken(token: string): string {
	return token.replace(/^[("'«“‘\[]+|[)"'»”’\],.;:!?…]+$/g, '');
}

function isStarter(word: string): boolean {
	const lower = word.toLowerCase().replace(/’/g, "'");
	return STARTERS.has(lower) || STARTERS.has(lower.split("'")[0]);
}

function isCapitalised(word: string): boolean {
	return /^[\p{Lu}\d]/u.test(word);
}

/** Runs of capitalised words in plain text: "A Muppet Christmas Carol", "Ozark". */
export function capitalisedRuns(text: string): string[] {
	const runs: string[] = [];
	for (const sentence of text.split(/[.!?\n;()]+/)) {
		const raw = sentence.split(/\s+/).filter((t) => stripToken(t));
		const words = raw.map(stripToken);
		let run: string[] = [];
		const flush = () => {
			while (run.length && CONNECTORS.has(run[run.length - 1].toLowerCase())) run.pop();
			if (run.length) {
				const single = run.length === 1;
				const first = run[0].toLowerCase();
				const allCapsShort = single && /^[\p{Lu}]{2,4}$/u.test(run[0]);
				if (!allCapsShort && !(single && isStarter(first))) {
					runs.push(run.join(' '));
					// "X and Y" may be one title ("Pride and Prejudice") or two:
					// keep both readings, the catalogue match decides.
					const parts = run.join(' ').split(/\s+(?:and|et|und|y|e|en|&)\s+/i);
					if (parts.length > 1) for (const part of parts) if (part && !(part.split(' ').length === 1 && isStarter(part))) runs.push(part);
				}
			}
			run = [];
		};
		words.forEach((word, index) => {
			const boundary = /[,;:!?…)»”"]$/.test(raw[index]) || index === words.length - 1;
			if (isCapitalised(word)) {
				// Drop a sentence starter in front of a title: "I loved Severance".
				if (!run.length && index === 0 && isStarter(word) && !CONNECTORS.has(word.toLowerCase())) return;
				run.push(word);
				if (boundary || run.length >= 7) flush();
			} else if (run.length && CONNECTORS.has(word.toLowerCase())) {
				run.push(word);
			} else if (run.length && CONNECTORS.has(run[run.length - 1].toLowerCase()) && boundary && word.length > 2) {
				// Sentence-case titles: "Le Bureau des légendes", "La casa de papel".
				run.push(word);
				flush();
			} else {
				flush();
			}
		});
		flush();
	}
	return runs;
}

/** Titles mentioned in a comment: marked text, list items, quotes, "Title (2019)", short answers. */
export function extractCandidates(body: string, marks: string[] = []): Candidate[] {
	const found: Candidate[] = [];
	const add = (raw: string, weak = false) => {
		const candidate = cleanCandidate(raw);
		if (candidate && !found.some((c) => normalizeTitle(c.name) === normalizeTitle(candidate.name))) {
			found.push(weak ? { ...candidate, weak: true } : candidate);
		}
	};
	for (const mark of marks) add(mark);
	// Markdown (Lemmy): **bold**, *italic*, _italic_, [link](url)
	for (const match of body.matchAll(/\*\*([^*\n]{2,80})\*\*|(?<![*\w])\*([^*\n]{2,80})\*(?!\*)|(?<!\w)_([^_\n]{2,80})_(?!\w)|\[([^\]\n]{2,80})\]\([^)]+\)/g)) {
		add(match[1] || match[2] || match[3] || match[4]);
	}
	for (const match of body.matchAll(/[«“"]([^»”"\n]{2,70})[»”"]/g)) add(match[1]);
	for (const match of body.matchAll(/([\p{Lu}\d][^\n()]{1,60}?)\s*\((19\d{2}|20\d{2})\)/gu)) add(`${match[1]} (${match[2]})`);
	for (const line of body.split('\n')) {
		const trimmed = line.trim();
		if (/^([-*•·]|\d{1,2}[.)])\s+\S/.test(trimmed)) add(trimmed);
	}
	const flat = body.trim();
	if (flat && flat.length <= 60 && !flat.includes('\n')) add(flat);
	if (!found.length) {
		for (const run of capitalisedRuns(body)) add(run, true);
	}
	return found.slice(0, 15);
}

// ---------------------------------------------------------------------------
// Sources

export interface Sources {
	reddit: string[];
	lemmy: Array<{ instance: string; community: string }>;
	/** Words in post titles that ask for recommendations. */
	ask: RegExp;
}

// Communities checked on 25/12/2026 (active, right language). Lemmy-compatible
// communities hosted elsewhere (PieFed, lemmy.eco.br, lemy.nl) are read through
// lemmy.world with "name@instance".
export const SOURCES: Record<string, Sources> = {
	fr: {
		reddit: ['CineSeries', 'CinemaFrancais', 'france'],
		lemmy: [{ instance: 'jlai.lu', community: 'cineseries' }],
		ask: /recommand|conseil|suggestion|quoi regarder|que regarder|à voir|a voir|vous me conseillez|des (films|séries) comme|pépite|cherche (une|un|des) (film|série)|ce mois-ci j'ai regardé|fil mensuel|meilleur(e)?s? (film|série)/i
	},
	en: {
		reddit: ['MovieSuggestions', 'televisionsuggestions', 'MovieRecommendations', 'tvsuggestions', 'PickMyNextShow'],
		lemmy: [
			{ instance: 'lemmy.world', community: 'movies@piefed.social' },
			{ instance: 'lemmy.world', community: 'television@piefed.social' },
			{ instance: 'lemmy.world', community: 'movies' },
			{ instance: 'lemmy.world', community: 'tvmovies@lemmy.dbzer0.com' }
		],
		ask: /recommend|suggest|looking for|what (should|to) watch|shows like|movies like|similar to|hidden gem|requesting|best .* (show|movie|series)/i
	},
	de: {
		reddit: ['Filme', 'serienjunkies', 'de_netflix'],
		lemmy: [{ instance: 'feddit.org', community: 'Filme_und_Serien' }],
		ask: /empfehl|tipp|serientipp|filmtipp|was soll ich (schauen|gucken)|ähnlich wie|was schaust du/i
	},
	es: {
		reddit: ['peliculas', 'esSeries'],
		lemmy: [],
		ask: /recomienda|recomendaci|sugerencia|qué ver|que ver|busco|parecidas? a/i
	},
	it: {
		reddit: ['cinemaIT', 'CinemaeTVItalia'],
		lemmy: [{ instance: 'feddit.it', community: 'cinema_serietv' }],
		ask: /consigl|suggeriment|cosa guardare|cerco|simili a/i
	},
	pt: {
		reddit: ['filmes', 'filmeseseries'],
		lemmy: [{ instance: 'lemmy.world', community: 'filmeseseries@lemmy.eco.br' }],
		ask: /indica|recomend|sugest|o que assistir|o que ver|procuro|parecid/i
	},
	nl: {
		reddit: ['FilmsEnSeries'],
		lemmy: [{ instance: 'lemmy.world', community: 'films@lemy.nl' }],
		ask: /kijktip|aanrader|aanrad|tip|wat (moet|kan) ik kijken|films zoals|series zoals/i
	}
};

export function setSources(overrides: Partial<Record<string, Partial<Sources>>>) {
	for (const [lang, value] of Object.entries(overrides)) {
		if (!value) continue;
		SOURCES[lang] = { ...(SOURCES[lang] ?? { reddit: [], lemmy: [], ask: /recommend/i }), ...value } as Sources;
	}
}

// ---------------------------------------------------------------------------
// Fetching

export interface Mention {
	candidate: Candidate;
	/** What the comment says it is ("season 2" -> SHOW), if anything. */
	kind?: 'MOVIE' | 'SHOW' | null;
	text: string;
	score: number;
	source: string;
	url: string;
}

interface RedditPage {
	posts: Array<{ title: string; permalink: string; score: number; comments: number; body: string; marks?: string[] }>;
	comments: Array<{ score: number; depth: number; body: string; marks?: string[] }>;
}

interface LemmyPosts {
	posts: Array<{ post: { id: number; name: string; body?: string; ap_id: string }; counts: { score: number; comments: number } }>;
}

interface LemmyComments {
	comments: Array<{ comment: { content: string; path: string }; counts: { score: number } }>;
}

const SHOW_WORDS = /\b(seasons?|saisons?|staffeln?|temporadas?|stagion[ei]|seizoen(en)?|episodes?|[ée]pisodes?|folgen?|series|s[ée]ries?|serie|show|shows|miniseries|mini-s[ée]rie)\b/i;
const MOVIE_WORDS = /\b(film|films|movie|movies|pel[ií]culas?|filmes?|kino|cin[ée]ma)\b/i;

export function kindHint(text: string): 'MOVIE' | 'SHOW' | null {
	const show = SHOW_WORDS.test(text);
	const movie = MOVIE_WORDS.test(text);
	return show && !movie ? 'SHOW' : movie && !show ? 'MOVIE' : null;
}

/** Plain text for quotes: no Markdown marks, links or spoiler tags. */
export function plain(text: string): string {
	return text
		.replace(/\[([^\]]+)\]\([^)]+\)/g, '$1')
		.replace(/>!|!</g, '')
		.replace(/(\*\*|__|\*|_|~~|`)/g, '')
		.replace(/^\s*>\s?/gm, '')
		.replace(/^#+\s*/gm, '');
}

function snippet(text: string): string {
	const flat = plain(text).replace(/\s+/g, ' ').trim();
	return flat.length > 220 ? flat.slice(0, 217) + '…' : flat;
}

function mentionsFrom(body: string, marks: string[] | undefined, score: number, source: string, url: string, lang: string): Mention[] {
	const detected = detectLanguage(body);
	// Keep the comment if it is in the wanted language, or too short to tell.
	if (detected && detected !== lang) return [];
	const kind = kindHint(body);
	return extractCandidates(body, marks).map((candidate) => ({ candidate, kind, text: snippet(body), score, source, url }));
}

async function redditMentions(sub: string, sources: Sources, lang: string, maxThreads: number): Promise<Mention[]> {
	const listing = await api.reddit<RedditPage>(`https://www.reddit.com/r/${encodeURIComponent(sub)}/top/?t=month`);
	const threads = listing.posts
		.filter((p) => sources.ask.test(p.title) && p.comments >= 3)
		.sort((a, b) => b.comments - a.comments)
		.slice(0, maxThreads);
	const out: Mention[] = [];
	for (const thread of threads) {
		const url = thread.permalink.startsWith('http') ? thread.permalink : `https://www.reddit.com${thread.permalink}`;
		try {
			const page = await api.reddit<RedditPage>(url);
			for (const comment of page.comments) {
				if (comment.depth > 1 || comment.score < 1) continue;
				out.push(...mentionsFrom(comment.body, comment.marks, comment.score, `r/${sub}`, url, lang));
			}
		} catch {
			// One thread failing does not stop the others.
		}
	}
	return out;
}

async function lemmyMentions(instance: string, community: string, sources: Sources, lang: string, maxThreads: number): Promise<Mention[]> {
	const posts = await api.lemmy<LemmyPosts>(instance, '/api/v3/post/list', {
		community_name: community,
		sort: 'TopMonth',
		limit: 40
	});
	const threads = posts.posts
		.filter((p) => sources.ask.test(p.post.name) && p.counts.comments >= 2)
		.sort((a, b) => b.counts.comments - a.counts.comments)
		.slice(0, maxThreads);
	const out: Mention[] = [];
	for (const thread of threads) {
		try {
			const comments = await api.lemmy<LemmyComments>(instance, '/api/v3/comment/list', {
				post_id: thread.post.id,
				sort: 'Top',
				max_depth: 2,
				limit: 50,
				type_: 'All'
			});
			for (const c of comments.comments) {
				const depth = c.comment.path.split('.').length - 1;
				if (depth > 1) continue;
				out.push(...mentionsFrom(c.comment.content, undefined, Math.max(1, c.counts.score), `${community}@${instance}`, thread.post.ap_id, lang));
			}
		} catch {
			// ignore
		}
	}
	return out;
}

export async function gatherMentions(languages: string[], maxThreads = 4): Promise<Mention[]> {
	const jobs: Array<Promise<Mention[]>> = [];
	for (const lang of languages) {
		const sources = SOURCES[lang];
		if (!sources) continue;
		for (const sub of sources.reddit) jobs.push(redditMentions(sub, sources, lang, maxThreads).catch(() => []));
		for (const l of sources.lemmy) jobs.push(lemmyMentions(l.instance, l.community, sources, lang, maxThreads).catch(() => []));
	}
	return (await Promise.all(jobs)).flat();
}

// ---------------------------------------------------------------------------
// Matching and ranking

export interface Aggregated {
	candidate: Candidate;
	weight: number;
	mentions: Mention[];
	/** Majority of the kind hints, if clear. */
	kind: 'MOVIE' | 'SHOW' | null;
}

/** Group mentions of the same title; a comment's votes count, a little. */
export function aggregate(mentions: Mention[]): Aggregated[] {
	const groups = new Map<string, Aggregated>();
	for (const mention of mentions) {
		const key = normalizeTitle(mention.candidate.name);
		if (!key) continue;
		const group = groups.get(key) ?? { candidate: mention.candidate, weight: 0, mentions: [], kind: null };
		group.weight += (mention.candidate.weak ? 0.5 : 1) * (1 + Math.log2(1 + Math.max(0, mention.score)));
		if (!group.candidate.year && mention.candidate.year) group.candidate = mention.candidate;
		group.mentions.push(mention);
		groups.set(key, group);
	}
	for (const group of groups.values()) {
		const shows = group.mentions.filter((m) => m.kind === 'SHOW').length;
		const movies = group.mentions.filter((m) => m.kind === 'MOVIE').length;
		group.kind = shows > movies ? 'SHOW' : movies > shows ? 'MOVIE' : null;
	}
	return [...groups.values()].sort((a, b) => b.weight - a.weight);
}

export async function resolvePicks(
	groups: Aggregated[],
	locale: Locale,
	providers: Provider[],
	enabled: Set<string>,
	library: Library,
	maxLookups = 40
): Promise<CommunityPick[]> {
	const watched = new Set(Object.values(library.items).map((i) => i.jwId).filter(Boolean) as string[]);
	const picks = new Map<string, CommunityPick>();
	for (const group of groups.slice(0, maxLookups)) {
		let match: Title | null = null;
		try {
			const results = await search(group.candidate.name, locale, providers, 5);
			match =
				bestMatch(results, group.candidate.name, { year: group.candidate.year, objectType: group.kind }) ??
				(group.kind ? null : bestMatch(results, group.candidate.name, { year: group.candidate.year }));
		} catch {
			continue;
		}
		if (!match || watched.has(match.jwId)) continue;
		const onMyServices = match.offers.some((o) => o.providerId && enabled.has(o.providerId));
		const score = group.weight * (onMyServices ? 1.5 : 1);
		const existing = picks.get(match.jwId);
		const quotes = group.mentions
			.sort((a, b) => b.score - a.score)
			.slice(0, 3)
			.map((m) => ({ text: m.text, source: m.source, url: m.url, score: m.score }));
		if (existing) {
			existing.mentions += group.mentions.length;
			existing.score += score;
			existing.quotes.push(...quotes);
		} else {
			picks.set(match.jwId, { title: match, mentions: group.mentions.length, score, quotes });
		}
	}
	return [...picks.values()].filter((p) => p.mentions >= 2 || p.score >= 4).sort((a, b) => b.score - a.score);
}
