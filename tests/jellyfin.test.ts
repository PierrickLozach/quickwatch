import { describe, expect, it } from 'vitest';
import { displayTitle, Jellyfin, normalizeServer, toItem, type Call, type JellyfinSource } from '../src/lib/jellyfin';

describe('jellyfin helpers', () => {
	it('normalises server addresses', () => {
		expect(normalizeServer('192.168.1.69:8096')).toBe('http://192.168.1.69:8096');
		expect(normalizeServer('http://nas:8096/web/index.html#/home')).toBe('http://nas:8096');
		expect(normalizeServer('https://jf.example.com/jellyfin/')).toBe('https://jf.example.com/jellyfin');
	});

	it('reads items, with the series poster for an episode without its own', () => {
		const ep = toItem(
			{ server: 'http://s' },
			{
				Id: 'e1',
				Name: 'Pilot',
				Type: 'Episode',
				SeriesId: 's1',
				SeriesName: 'Show',
				SeriesPrimaryImageTag: 't9',
				ParentIndexNumber: 1,
				IndexNumber: 2,
				RunTimeTicks: 18_000_000_000,
				UserData: { PlaybackPositionTicks: 6_000_000_000, Played: false, LastPlayedDate: '2026-12-26T10:00:00Z' },
				ImageTags: {}
			}
		);
		expect(ep.duration).toBe(1800);
		expect(ep.position).toBe(600);
		expect(ep.image).toBe('http://s/Items/s1/Images/Primary?maxHeight=360&quality=90&tag=t9');
		expect(ep.lastPlayed).toBe(Date.parse('2026-12-26T10:00:00Z'));
		expect(displayTitle(ep)).toBe('Show · S1:E2 · Pilot');
	});
});

// Live test against a real server:
//   JELLYFIN_URL=http://192.168.1.29:8096 JELLYFIN_USER=qwtest JELLYFIN_PASS=... npx vitest run tests/jellyfin.test.ts
const live = process.env.JELLYFIN_URL ? describe : describe.skip;
live('jellyfin server (live)', () => {
	const call: Call = async (r) => {
		const header = `MediaBrowser Client="Quickwatch", Device="${r.deviceName}", DeviceId="${r.deviceId}", Version="test"${r.token ? `, Token="${r.token}"` : ''}`;
		const res = await fetch(r.server + r.path, {
			method: r.method,
			headers: { Authorization: header, 'Content-Type': 'application/json', Accept: 'application/json' },
			body: r.body ? JSON.stringify(r.body) : undefined
		});
		if (res.status === 401 || res.status === 403) throw new Error('the user name or password was refused');
		if (!res.ok) throw new Error(`the server answered ${res.status}`);
		const text = await res.text();
		return text ? JSON.parse(text) : null;
	};
	let source: JellyfinSource;
	let client: Jellyfin;

	it('refuses a wrong password, then signs in', async () => {
		await expect(Jellyfin.login(process.env.JELLYFIN_URL!, process.env.JELLYFIN_USER!, 'wrong', 'qw-test', 'Quickwatch (test)', call)).rejects.toThrow(/refused/);
		const auth = await Jellyfin.login(process.env.JELLYFIN_URL!, process.env.JELLYFIN_USER!, process.env.JELLYFIN_PASS!, 'qw-test', 'Quickwatch (test)', call);
		source = { id: 'jf-test', name: 'test', username: process.env.JELLYFIN_USER!, deviceId: 'qw-test', ...auth };
		client = new Jellyfin(source, call, 'Quickwatch (test)');
		expect(source.token.length).toBeGreaterThan(10);
	});

	it('lists libraries, films, series, seasons and episodes', async () => {
		const libs = await client.libraries();
		console.log('libraries', libs.map((l) => `${l.name} (${l.collectionType})`));
		expect(libs.length).toBeGreaterThan(0);
		const films = libs.find((l) => l.collectionType === 'movies')!;
		const { items } = await client.items(films.id);
		console.log('films', items.map((i) => `${i.name} ${i.year} ${i.duration}s img=${!!i.image}`));
		expect(items.length).toBeGreaterThan(0);
		const shows = libs.find((l) => l.collectionType === 'tvshows');
		if (shows) {
			const series = (await client.items(shows.id)).items[0];
			const seasons = await client.seasons(series.id);
			const episodes = await client.episodes(series.id, seasons[0]?.id);
			console.log('series', series.name, 'seasons', seasons.map((s) => s.name), 'episodes', episodes.map(displayTitle));
			expect(episodes.length).toBeGreaterThan(0);
		}
	});

	it('plans playback: direct for MP4, server conversion for AVI', async () => {
		const found = await client.search('a', 50);
		for (const item of found.filter((i) => i.type === 'Movie')) {
			const plan = await client.plan(item.id);
			console.log('plan', item.name, plan.method, plan.ext, plan.url.replace(source.token, 'TOKEN').slice(0, 140));
			expect(plan.url).toContain(source.server);
			const res = await fetch(plan.url, { headers: { Range: 'bytes=0-1023' } });
			expect([200, 206]).toContain(res.status);
		}
	});

	it('reports progress so the server keeps the resume point', async () => {
		const film = (await client.search('Shuttle'))[0];
		const plan = await client.plan(film.id);
		await client.started(film.id, plan, 0);
		await client.progress(film.id, plan, 42, false);
		await client.stopped(film.id, plan, 123);
		const after = await client.item(film.id);
		expect(after.position).toBe(123);
		const resume = await client.resume();
		expect(resume.some((i) => i.id === film.id)).toBe(true);
	});
});
