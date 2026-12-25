import { describe, expect, it } from 'vitest';
import {
	engineFor,
	groups,
	parseM3u,
	xtreamApi,
	xtreamBase,
	xtreamLogin,
	xtreamSeries,
	xtreamStreams,
	xtreamStreamUrl,
	type IptvSource
} from '../src/lib/iptv';

const source: IptvSource = {
	id: 'x',
	name: 'Test',
	kind: 'xtream',
	server: 'line.example.com:8080/',
	username: 'jean',
	password: 'p@ss/w',
	url: '',
	userAgent: ''
};

describe('M3U', () => {
	it('reads names, groups, logos and kinds', () => {
		const text = [
			'#EXTM3U x-tvg-url="https://epg.example/guide.xml"',
			'#EXTINF:-1 tvg-id="arte.fr" tvg-logo="https://i.example/arte.png" group-title="Général",ARTE (1080p)',
			'https://cdn.example/arte/index.m3u8',
			'#EXTINF:-1 tvg-name="Film, le" group-title="VOD Films",Le Film, version longue',
			'http://srv.example/movie/u/p/123.mkv',
			'#EXTINF:0,No attributes',
			'#EXTGRP:Radio',
			'http://srv.example/radio.ts',
			'not-a-url',
			''
		].join('\r\n');
		const list = parseM3u(text);
		expect(list.map((c) => c.name)).toEqual(['ARTE (1080p)', 'Le Film, version longue', 'No attributes']);
		expect(list[0]).toMatchObject({ group: 'Général', logo: 'https://i.example/arte.png', kind: 'live' });
		expect(list[1].kind).toBe('movie');
		expect(list[2].group).toBe('Radio');
		expect(groups(list)).toEqual(['Général', 'VOD Films', 'Radio']);
	});
});

describe('Xtream Codes', () => {
	it('builds API and stream addresses with encoded credentials', () => {
		expect(xtreamBase('line.example.com:8080/')).toBe('http://line.example.com:8080');
		expect(xtreamBase('https://line.example.com/player_api.php?username=a')).toBe('https://line.example.com');
		const api = new URL(xtreamApi(source, 'get_live_streams', { category_id: 5 }));
		expect(api.pathname).toBe('/player_api.php');
		expect(api.searchParams.get('password')).toBe('p@ss/w');
		expect(api.searchParams.get('category_id')).toBe('5');
		expect(xtreamStreamUrl(source, 'live', 42, 'm3u8')).toBe('http://line.example.com:8080/live/jean/p%40ss%2Fw/42.m3u8');
	});

	it('reads the account and refuses bad logins', async () => {
		const ok = await xtreamLogin(source, async () => '{"user_info":{"auth":1,"status":"Active","exp_date":"1893456000","max_connections":"2","active_cons":"0"}}');
		expect(ok).toEqual({ status: 'Active', expires: 1893456000000, maxConnections: 2, activeConnections: 0 });
		await expect(xtreamLogin(source, async () => '{"user_info":{"auth":0}}')).rejects.toThrow('badLogin');
		await expect(xtreamLogin(source, async () => '<html>nope</html>')).rejects.toThrow('notJson');
	});

	it('lists streams, VOD and series episodes', async () => {
		const live = await xtreamStreams(source, 'live', '1', async () => '[{"stream_id":7,"name":"TF1","stream_icon":"http://logo/tf1.png","category_id":"1"}]');
		expect(live[0]).toMatchObject({ id: 'l7', name: 'TF1', kind: 'live', url: 'http://line.example.com:8080/live/jean/p%40ss%2Fw/7.m3u8' });
		const vod = await xtreamStreams(source, 'movie', '', async () => '[{"stream_id":9,"name":"Dune","container_extension":"mkv","rating":"8.1","year":"2021"}]');
		expect(vod[0]).toMatchObject({ kind: 'movie', ext: 'mkv', rating: 8.1, year: 2021 });
		expect(vod[0].url.endsWith('/movie/jean/p%40ss%2Fw/9.mkv')).toBe(true);
		const seasons = await xtreamSeries(source, 3, async () => '{"episodes":{"2":[{"id":"55","episode_num":1,"title":"Pilot","container_extension":"mp4"}],"1":[{"id":"54","episode_num":1}]}}');
		expect(seasons.map((s) => s.season)).toEqual([1, 2]);
		expect(seasons[1].episodes[0]).toMatchObject({ name: 'Pilot', url: 'http://line.example.com:8080/series/jean/p%40ss%2Fw/55.mp4' });
	});

	it('chooses the right player', () => {
		expect(engineFor('http://x/live/u/p/7.m3u8')).toBe('hls');
		expect(engineFor('http://x/live/u/p/7')).toBe('hls');
		expect(engineFor('http://x/chan.ts')).toBe('mpegts');
		expect(engineFor('http://x/movie/u/p/9.mp4')).toBe('native');
		expect(engineFor('http://x/movie/u/p/9.mkv')).toBe('external');
		expect(engineFor('http://127.0.0.1:1/t/f/abc', 'avi')).toBe('external');
	});
});
