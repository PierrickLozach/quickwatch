import { describe, expect, it } from 'vitest';
import { dayPart, isWeekendMoment, momentWeight, profileFor, rankCandidates, rankContinueWatching } from '../src/lib/recommend';
import { aggregate, detectLanguage, extractCandidates } from '../src/lib/social';
import { bestMatch, toTitle } from '../src/lib/justwatch';
import { BUILTIN } from '../src/lib/providers';
import { dictionaries, missingKeys, placeholdersOf, translate } from '../src/lib/i18n';
import { emptyLibrary } from '../src/lib/tracking';
import type { Library, Title } from '../src/lib/types';

// 2026-12-27 is a Sunday.
const sundayEvening = new Date(2026, 11, 27, 21, 0);
const tuesdayEvening = new Date(2026, 11, 22, 21, 0);
const sundayMorning = new Date(2026, 11, 27, 9, 0);

function library(): Library {
	const lib = emptyLibrary();
	lib.items['netflix:dark'] = {
		key: 'netflix:dark', providerId: 'netflix', kind: 'episode', title: 'Dark', url: 'https://www.netflix.com/title/1', position: 100, finished: false,
		updatedAt: sundayEvening.getTime() - 7 * 86_400_000, source: 'player', genres: ['scf', 'drm'], jwId: 'ts1', objectType: 'SHOW'
	};
	lib.items['canalplus:dune'] = {
		key: 'canalplus:dune', providerId: 'canalplus', kind: 'movie', title: 'Dune', url: 'https://www.canalplus.com/x', position: 100, finished: false,
		updatedAt: sundayEvening.getTime() - 2 * 86_400_000, source: 'player', genres: ['act', 'scf'], jwId: 'tm1', objectType: 'MOVIE'
	};
	// Three Sunday evenings of Dark, Tuesday mornings of Dune.
	for (let week = 1; week <= 3; week++) {
		const start = sundayEvening.getTime() - week * 7 * 86_400_000;
		lib.sessions.push({ key: 'netflix:dark', providerId: 'netflix', kind: 'episode', start, end: start + 3000_000, seconds: 3000 });
		const morning = new Date(2026, 11, 22 - (week - 1) * 7, 10, 0).getTime();
		lib.sessions.push({ key: 'canalplus:dune', providerId: 'canalplus', kind: 'movie', start: morning, end: morning + 6000_000, seconds: 6000 });
	}
	return lib;
}

const title = (id: string, type: 'MOVIE' | 'SHOW', genres: string[], provider = 'netflix', score = 7.5): Title => ({
	jwId: id, objectType: type, title: id, year: 2020, poster: null, description: null, runtime: type === 'SHOW' ? 50 : 120, genres, imdbScore: score,
	scores: { imdb: score, imdbVotes: 50000, tmdb: score - 0.3, rottenTomatoes: Math.round(score * 10), certifiedFresh: false },
	offers: [{ providerId: provider, packageName: provider, technicalName: provider, monetization: 'FLATRATE', url: 'https://x.example/' }]
});

describe('time of day', () => {
	it('classifies moments', () => {
		expect(dayPart(sundayEvening)).toBe('evening');
		expect(dayPart(sundayMorning)).toBe('morning');
		expect(isWeekendMoment(new Date(2026, 11, 25, 20))).toBe(true); // Friday evening
		expect(isWeekendMoment(sundayEvening)).toBe(false); // Sunday evening = school night
		expect(isWeekendMoment(new Date(2026, 11, 26, 15))).toBe(true);
	});
	it('weights the same hour on the same weekday most', () => {
		const lastSunday = new Date(sundayEvening.getTime() - 7 * 86_400_000);
		const lastSundayMorning = new Date(lastSunday.getTime() - 12 * 3600_000);
		expect(momentWeight(sundayEvening, lastSunday)).toBeGreaterThan(momentWeight(sundayEvening, lastSundayMorning) * 5);
		expect(momentWeight(sundayEvening, lastSunday)).toBeGreaterThan(momentWeight(sundayEvening, new Date(lastSunday.getTime() - 180 * 86_400_000)));
	});
	it('learns series on Sunday evenings and films on Tuesday mornings', () => {
		const lib = library();
		const sunday = profileFor(lib, sundayEvening);
		expect(sunday.seriesShare).toBeGreaterThan(0.8);
		expect(sunday.items[0].key).toBe('netflix:dark');
		expect(sunday.genres[0].genre).toBe('scf');
		const tuesdayMorning = profileFor(lib, new Date(2026, 11, 29, 10, 0));
		expect(tuesdayMorning.seriesShare).toBeLessThan(0.2);
		expect(tuesdayMorning.items[0].key).toBe('canalplus:dune');
	});
	it('orders Continue Watching for the moment', () => {
		const lib = library();
		const items = Object.values(lib.items);
		const now = sundayEvening.getTime();
		expect(rankContinueWatching(items, profileFor(lib, sundayEvening), now)[0].key).toBe('netflix:dark');
	});
	it('ranks candidates for the moment and skips watched or unavailable titles', () => {
		const lib = library();
		const profile = profileFor(lib, sundayEvening);
		const ranked = rankCandidates(
			[
				{ title: title('ts1', 'SHOW', ['scf']), from: 'popular' },
				{ title: title('show-scifi', 'SHOW', ['scf', 'drm']), from: 'genre' },
				{ title: title('movie-romance', 'MOVIE', ['rma']), from: 'popular' },
				{ title: title('elsewhere', 'SHOW', ['scf'], 'paramountplus'), from: 'similar', because: 'Dark' }
			],
			profile,
			lib,
			new Set(['netflix', 'canalplus'])
		);
		expect(ranked.map((r) => r.title.jwId)).toEqual(['show-scifi', 'movie-romance']);
		expect(ranked[0].reason.key).toBe('genreMoment');
	});
	it('works without any history', () => {
		const profile = profileFor(emptyLibrary(), tuesdayEvening);
		expect(profile.evidence).toBe(0);
		expect(profile.seriesShare).toBeGreaterThan(0.5);
	});
});

describe('community picks', () => {
	it('detects comment languages', () => {
		expect(detectLanguage("Franchement je vous conseille la série Le Bureau des légendes, c'est très bien écrit et pas du tout ennuyeux")).toBe('fr');
		expect(detectLanguage('You should watch Dark, it is the best show I have seen in years and the ending is great')).toBe('en');
		expect(detectLanguage('Ich kann dir Dark sehr empfehlen, das ist eine richtig gute Serie und nicht nur für Fans')).toBe('de');
		expect(detectLanguage('Dark')).toBeNull();
	});
	it('extracts titles from comments', () => {
		const names = (text: string, marks: string[] = []) => extractCandidates(text, marks).map((c) => c.name);
		expect(names('Je te conseille **Le Bureau des légendes** et *Engrenages*, deux pépites.')).toEqual(['Le Bureau des légendes', 'Engrenages']);
		expect(names('- Dark\n- The Leftovers : incroyable\n1. Mindhunter')).toEqual(['Dark', 'The Leftovers', 'Mindhunter']);
		expect(names('Tu devrais regarder « Baron noir », vraiment.')).toContain('Baron noir');
		expect(extractCandidates('Parasite (2019) is a must')[0]).toEqual({ name: 'Parasite', year: 2019 });
		expect(names('Severance')).toEqual(['Severance']);
		expect(names('Netflix')).toEqual([]);
		expect(names('je sais pas trop, peut-être un truc drôle ?')).toEqual([]);
		expect(names('', ['Fargo', 'https://imdb.com/x'])).toEqual(['Fargo']);
	});
	it('groups mentions and weights votes', () => {
		const m = (name: string, score: number) => ({ candidate: { name, year: null }, text: name, score, source: 'r/x', url: 'https://www.reddit.com/' });
		const groups = aggregate([m('Dark', 10), m('dark', 3), m('Fargo', 1)]);
		expect(groups[0].candidate.name).toBe('Dark');
		expect(groups[0].mentions).toHaveLength(2);
		expect(groups[0].weight).toBeGreaterThan(groups[1].weight);
	});
	it('only accepts clear catalogue matches', () => {
		const candidates = [title('Dune', 'MOVIE', []), title('Dune : Deuxième partie', 'MOVIE', [])];
		candidates[0].title = 'Dune';
		candidates[1].title = 'Dune : Deuxième partie';
		expect(bestMatch(candidates, 'Dune')?.jwId).toBe('Dune');
		expect(bestMatch(candidates, 'Dunkerque')).toBeNull();
	});
	it('maps JustWatch offers to services, best offer first', () => {
		const t = toTitle(
			{
				id: 'tm1', objectType: 'MOVIE',
				content: { title: 'Dune', originalReleaseYear: 2021, posterUrl: '/poster/1/{profile}/dune.{format}', shortDescription: null, runtime: 155, genres: [{ shortName: 'scf' }], scoring: { imdbScore: 8 } },
				offers: [
					{ monetizationType: 'RENT', standardWebURL: 'https://tv.apple.com/x', package: { technicalName: 'itunes', clearName: 'Apple TV Store' } },
					{ monetizationType: 'FLATRATE', standardWebURL: 'https://www.canalplus.com/x', package: { technicalName: 'canalseries', clearName: 'Canal+ Séries' } },
					{ monetizationType: 'FLATRATE', standardWebURL: 'https://www.canalplus.com/y', package: { technicalName: 'canalplus', clearName: 'Canal+' } },
					{ monetizationType: 'FLATRATE', standardWebURL: 'javascript:alert(1)', package: { technicalName: 'netflix', clearName: 'Netflix' } }
				]
			},
			BUILTIN
		)!;
		expect(t.poster).toBe('https://images.justwatch.com/poster/1/s332/dune.webp');
		expect(t.offers.map((o) => o.providerId)).toEqual(['canalplus', 'appletv']);
	});
});

describe('translations', () => {
	it('every language has every key with the same placeholders', () => {
		for (const lang of Object.keys(dictionaries)) {
			expect(missingKeys(lang), lang).toEqual([]);
			for (const [key, text] of Object.entries(dictionaries.en)) {
				expect(placeholdersOf(dictionaries[lang][key] ?? ''), `${lang}:${key}`).toEqual(placeholdersOf(text));
			}
		}
	});
	it('fills placeholders and falls back to English', () => {
		expect(translate('fr', 'cw.minutesLeft', { n: 12 })).toBe('encore 12 min');
		expect(translate('xx', 'nav.home')).toBe('Home');
		expect(translate('fr', 'no.such.key')).toBe('no.such.key');
	});
	it('every key used in the code exists', async () => {
		const { readFileSync, readdirSync } = await import('node:fs');
		const { join } = await import('node:path');
		const files: string[] = [];
		const walk = (dir: string) => {
			for (const entry of readdirSync(dir, { withFileTypes: true })) {
				const path = join(dir, entry.name);
				if (entry.isDirectory()) walk(path);
				else if (/\.(svelte|ts)$/.test(entry.name)) files.push(path);
			}
		};
		walk('src');
		const used = new Set<string>();
		for (const file of files) {
			const text = readFileSync(file, 'utf8');
			for (const m of text.matchAll(/\bt\(\s*'([a-zA-Z0-9_.]+)'/g)) used.add(m[1]);
			for (const m of text.matchAll(/'((?:nav|services|reco|display|update|settings|community|history|cw|search|provider|onboarding|common|kind|offer|palette|home|about|check|state|genre|moment)\.[a-zA-Z0-9_.]+)'/g)) used.add(m[1]);
		}
		const missing = [...used].filter((key) => !(key in dictionaries.en));
		expect(missing).toEqual([]);
		const dynamic = [
			...['general', 'services', 'display', 'recommendations', 'about'].map((t) => `settings.tab.${t}`),
			...['idle', 'checking', 'downloading', 'ready', 'installed', 'error', 'upToDate'].map((p) => `update.phase.${p}`),
			...['external', 'quickwatch', 'restore', 'gaveUp'].map((c) => `display.cause.${c}`),
			...['streamHdrVideo', 'autoEnhanceVideo', 'autoHdr', 'variableRefreshRate'].flatMap((c) => [`check.${c}`, `check.${c}.why`]),
			...['on', 'off', 'default'].map((s) => `state.${s}`),
			...['morning', 'afternoon', 'evening', 'night'].map((m) => `moment.${m}`),
			...['flatrate', 'free', 'ads', 'rent', 'buy'].map((o) => `offer.${o}`),
			...['act', 'ani', 'cmy', 'crm', 'doc', 'drm', 'fml', 'fnt', 'hrr', 'hst', 'msc', 'rly', 'rma', 'scf', 'spt', 'trl', 'war', 'wsn'].map((g) => `genre.${g}`)
		];
		expect(dynamic.filter((key) => !(key in dictionaries.en))).toEqual([]);
	});
});

describe('community details', async () => {
	const { kindHint, plain } = await import('../src/lib/social');
	it('reads series or film from the comment', () => {
		expect(kindHint('Second season of The Gentlemen by Guy Ritchie. Great show!')).toBe('SHOW');
		expect(kindHint('Ce film est une pépite')).toBe('MOVIE');
		expect(kindHint('Dark')).toBeNull();
	});
	it('quotes without Markdown', () => {
		expect(plain('Watch **The Gentlemen** and [Fargo](https://x.y) >!spoiler!<')).toBe('Watch The Gentlemen and Fargo spoiler');
	});
	it('drops JustWatch channels from offers', () => {
		const t = toTitle({ id: 'x', objectType: 'MOVIE', content: { title: 'X', originalReleaseYear: 1, posterUrl: null, shortDescription: null, runtime: null, genres: [], scoring: null }, offers: [{ monetizationType: 'FREE', standardWebURL: 'https://justwatch.tv/x', package: { technicalName: 'justwatchtvplus', clearName: 'JustWatch TV Plus' } }] }, BUILTIN)!;
		expect(t.offers).toEqual([]);
	});
});

describe('titles in plain text', async () => {
	const { capitalisedRuns, extractCandidates } = await import('../src/lib/social');
	it('finds capitalised runs and skips sentence starters', () => {
		// "Rest" is kept: a capitalised first word can be a title ("Ozark grabs you"),
		// the exact catalogue match and the 2-mention rule filter the noise.
		expect(capitalisedRuns("I'm an adult, and will die on this hill: A Muppet Christmas Carol. Rest in peace, Michael Caine.")).toEqual([
			'A Muppet Christmas Carol',
			'Rest in peace',
			'Michael Caine'
		]);
		expect(capitalisedRuns("Ozark grabs you the first episode and doesn't let go.")).toEqual(['Ozark']);
		expect(capitalisedRuns('I loved The Lord of the Rings and Severance')).toEqual([
			'The Lord of the Rings and Severance',
			'The Lord of the Rings',
			'Severance'
		]);
		expect(capitalisedRuns('Je vous conseille Le Bureau des légendes, vraiment')).toEqual(['Le Bureau des légendes']);
		expect(capitalisedRuns('LOL this is so good')).toEqual([]);
	});
	it('marks plain-text titles as weak', () => {
		const found = extractCandidates("Ozark grabs you the first episode and doesn't let go.");
		expect(found).toEqual([{ name: 'Ozark', year: null, weak: true }]);
		expect(extractCandidates('Watch **Dark**, then Ozark')[0].weak).toBeUndefined();
	});
});

describe('score filter', async () => {
	const { applyScores, passes, serverFilter, DEFAULT_SCORES } = await import('../src/lib/scores');
	const a = title('a', 'MOVIE', [], 'netflix', 8.4);
	const b = title('b', 'MOVIE', [], 'netflix', 6.1);
	const c = { ...title('c', 'SHOW', [], 'netflix', 7.2), scores: { imdb: 9.1, imdbVotes: 40, tmdb: null, rottenTomatoes: null, certifiedFresh: false } };
	it('keeps everything without a minimum, in the same order', () => {
		expect(applyScores([b, a, c], DEFAULT_SCORES, (t) => t).map((t) => t.jwId)).toEqual(['b', 'a', 'c']);
	});
	it('filters on IMDb with a vote threshold, and sorts by score', () => {
		const f = { ...DEFAULT_SCORES, min: 7, minVotes: 1000, sort: 'score' as const };
		// c has 9.1 but only 40 votes: not trusted.
		expect(applyScores([b, a, c], f, (t) => t).map((t) => t.jwId)).toEqual(['a']);
		expect(applyScores([b, a, c], { ...f, minVotes: 0 }, (t) => t).map((t) => t.jwId)).toEqual(['c', 'a']);
	});
	it('filters on Rotten Tomatoes and leaves out titles without that score', () => {
		const f = { ...DEFAULT_SCORES, source: 'rottenTomatoes' as const, min: 80 };
		expect(passes(a, f)).toBe(true);
		expect(passes(b, f)).toBe(false);
		expect(passes(c, f)).toBe(false);
	});
	it('asks JustWatch for the same minimum', () => {
		expect(serverFilter({ ...DEFAULT_SCORES, min: 7.5 })).toEqual({ imdbScore: { min: 7.5 }, imdbVotes: { min: 1000 } });
		expect(serverFilter({ ...DEFAULT_SCORES, source: 'rottenTomatoes', min: 90 })).toEqual({ tomatoMeter: { min: 90 } });
		expect(serverFilter({ ...DEFAULT_SCORES, source: 'tmdb', min: 7 })).toEqual({});
		expect(serverFilter(DEFAULT_SCORES)).toEqual({});
	});
	it('reads all scores from JustWatch', () => {
		const t = toTitle({ id: 'tm1', objectType: 'MOVIE', content: { title: 'Dune', originalReleaseYear: 2024, posterUrl: null, shortDescription: null, runtime: 166, genres: [], scoring: { imdbScore: 8.4, imdbVotes: 700000, tmdbScore: 8.1, tomatoMeter: 92, certifiedFresh: true } }, offers: [] }, BUILTIN)!;
		expect(t.scores).toEqual({ imdb: 8.4, imdbVotes: 700000, tmdb: 8.1, rottenTomatoes: 92, certifiedFresh: true });
	});
});
