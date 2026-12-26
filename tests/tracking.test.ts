import { describe, expect, it } from 'vitest';
import { cleanTitle, normalizeTitle, parseEpisode, titleSimilarity } from '../src/lib/titles';
import { applySnapshot, cleanUrl, continueWatching, emptyLibrary, identify, isFinished, mergeProviderQueue, resumePosition, applyLocalPlayback, jellyfinKey, mergeRemoteResume, SOURCES_PROVIDER, type RemoteResume } from '../src/lib/tracking';
import { BUILTIN, customProvider, defaultProviderState, providerForPackage, providerForUrl, searchUrl } from '../src/lib/providers';
import type { PlayerSnapshot, Provider } from '../src/lib/types';

const netflix = BUILTIN.find((p) => p.id === 'netflix') as Provider;
const canal = BUILTIN.find((p) => p.id === 'canalplus') as Provider;
const arte = BUILTIN.find((p) => p.id === 'arte') as Provider;

function snap(partial: Partial<PlayerSnapshot> & { video: PlayerSnapshot['video'] }): PlayerSnapshot {
	return {
		v: 1,
		url: 'https://www.netflix.com/watch/81199139?trackId=123',
		title: 'Netflix',
		media: null,
		og: null,
		hints: null,
		fullscreen: false,
		events: [],
		...partial
	};
}

const playing = (t: number, d: number | null, extra: Partial<NonNullable<PlayerSnapshot['video']>> = {}) => ({
	t,
	d,
	paused: false,
	ended: false,
	live: false,
	w: 1920,
	h: 1080,
	...extra
});

describe('titles', () => {
	it('cleans service names from page titles', () => {
		expect(cleanTitle('Dune | Netflix')).toBe('Dune');
		expect(cleanTitle('Regarder Le Bureau des légendes - Canal+')).toBe('Le Bureau des légendes');
		expect(cleanTitle('  The   Office  ')).toBe('The Office');
	});
	it('normalises accents, articles and punctuation', () => {
		expect(normalizeTitle('Le Bureau des Légendes')).toBe('bureau des legendes');
		expect(normalizeTitle("Ocean's Eleven")).toBe('oceans eleven');
		expect(titleSimilarity('The Office', 'Office')).toBe(1);
		expect(titleSimilarity('Dune', 'Dune : Deuxième partie')).toBeLessThan(0.8);
	});
	it('recognises episode labels in several languages', () => {
		expect(parseEpisode('S2:E5')?.label).toBe('S2:E5');
		expect(parseEpisode('Saison 3, épisode 4')?.label).toBe('S3:E4');
		expect(parseEpisode('Staffel 1 Folge 8')?.label).toBe('S1:E8');
		expect(parseEpisode('4x12')?.label).toBe('S4:E12');
		expect(parseEpisode('Dune')).toBeNull();
	});
});

describe('tracking', () => {
	it('ignores trailers, previews and unstarted players', () => {
		expect(identify(netflix, snap({ video: playing(10, 90), media: { title: 'Trailer', artist: null, album: null, artwork: null } }))).toBeNull();
		const lib = emptyLibrary();
		expect(applySnapshot(lib, netflix, snap({ video: playing(2, 7000, { paused: true }), hints: { title: 'Dune' } }), 1000).changed).toBe(false);
	});

	it('records a film and resumes it from the same page', () => {
		const lib = emptyLibrary();
		const result = applySnapshot(lib, netflix, snap({ video: playing(1200, 9300), hints: { title: 'Dune' } }), 1_000_000);
		expect(result.changed).toBe(true);
		const item = lib.items[result.key!];
		expect(item.title).toBe('Dune');
		expect(item.kind).toBe('movie');
		expect(item.url).toBe('https://www.netflix.com/watch/81199139');
		expect(item.progress).toBeCloseTo(1200 / 9300);
		// Netflix resumes by itself; Quickwatch never seeks there.
		expect(resumePosition(item, netflix)).toBeNull();
		expect(continueWatching(lib, 1_000_000, new Set(['netflix'])).map((i) => i.key)).toEqual([item.key]);
	});

	it('groups episodes under their series and keeps finished episodes as "next"', () => {
		const lib = emptyLibrary();
		const s = snap({
			url: 'https://www.canalplus.com/series/le-bureau-des-legendes/h/1234/lecture',
			video: playing(3000, 3100),
			hints: { series: 'Le Bureau des légendes', episodeLabel: 'S5:E10', episodeTitle: 'Final' }
		});
		const result = applySnapshot(lib, canal, s, 5_000_000);
		const item = lib.items[result.key!];
		expect(item.kind).toBe('episode');
		expect(item.title).toBe('Le Bureau des légendes');
		expect(item.finished).toBe(true);
		expect(continueWatching(lib, 5_000_000 + 86_400_000, new Set(['canalplus']))).toHaveLength(1);
		expect(continueWatching(lib, 5_000_000 + 20 * 86_400_000, new Set(['canalplus']))).toHaveLength(0);
	});

	it('splits "Series S1:E3 Title" written as one line', () => {
		const id = identify(arte, snap({ url: 'https://www.arte.tv/fr/videos/1/', video: playing(100, 2700), media: { title: 'Kaamelott S1:E3 La Table de Breccan', artist: null, album: null, artwork: null } }));
		expect(id?.title).toBe('Kaamelott');
		expect(id?.episodeLabel).toBe('S1:E3');
		expect(id?.episodeTitle).toBe('La Table de Breccan');
	});

	it('seeks only on services that do not resume, after a minute', () => {
		const lib = emptyLibrary();
		const r = applySnapshot(lib, arte, snap({ url: 'https://www.arte.tv/fr/videos/1/', video: playing(900, 5400), hints: { title: 'Le Mépris' } }), 1);
		expect(resumePosition(lib.items[r.key!], arte)).toBe(895);
	});

	it('counts watching time in sessions', () => {
		const lib = emptyLibrary();
		const s = snap({ video: playing(100, 7000), hints: { title: 'Dune' } });
		applySnapshot(lib, netflix, s, 0);
		applySnapshot(lib, netflix, { ...s, video: playing(101, 7000) }, 1000);
		applySnapshot(lib, netflix, { ...s, video: playing(102, 7000) }, 2000);
		expect(lib.sessions).toHaveLength(1);
		expect(lib.sessions[0].seconds).toBe(2);
		applySnapshot(lib, netflix, { ...s, video: playing(103, 7000) }, 200_000);
		expect(lib.sessions).toHaveLength(2);
	});

	it('live TV is history, not Continue Watching', () => {
		const lib = emptyLibrary();
		const r = applySnapshot(lib, canal, snap({ url: 'https://www.canalplus.com/live/', video: playing(10, null, { live: true }), media: { title: 'CANAL+', artist: null, album: null, artwork: null }, og: { title: 'Le Journal', image: null } }), 1);
		expect(lib.items[r.key!].kind).toBe('live');
		expect(continueWatching(lib, 1, new Set(['canalplus']))).toHaveLength(0);
	});

	it('drops "en replay" from page titles', async () => {
		const { cleanTitle } = await import('../src/lib/titles');
		expect(cleanTitle('Lucky Luke - Saison 1 épisode 1 en replay | France TV')).toBe('Lucky Luke - Saison 1 épisode 1');
	});

	it('falls back to the address when a page has no title', async () => {
		const { titleFromUrl } = await import('../src/lib/tracking');
		expect(titleFromUrl('https://devstreaming-cdn.apple.com/videos/streaming/examples/bipbop_16x9/bipbop_16x9_variant.m3u8')).toBe('bipbop 16x9 variant');
		expect(titleFromUrl('https://www.netflix.com/watch/81199139')).toBe('');
		const lib = emptyLibrary();
		const r = applySnapshot(lib, arte, snap({ url: 'https://www.arte.tv/fr/videos/110342-001-A/le-mepris/', title: '', video: playing(100, 5400) }), 1);
		expect(lib.items[r.key!].title).toBe('le mepris');
		// No title anywhere yet: nothing is recorded (no card named after the service).
		const none = applySnapshot(lib, arte, snap({ url: 'https://www.netflix.com/watch/81756797', title: '', video: playing(100, 5400) }), 2);
		expect(none.changed).toBe(false);
	});

	it('finished means the credits are reached', () => {
		expect(isFinished(5370, 5400, false)).toBe(true);
		expect(isFinished(5000, 5400, false)).toBe(false);
		expect(isFinished(10, 5400, true)).toBe(true);
	});

	it('strips tracking parameters', () => {
		expect(cleanUrl('https://www.netflix.com/watch/1?trackId=2&tctx=3#x')).toBe('https://www.netflix.com/watch/1');
		expect(cleanUrl('https://www.arte.tv/fr/videos/1/?utm_source=x&lang=fr')).toBe('https://www.arte.tv/fr/videos/1/?lang=fr');
	});

	it('imports the row a service shows itself, and hides titles that left it', () => {
		const lib = emptyLibrary();
		const payload = JSON.stringify({
			profileID: 'p',
			partial: false,
			entries: [
				{ id: '1', title: 'Lupin', url: 'https://www.netflix.com/title/80994082', progress: 0.4, season: 3, episode: 2 },
				{ id: '2', title: 'Dark', url: 'https://www.netflix.com/title/80100172', progress: 0.1 },
				{ id: '3', title: 'Bad', url: 'http://evil.example/' }
			]
		});
		expect(mergeProviderQueue(lib, netflix, payload, 10_000_000)).toBe(true);
		expect(Object.keys(lib.items)).toHaveLength(2);
		expect(lib.items['netflix:lupin'].episodeLabel).toBe('S3:E2');
		const again = JSON.stringify({ entries: [{ id: '1', title: 'Lupin', url: 'https://www.netflix.com/title/80994082', progress: 0.4, season: 3, episode: 2 }] });
		mergeProviderQueue(lib, netflix, again, 10_100_000);
		expect(lib.items['netflix:dark'].hidden).toBe(true);
		expect(mergeProviderQueue(lib, netflix, '{"diagnostics":"x"}', 1)).toBe(false);
		expect(mergeProviderQueue(lib, netflix, 'not json', 1)).toBe(false);
	});
});

describe('providers', () => {
	it('has Canal+ first in France with its JustWatch packages', () => {
		expect(defaultProviderState('FR').enabled[0]).toBe('canalplus');
		expect(providerForPackage(BUILTIN, 'canalseries')?.id).toBe('canalplus');
		expect(providerForPackage(BUILTIN, 'max')?.id).toBe('hbomax');
		expect(defaultProviderState('US').enabled).not.toContain('canalplus');
	});
	it('matches pages and builds search links', () => {
		expect(providerForUrl(BUILTIN, 'https://player.canalplus.com/x')?.id).toBe('canalplus');
		expect(providerForUrl(BUILTIN, 'https://notcanalplus.com/x')).toBeNull();
		expect(searchUrl(netflix, 'le bureau')).toBe('https://www.netflix.com/search?q=le%20bureau');
	});
	it('every built-in service is valid', () => {
		const ids = new Set<string>();
		for (const p of BUILTIN) {
			expect(ids.has(p.id)).toBe(false);
			ids.add(p.id);
			expect(p.homeUrl.startsWith('https://')).toBe(true);
			expect(p.hosts.length).toBeGreaterThan(0);
			expect(new URL(p.homeUrl).hostname.endsWith(p.hosts.find((h) => new URL(p.homeUrl).hostname.endsWith(h)) ?? '#')).toBe(true);
			if (p.search) expect(p.search).toContain('{query}');
		}
	});
	it('validates custom sites', () => {
		expect(customProvider('Molotov', 'https://www.molotov.tv/', null).hosts).toEqual(['molotov.tv']);
		expect(() => customProvider('x', 'http://insecure.tv', null)).toThrow();
		expect(() => customProvider('x', 'https://ok.tv', 'https://ok.tv/search')).toThrow();
	});
});

describe('Jellyfin resume points', () => {
	const remote = (over: Partial<RemoteResume> = {}): RemoteResume => ({
		sourceId: 'jf1',
		itemId: 'i1',
		title: 'Film',
		kind: 'movie',
		episodeLabel: null,
		position: 600,
		duration: 6000,
		lastPlayed: 1_000_000,
		artwork: 'http://s/img',
		finished: false,
		...over
	});

	it('adds a film started on another Jellyfin app to Continue watching', () => {
		const lib = emptyLibrary();
		expect(mergeRemoteResume(lib, [remote()])).toBe(true);
		const item = lib.items[`${SOURCES_PROVIDER}:${jellyfinKey('jf1', 'i1')}`];
		expect(item.position).toBe(600);
		expect(item.progress).toBeCloseTo(0.1);
		expect(item.local?.jellyfin).toEqual({ sourceId: 'jf1', itemId: 'i1', kind: 'movie' });
		expect(continueWatching(lib, 1_000_000, new Set()).map((i) => i.key)).toContain(item.key);
	});

	it('keeps a newer local position, takes a newer remote one', () => {
		const lib = emptyLibrary();
		applyLocalPlayback(lib, { key: jellyfinKey('jf1', 'i1'), title: 'Film', position: 900, duration: 6000, finished: false, url: '', jellyfin: { sourceId: 'jf1', itemId: 'i1' } }, 2_000_000);
		expect(mergeRemoteResume(lib, [remote({ lastPlayed: 1_500_000 })])).toBe(false);
		expect(Object.values(lib.items)[0].position).toBe(900);
		expect(mergeRemoteResume(lib, [remote({ lastPlayed: 3_000_000, position: 1200 })])).toBe(true);
		expect(Object.values(lib.items)[0].position).toBe(1200);
	});
});
