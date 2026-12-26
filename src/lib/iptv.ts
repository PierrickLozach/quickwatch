import type { JellyfinSource } from './jellyfin';
// IPTV sources: Xtream Codes accounts and M3U playlists.
//
// Network access goes through the Rust side (api.sourceFetch), because IPTV
// servers usually use plain http and send no CORS headers.

export type SourceKind = 'xtream' | 'm3u';

export interface IptvSource {
	id: string;
	name: string;
	kind: SourceKind;
	/** Xtream: server base URL, e.g. http://line.example.com:8080 */
	server: string;
	username: string;
	password: string;
	/** M3U: playlist URL. */
	url: string;
	/** Some providers only answer known players; leave empty for the default. */
	userAgent: string;
	/** M3U: last stream check (dead stream addresses are hidden). */
	checked?: StreamCheck | null;
}

export interface StreamCheck {
	at: number;
	total: number;
	dead: string[];
}

/** Lists change: check them again after a day. */
export const RECHECK_AFTER = 24 * 60 * 60 * 1000;

export function needsCheck(check: StreamCheck | null | undefined, now: number): boolean {
	return !check || now - check.at > RECHECK_AFTER;
}

/**
 * Check streams in batches and report each batch as it finishes, so dead
 * channels disappear progressively instead of after the whole list.
 */
export async function checkStreams(
	urls: string[],
	probe: (batch: string[]) => Promise<boolean[]>,
	onBatch: (dead: string[], done: number) => void,
	batchSize = 96
): Promise<Set<string>> {
	const unique = [...new Set(urls)];
	const dead = new Set<string>();
	for (let i = 0; i < unique.length; i += batchSize) {
		const batch = unique.slice(i, i + batchSize);
		const alive = await probe(batch);
		const lost = batch.filter((_, j) => !alive[j]);
		for (const u of lost) dead.add(u);
		onBatch(lost, Math.min(unique.length, i + batch.length));
	}
	return dead;
}

export interface ShareSource {
	id: string;
	name: string;
	server: string;
	share: string;
	username: string;
	password: string;
}

export interface SourcesDoc {
	version: 1;
	iptv: IptvSource[];
	shares: ShareSource[];
	jellyfin: JellyfinSource[];
}

export function emptySources(): SourcesDoc {
	return { version: 1, iptv: [], shares: [], jellyfin: [] };
}

export type ChannelKind = 'live' | 'movie' | 'series' | 'episode';

export interface Channel {
	/** Stable within the source. */
	id: string;
	name: string;
	group: string;
	logo: string | null;
	url: string;
	kind: ChannelKind;
	/** Xtream ids, for series info. */
	seriesId?: number;
	/** Container extension for VOD ("mp4", "mkv"...). */
	ext?: string | null;
	rating?: number | null;
	year?: number | null;
}

export interface Category {
	id: string;
	name: string;
}

// ---------------------------------------------------------------------------
// M3U

function attr(line: string, name: string): string | null {
	const match = new RegExp(`${name}="([^"]*)"`, 'i').exec(line);
	return match ? match[1].trim() : null;
}

/** Parse an extended M3U playlist (#EXTINF lines with tvg-* attributes). */
export function parseM3u(text: string): Channel[] {
	const out: Channel[] = [];
	const lines = text.replace(/\r/g, '').split('\n');
	let pending: { name: string; group: string; logo: string | null; id: string | null } | null = null;
	let groupFromTag: string | null = null;
	for (const raw of lines) {
		const line = raw.trim();
		if (!line) continue;
		if (line.startsWith('#EXTINF')) {
			const comma = findNameComma(line);
			const name = comma >= 0 ? line.slice(comma + 1).trim() : '';
			pending = {
				name: name || attr(line, 'tvg-name') || '',
				group: attr(line, 'group-title') || '',
				logo: attr(line, 'tvg-logo'),
				id: attr(line, 'tvg-id')
			};
			continue;
		}
		if (line.startsWith('#EXTGRP:')) {
			groupFromTag = line.slice(8).trim();
			continue;
		}
		if (line.startsWith('#')) continue;
		if (!/^https?:\/\//i.test(line)) {
			pending = null;
			continue;
		}
		const info = pending ?? { name: line, group: '', logo: null, id: null };
		const url = line;
		out.push({
			id: `${out.length}:${info.id || info.name}`,
			name: info.name || url,
			group: info.group || groupFromTag || '',
			logo: info.logo && /^https?:\/\//i.test(info.logo) ? info.logo : null,
			url,
			kind: guessKind(url, info.group)
		});
		pending = null;
		groupFromTag = null;
	}
	return out;
}

/** The comma that separates attributes from the name, outside quotes. */
function findNameComma(line: string): number {
	let quoted = false;
	for (let i = 0; i < line.length; i++) {
		const c = line[i];
		if (c === '"') quoted = !quoted;
		else if (c === ',' && !quoted) return i;
	}
	return -1;
}

function guessKind(url: string, group: string): ChannelKind {
	const path = url.split('?')[0].toLowerCase();
	if (/\/movie\//.test(path) || /\.(mp4|mkv|avi|mov|m4v)$/.test(path)) return 'movie';
	if (/\/series\//.test(path)) return 'episode';
	if (/\b(vod|films?|movies?)\b/i.test(group)) return 'movie';
	return 'live';
}

export function groups(channels: Channel[]): string[] {
	const seen = new Map<string, number>();
	for (const c of channels) seen.set(c.group, (seen.get(c.group) ?? 0) + 1);
	return [...seen.keys()];
}

// ---------------------------------------------------------------------------
// Xtream Codes

export function xtreamBase(server: string): string {
	let base = server.trim().replace(/\/+$/, '');
	if (!/^https?:\/\//i.test(base)) base = `http://${base}`;
	// People often paste the full API or panel address.
	base = base.replace(/\/(player_api|get|panel_api|xmltv)\.php.*$/i, '');
	return base;
}

export function xtreamApi(source: IptvSource, action?: string, params: Record<string, string | number> = {}): string {
	const url = new URL(`${xtreamBase(source.server)}/player_api.php`);
	url.searchParams.set('username', source.username);
	url.searchParams.set('password', source.password);
	if (action) url.searchParams.set('action', action);
	for (const [k, v] of Object.entries(params)) url.searchParams.set(k, String(v));
	return url.toString();
}

const enc = (value: string) => encodeURIComponent(value);

export function xtreamStreamUrl(source: IptvSource, kind: 'live' | 'movie' | 'series', id: number | string, ext: string): string {
	const base = xtreamBase(source.server);
	const path = kind === 'live' ? 'live' : kind === 'movie' ? 'movie' : 'series';
	return `${base}/${path}/${enc(source.username)}/${enc(source.password)}/${id}.${ext}`;
}

type Fetch = (url: string) => Promise<string>;

async function getJson<T>(fetchText: Fetch, url: string): Promise<T> {
	const text = await fetchText(url);
	try {
		return JSON.parse(text) as T;
	} catch {
		throw new Error('notJson');
	}
}

export interface XtreamAccount {
	status: string;
	expires: number | null;
	maxConnections: number | null;
	activeConnections: number | null;
}

export async function xtreamLogin(source: IptvSource, fetchText: Fetch): Promise<XtreamAccount> {
	const data = await getJson<{ user_info?: Record<string, unknown> }>(fetchText, xtreamApi(source));
	const info = data.user_info;
	if (!info || Number(info.auth) === 0) throw new Error('badLogin');
	const num = (v: unknown) => (v == null || v === '' ? null : Number(v));
	return {
		status: String(info.status ?? ''),
		expires: num(info.exp_date) ? Number(info.exp_date) * 1000 : null,
		maxConnections: num(info.max_connections),
		activeConnections: num(info.active_cons)
	};
}

interface XCategory {
	category_id: string | number;
	category_name: string;
}

export async function xtreamCategories(source: IptvSource, kind: 'live' | 'movie' | 'series', fetchText: Fetch): Promise<Category[]> {
	const action = kind === 'live' ? 'get_live_categories' : kind === 'movie' ? 'get_vod_categories' : 'get_series_categories';
	const list = await getJson<XCategory[]>(fetchText, xtreamApi(source, action));
	return (Array.isArray(list) ? list : []).map((c) => ({ id: String(c.category_id), name: String(c.category_name ?? '') }));
}

interface XStream {
	stream_id?: number;
	series_id?: number;
	name?: string;
	stream_icon?: string;
	cover?: string;
	category_id?: string | number;
	container_extension?: string;
	rating?: string | number;
	rating_5based?: number;
	year?: string;
	releaseDate?: string;
}

export async function xtreamStreams(
	source: IptvSource,
	kind: 'live' | 'movie' | 'series',
	categoryId: string,
	fetchText: Fetch
): Promise<Channel[]> {
	const action = kind === 'live' ? 'get_live_streams' : kind === 'movie' ? 'get_vod_streams' : 'get_series';
	const list = await getJson<XStream[]>(fetchText, xtreamApi(source, action, categoryId ? { category_id: categoryId } : {}));
	return (Array.isArray(list) ? list : []).flatMap((s): Channel[] => {
		const logo = s.stream_icon || s.cover || null;
		const year = Number((s.year || s.releaseDate || '').slice(0, 4)) || null;
		const rating = s.rating != null && s.rating !== '' ? Number(s.rating) || null : null;
		if (kind === 'series') {
			if (s.series_id == null) return [];
			return [{ id: `s${s.series_id}`, name: s.name ?? '', group: String(s.category_id ?? ''), logo, url: '', kind: 'series', seriesId: s.series_id, rating, year }];
		}
		if (s.stream_id == null) return [];
		// Live: HLS works in the built-in player everywhere; VOD keeps its container.
		const ext = kind === 'live' ? 'm3u8' : s.container_extension || 'mp4';
		return [
			{
				id: `${kind[0]}${s.stream_id}`,
				name: s.name ?? '',
				group: String(s.category_id ?? ''),
				logo: logo && /^https?:\/\//i.test(logo) ? logo : null,
				url: xtreamStreamUrl(source, kind, s.stream_id, ext),
				kind,
				ext,
				rating,
				year
			}
		];
	});
}

interface XEpisode {
	id: string | number;
	episode_num?: number | string;
	title?: string;
	container_extension?: string;
	info?: { movie_image?: string; duration_secs?: number };
}

export interface Season {
	season: number;
	episodes: Channel[];
}

export async function xtreamSeries(source: IptvSource, seriesId: number, fetchText: Fetch): Promise<Season[]> {
	const data = await getJson<{ episodes?: Record<string, XEpisode[]> }>(fetchText, xtreamApi(source, 'get_series_info', { series_id: seriesId }));
	const seasons: Season[] = [];
	for (const [number, list] of Object.entries(data.episodes ?? {})) {
		const season = Number(number) || 0;
		seasons.push({
			season,
			episodes: (Array.isArray(list) ? list : []).map((e) => {
				const ext = e.container_extension || 'mp4';
				return {
					id: `e${e.id}`,
					name: e.title || `S${season}E${e.episode_num ?? ''}`,
					group: `S${season}`,
					logo: e.info?.movie_image && /^https?:\/\//i.test(e.info.movie_image) ? e.info.movie_image : null,
					url: xtreamStreamUrl(source, 'series', e.id, ext),
					kind: 'episode' as const,
					ext
				};
			})
		});
	}
	return seasons.sort((a, b) => a.season - b.season);
}

// ---------------------------------------------------------------------------
// Playback

export type Engine = 'hls' | 'mpegts' | 'native' | 'external';

/** Which player suits a stream or file. */
export function engineFor(url: string, ext?: string | null): Engine {
	const path = url.split('?')[0].toLowerCase();
	const e = (ext || path.split('.').pop() || '').toLowerCase();
	if (e === 'm3u8' || /\/live\/[^/]+\/[^/]+\/\d+$/.test(path)) return 'hls';
	if (e === 'ts' || e === 'm2ts' || e === 'mts' || e === 'flv') return 'mpegts';
	if (['mp4', 'm4v', 'mov', 'webm', 'mp3', 'm4a', 'aac'].includes(e)) return 'native';
	// MKV, AVI, WMV, ISO, DTS/TrueHD tracks...: the web engines cannot decode them.
	return 'external';
}

export function newId(prefix: string): string {
	const bytes = new Uint8Array(6);
	crypto.getRandomValues(bytes);
	return `${prefix}-${[...bytes].map((b) => b.toString(16).padStart(2, '0')).join('')}`;
}
