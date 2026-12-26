// Turns player snapshots into watch history and a Continue Watching row that
// works the same for every service.

import type { JellyfinRef, Library, PlayerSnapshot, Provider, WatchItem, ItemKind } from './types';
import { cleanTitle, parseEpisode, slug } from './titles';

/** Anything shorter is a trailer, preview or ad. */
export const MIN_DURATION = 240;
/** Seconds near the end that count as "finished" (credits). */
const END_MARGIN = 90;
const MAX_SESSIONS = 3000;
const SESSION_GAP = 90_000;

export function emptyLibrary(): Library {
	return { version: 1, items: {}, sessions: [] };
}

const TRACKING_PARAMS = /^(trackid|tctx|ref_?|utm_.*|fbclid|gclid|jbv|itscg|itsct|at|ct|cid|origin)$/i;

/** Drop tracking parameters so the same page always gives the same URL. */
export function cleanUrl(raw: string): string {
	try {
		const url = new URL(raw);
		for (const key of [...url.searchParams.keys()]) {
			if (TRACKING_PARAMS.test(key)) url.searchParams.delete(key);
		}
		url.hash = '';
		return url.toString();
	} catch {
		return raw;
	}
}

export interface Identity {
	kind: ItemKind;
	title: string;
	episodeLabel: string | null;
	episodeTitle: string | null;
	artwork: string | null;
}

function notProviderName(value: string | null | undefined, provider: Provider): string | null {
	const clean = cleanTitle(value);
	if (!clean) return null;
	const lower = clean.toLowerCase();
	if (lower === provider.name.toLowerCase() || lower === provider.id) return null;
	return clean;
}

/** Work out what is playing from the snapshot, or null if it is not worth tracking. */
export function identify(provider: Provider, snap: PlayerSnapshot): Identity | null {
	const video = snap.video;
	if (!video) return null;
	const live = video.live;
	if (!live && (video.d === null || video.d < MIN_DURATION)) return null;

	const hints = snap.hints ?? {};
	const media = snap.media ?? { title: null, artist: null, album: null, artwork: null };
	const artwork = media.artwork || snap.og?.image || null;

	let series = notProviderName(hints.series, provider);
	let title = '';
	let episodeLabel: string | null = hints.episodeLabel ? cleanTitle(hints.episodeLabel) : null;
	let episodeTitle: string | null = hints.episodeTitle ? cleanTitle(hints.episodeTitle) : null;

	if (!series) {
		const album = notProviderName(media.album, provider);
		const mediaTitle = notProviderName(media.title, provider);
		if (album && mediaTitle && album !== mediaTitle) {
			series = album;
			episodeTitle ??= mediaTitle;
		}
	}

	if (series) {
		title = series;
	} else {
		title =
			notProviderName(hints.title, provider) ||
			notProviderName(media.title, provider) ||
			notProviderName(snap.og?.title, provider) ||
			notProviderName(snap.title, provider) ||
			'';
		// "Series S2:E3 Episode title" written as one line.
		const parsed = parseEpisode(title);
		if (parsed) {
			const marker = parsed.index ?? -1;
			const before = marker > 0 ? title.slice(0, marker).replace(/[\s:\-–—|,.]+$/, '').trim() : '';
			if (before) {
				const after = title.slice(marker + (parsed.length ?? 0)).replace(/^[\s:\-–—|,.]+/, '').trim();
				episodeTitle ??= after && !parseEpisode(after) ? after : null;
				title = before;
				series = before;
			}
			episodeLabel ??= parsed.label;
		}
	}

	if (!episodeLabel) {
		const parsed =
			parseEpisode(media.title) || parseEpisode(media.artist) || parseEpisode(snap.title) || parseEpisode(snap.og?.title);
		if (parsed) episodeLabel = parsed.label;
	}

	if (!title) title = titleFromUrl(snap.url);
	// Still unknown (Netflix shows the title a moment after playback starts): wait.
	if (!title) return null;
	let kind: ItemKind;
	if (live) kind = 'live';
	else if (series || episodeLabel) kind = 'episode';
	else if ((video.d ?? 0) >= 50 * 60) kind = 'movie';
	else kind = 'unknown';

	return { kind, title, episodeLabel, episodeTitle, artwork };
}

/** Last meaningful part of the address: ".../le-bureau-des-legendes/1234" -> "le bureau des legendes". */
export function titleFromUrl(raw: string): string {
	try {
		const parts = new URL(raw).pathname
			.split('/')
			.map((p) => decodeURIComponent(p).replace(/\.[a-z0-9]{2,5}$/i, ''))
			.filter((p) => p && /[a-z]{3}/i.test(p) && !/^(watch|play|player|video|videos|lecture|live|title|detail|fr|en|de|es|it)$/i.test(p));
		const last = parts[parts.length - 1];
		return last ? last.replace(/[-_]+/g, ' ').replace(/\s+/g, ' ').trim() : '';
	} catch {
		return '';
	}
}

export function itemKey(providerId: string, identity: Pick<Identity, 'kind' | 'title'>): string {
	return `${providerId}:${identity.kind === 'live' ? 'live:' : ''}${slug(identity.title)}`;
}

export interface ApplyResult {
	changed: boolean;
	key?: string;
	/** True when the position should be saved soon (pause, end, big jump). */
	important?: boolean;
}

export function isFinished(position: number, duration: number | null | undefined, ended: boolean): boolean {
	if (ended) return true;
	if (!duration || duration <= 0) return false;
	return duration - position < Math.max(END_MARGIN, duration * 0.04);
}

/** Record one snapshot in the library (mutates it). */
export function applySnapshot(library: Library, provider: Provider, snap: PlayerSnapshot, now: number): ApplyResult {
	const identity = identify(provider, snap);
	const video = snap.video;
	if (!identity || !video) return { changed: false };
	if (video.paused && video.t < 5 && !video.ended) return { changed: false };

	const key = itemKey(provider.id, identity);
	const previous = library.items[key];
	const playing = !video.paused && !video.ended;
	const position = identity.kind === 'live' ? 0 : Math.max(0, video.t);
	const duration = identity.kind === 'live' ? null : video.d;
	const finished = identity.kind !== 'live' && isFinished(position, duration, video.ended);
	const moved = !previous || Math.abs((previous.position ?? 0) - position) >= 1;

	const item: WatchItem = {
		key,
		providerId: provider.id,
		kind: identity.kind,
		title: identity.title,
		episodeLabel: identity.episodeLabel ?? (previous?.title === identity.title ? previous?.episodeLabel : null) ?? null,
		episodeTitle: identity.episodeTitle ?? null,
		url: cleanUrl(snap.url),
		artwork: identity.artwork ?? previous?.artwork ?? null,
		position,
		duration,
		progress: duration ? Math.min(1, position / duration) : null,
		finished,
		updatedAt: playing || moved || !previous ? now : previous.updatedAt,
		source: 'player',
		genres: previous?.genres,
		jwId: previous?.jwId ?? null,
		objectType: previous?.objectType ?? null,
		hidden: false
	};
	library.items[key] = item;

	if (playing) {
		const last = findOpenSession(library, key, now);
		if (last) {
			last.seconds += Math.min(now - last.end, 5000) / 1000;
			last.end = now;
		} else {
			library.sessions.push({ key, providerId: provider.id, kind: identity.kind, start: now, end: now, seconds: 0 });
			if (library.sessions.length > MAX_SESSIONS) library.sessions.splice(0, library.sessions.length - MAX_SESSIONS);
		}
	}

	const important =
		!previous ||
		finished !== previous.finished ||
		(video.paused && !!previous && previous.position !== position) ||
		Math.abs((previous?.position ?? 0) - position) > 60;
	return { changed: true, key, important };
}

function findOpenSession(library: Library, key: string, now: number) {
	for (let i = library.sessions.length - 1; i >= 0 && i >= library.sessions.length - 20; i--) {
		const session = library.sessions[i];
		if (session.key === key && now - session.end < SESSION_GAP) return session;
	}
	return null;
}

const DAY = 86_400_000;

/** The Continue Watching row: unfinished titles plus recently finished episodes (next one). */
/** Items played in Quickwatch's own player (IPTV, shares) use this provider id. */
export const SOURCES_PROVIDER = 'sources';

export interface LocalPlayback {
	key: string;
	title: string;
	position: number;
	duration: number;
	finished: boolean;
	url: string;
	ext?: string | null;
	userAgent?: string;
	local?: { shareId: string; path: string };
	jellyfin?: JellyfinRef;
	artwork?: string | null;
	kind?: 'movie' | 'episode';
	episodeLabel?: string | null;
}

/** Record progress from the built-in player. */
export function applyLocalPlayback(library: Library, p: LocalPlayback, now: number): boolean {
	if (!p.key || !Number.isFinite(p.duration) || p.duration <= 0) return false;
	const key = `${SOURCES_PROVIDER}:${p.key}`;
	const previous = library.items[key];
	if (!previous && p.position < 10) return false;
	library.items[key] = {
		key,
		providerId: SOURCES_PROVIDER,
		kind: p.kind ?? previous?.kind ?? 'movie',
		title: p.title,
		url: p.url,
		artwork: p.artwork ?? previous?.artwork ?? null,
		...(p.episodeLabel ? { episodeLabel: p.episodeLabel } : {}),
		position: Math.floor(p.position),
		duration: Math.round(p.duration),
		progress: Math.min(1, p.position / p.duration),
		finished: p.finished,
		updatedAt: now,
		source: 'player',
		hidden: false,
		local: { url: p.url, ext: p.ext ?? null, userAgent: p.userAgent, share: p.local, jellyfin: p.jellyfin }
	};
	return true;
}

/** Key of a Jellyfin item in the library (without the "sources:" prefix). */
export function jellyfinKey(sourceId: string, itemId: string): string {
	return `jf:${sourceId}:${itemId}`;
}

export interface RemoteResume {
	sourceId: string;
	itemId: string;
	title: string;
	kind: 'movie' | 'episode';
	episodeLabel: string | null;
	position: number;
	duration: number;
	lastPlayed: number;
	artwork: string | null;
	finished: boolean;
}

/**
 * Bring a Jellyfin server's resume points into "Continue watching", so a
 * film started on the TV (or any other Jellyfin app) can be resumed here.
 * A newer local record wins.
 */
export function mergeRemoteResume(library: Library, items: RemoteResume[]): boolean {
	let changed = false;
	for (const r of items) {
		if (!r.duration || r.duration <= 0) continue;
		const key = `${SOURCES_PROVIDER}:${jellyfinKey(r.sourceId, r.itemId)}`;
		const previous = library.items[key];
		if (previous && (previous.updatedAt >= r.lastPlayed || previous.hidden)) continue;
		library.items[key] = {
			key,
			providerId: SOURCES_PROVIDER,
			kind: r.kind,
			title: r.title,
			url: '',
			artwork: r.artwork ?? previous?.artwork ?? null,
			position: Math.floor(r.position),
			duration: Math.round(r.duration),
			progress: Math.min(1, r.position / r.duration),
			finished: r.finished,
			updatedAt: r.lastPlayed,
			source: 'player',
			hidden: false,
			...(r.episodeLabel ? { episodeLabel: r.episodeLabel } : {}),
			local: { url: '', ext: null, jellyfin: { sourceId: r.sourceId, itemId: r.itemId, kind: r.kind } }
		};
		changed = true;
	}
	return changed;
}

export function continueWatching(library: Library, now: number, enabledProviders: Set<string>, limit = 30): WatchItem[] {
	return Object.values(library.items)
		.filter((item) => !item.hidden && item.kind !== 'live' && (enabledProviders.has(item.providerId) || item.providerId === SOURCES_PROVIDER))
		.filter((item) => {
			if (!item.finished) return now - item.updatedAt < 180 * DAY;
			return item.kind === 'episode' && now - item.updatedAt < 14 * DAY;
		})
		.sort((a, b) => b.updatedAt - a.updatedAt)
		.slice(0, limit);
}

/** Position to seek to when resuming, or null to let the service resume by itself. */
export function resumePosition(item: WatchItem, provider: Provider): number | null {
	if (provider.resume !== 'seek' || item.finished || item.kind === 'live') return null;
	if (item.source !== 'player' || item.position < 60) return null;
	return Math.max(0, item.position - 5);
}

// ---------------------------------------------------------------------------
// Continue Watching rows read from the services themselves (Wianu readers).

interface ProviderEntry {
	id?: string;
	title?: string;
	url?: string;
	progress?: number | null;
	episodeTitle?: string | null;
	season?: number | null;
	episode?: number | null;
	storeOffer?: boolean;
}

export function mergeProviderQueue(library: Library, provider: Provider, payload: string, now: number): boolean {
	let value: unknown;
	try {
		value = JSON.parse(payload);
	} catch {
		return false;
	}
	let entries: ProviderEntry[] | null = null;
	let partial = false;
	if (Array.isArray(value)) {
		entries = value as ProviderEntry[];
	} else if (value && typeof value === 'object' && Array.isArray((value as { entries?: unknown }).entries)) {
		entries = (value as { entries: ProviderEntry[] }).entries;
		partial = (value as { partial?: boolean }).partial === true;
	}
	if (!entries) return false;

	let changed = false;
	const seen = new Set<string>();
	entries.slice(0, 100).forEach((entry, index) => {
		if (!entry.title || !entry.url || entry.storeOffer) return;
		let url: string;
		try {
			const parsed = new URL(entry.url);
			if (parsed.protocol !== 'https:') return;
			url = cleanUrl(parsed.toString());
		} catch {
			return;
		}
		const title = cleanTitle(entry.title);
		const key = `${provider.id}:${slug(title)}`;
		seen.add(key);
		const existing = library.items[key];
		const episodeLabel =
			entry.season != null && entry.episode != null ? `S${entry.season}:E${entry.episode}` : entry.episode != null ? `E${entry.episode}` : null;
		if (existing?.source === 'player' && now - existing.updatedAt < 2 * DAY) {
			return;
		}
		const progress = typeof entry.progress === 'number' && entry.progress >= 0 && entry.progress <= 1 ? entry.progress : null;
		const sameAsBefore =
			existing && existing.url === url && existing.progress === progress && existing.episodeLabel === episodeLabel;
		if (sameAsBefore && !existing.hidden) return;
		library.items[key] = {
			key,
			providerId: provider.id,
			kind: episodeLabel ? 'episode' : existing?.kind ?? 'unknown',
			title,
			episodeLabel,
			episodeTitle: entry.episodeTitle ?? null,
			url,
			artwork: existing?.artwork ?? null,
			position: existing?.source === 'player' ? existing.position : 0,
			duration: existing?.duration ?? null,
			progress,
			finished: false,
			updatedAt: existing && sameAsBefore ? existing.updatedAt : now - index * 60_000,
			source: 'provider',
			genres: existing?.genres,
			jwId: existing?.jwId ?? null,
			objectType: existing?.objectType ?? null,
			hidden: existing?.hidden ?? false
		};
		changed = true;
	});

	// A complete list means titles that left it were finished or removed there.
	if (!partial) {
		for (const item of Object.values(library.items)) {
			if (item.providerId === provider.id && item.source === 'provider' && !seen.has(item.key) && !item.hidden) {
				item.hidden = true;
				changed = true;
			}
		}
	}
	return changed;
}
