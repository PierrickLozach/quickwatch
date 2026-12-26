// Jellyfin client: everything goes through the native `jellyfin_api`
// command (it adds the authorization header and avoids browser CORS rules).
// Works with Jellyfin 10.9 and later (tested with 12.0).

export interface JellyfinSource {
	id: string;
	name: string;
	/** Base address, e.g. http://192.168.1.69:8096 */
	server: string;
	username: string;
	userId: string;
	/** Access token from the sign-in (the password itself is not kept). */
	token: string;
	/** Identifies this Quickwatch on the server (its sessions and devices list). */
	deviceId: string;
	serverName?: string;
}

export type JellyfinKind = 'Movie' | 'Series' | 'Season' | 'Episode' | 'Folder' | 'BoxSet' | 'CollectionFolder' | 'Video' | string;

export interface JellyfinItem {
	id: string;
	name: string;
	type: JellyfinKind;
	year: number | null;
	overview: string;
	/** Seconds, when known. */
	duration: number | null;
	/** Resume point in seconds (server side). */
	position: number;
	played: boolean;
	lastPlayed: number | null;
	seriesId: string | null;
	seriesName: string | null;
	seasonId: string | null;
	season: number | null;
	episode: number | null;
	image: string | null;
	backdrop: string | null;
	rating: number | null;
	collectionType: string | null;
	childCount: number | null;
}

export interface PlayPlan {
	/** Address the player opens (through the local relay). */
	url: string;
	/** 'direct': the file as it is; 'transcode': HLS made by the server. */
	method: 'direct' | 'transcode';
	mediaSourceId: string;
	playSessionId: string;
	ext: string | null;
	duration: number | null;
}

export type Call = (request: {
	server: string;
	method: 'GET' | 'POST' | 'DELETE';
	path: string;
	body?: unknown;
	token?: string | null;
	deviceId: string;
	deviceName: string;
}) => Promise<any>;

const TICKS = 10_000_000;
const FIELDS = 'Overview,ProductionYear,UserData,RunTimeTicks,SeriesId,SeasonId,ParentIndexNumber,IndexNumber,ChildCount,CommunityRating,ImageTags,BackdropImageTags,PrimaryImageAspectRatio';

export function deviceName(platform: string): string {
	return platform === 'windows' ? 'Quickwatch (Windows)' : platform === 'macos' ? 'Quickwatch (Mac)' : 'Quickwatch';
}

export function normalizeServer(input: string): string {
	let s = input.trim().replace(/\/+$/, '');
	if (!/^https?:\/\//i.test(s)) s = 'http://' + s;
	// The web interface address works too: keep only the server part.
	s = s.replace(/\/web(\/.*)?$/i, '').replace(/\/+$/, '');
	return s;
}

function qs(params: Record<string, string | number | boolean | null | undefined>): string {
	const parts = Object.entries(params)
		.filter(([, v]) => v !== null && v !== undefined && v !== '')
		.map(([k, v]) => `${encodeURIComponent(k)}=${encodeURIComponent(String(v))}`);
	return parts.length ? '?' + parts.join('&') : '';
}

export function imageUrl(source: Pick<JellyfinSource, 'server'>, itemId: string, tag: string | null | undefined, kind: 'Primary' | 'Backdrop' | 'Thumb' = 'Primary', maxHeight = 360): string | null {
	if (!tag) return null;
	return `${source.server}/Items/${itemId}/Images/${kind}${qs({ maxHeight, quality: 90, tag })}`;
}

export function toItem(source: Pick<JellyfinSource, 'server'>, raw: any): JellyfinItem {
	const ud = raw.UserData ?? {};
	const ticks = Number(raw.RunTimeTicks) || 0;
	// Episodes without their own picture use the series poster.
	const primary =
		imageUrl(source, raw.Id, raw.ImageTags?.Primary) ??
		(raw.SeriesId && raw.SeriesPrimaryImageTag ? imageUrl(source, raw.SeriesId, raw.SeriesPrimaryImageTag) : null) ??
		(raw.ParentThumbItemId && raw.ParentThumbImageTag ? imageUrl(source, raw.ParentThumbItemId, raw.ParentThumbImageTag, 'Thumb') : null);
	const backdropTag = raw.BackdropImageTags?.[0] ?? raw.ParentBackdropImageTags?.[0] ?? null;
	const backdropOwner = raw.BackdropImageTags?.[0] ? raw.Id : raw.ParentBackdropItemId ?? raw.Id;
	return {
		id: raw.Id,
		name: raw.Name ?? '',
		type: raw.Type,
		year: raw.ProductionYear ?? null,
		overview: raw.Overview ?? '',
		duration: ticks ? Math.round(ticks / TICKS) : null,
		position: Math.round((Number(ud.PlaybackPositionTicks) || 0) / TICKS),
		played: !!ud.Played,
		lastPlayed: ud.LastPlayedDate ? Date.parse(ud.LastPlayedDate) : null,
		seriesId: raw.SeriesId ?? null,
		seriesName: raw.SeriesName ?? null,
		seasonId: raw.SeasonId ?? null,
		season: raw.ParentIndexNumber ?? null,
		episode: raw.IndexNumber ?? null,
		image: primary,
		backdrop: imageUrl(source, backdropOwner, backdropTag, 'Backdrop', 540),
		rating: typeof raw.CommunityRating === 'number' ? raw.CommunityRating : null,
		collectionType: raw.CollectionType ?? null,
		childCount: raw.ChildCount ?? null
	};
}

/** "S1:E2 · Name" for episodes, the name otherwise. */
export function displayTitle(item: JellyfinItem): string {
	if (item.type === 'Episode') {
		const se = item.season !== null && item.episode !== null ? `S${item.season}:E${item.episode}` : '';
		return [item.seriesName, se, item.name].filter(Boolean).join(' · ');
	}
	return item.name;
}

export class Jellyfin {
	constructor(
		private source: JellyfinSource,
		private call: Call,
		private device: string
	) {}

	/** The original file, for an outside player such as VLC (it plays every format). */
	fileUrl(itemId: string, mediaSourceId: string): string {
		return `${this.source.server}/Videos/${itemId}/stream${qs({ static: true, mediaSourceId, ApiKey: this.source.token })}`;
	}

	private req(method: 'GET' | 'POST' | 'DELETE', path: string, body?: unknown) {
		return this.call({ server: this.source.server, method, path, body, token: this.source.token, deviceId: this.source.deviceId, deviceName: this.device });
	}

	/** Sign in; returns the source with its user id and token filled in. */
	static async login(server: string, username: string, password: string, deviceId: string, device: string, call: Call): Promise<Pick<JellyfinSource, 'server' | 'userId' | 'token' | 'serverName'>> {
		const base = normalizeServer(server);
		const info = await call({ server: base, method: 'GET', path: '/System/Info/Public', deviceId, deviceName: device });
		if (!info || info.ProductName !== 'Jellyfin Server') throw new Error('notJellyfin');
		const auth = await call({ server: base, method: 'POST', path: '/Users/AuthenticateByName', body: { Username: username, Pw: password }, deviceId, deviceName: device });
		if (!auth?.AccessToken || !auth?.User?.Id) throw new Error('badLogin');
		return { server: base, userId: auth.User.Id, token: auth.AccessToken, serverName: info.ServerName };
	}

	async libraries(): Promise<JellyfinItem[]> {
		const r = await this.req('GET', `/UserViews${qs({ userId: this.source.userId })}`);
		// Music, books and photos are not for a video player.
		return (r?.Items ?? [])
			.filter((i: any) => !['music', 'books', 'photos', 'playlists', 'livetv'].includes(i.CollectionType))
			.map((i: any) => toItem(this.source, i));
	}

	async items(parentId: string, start = 0, limit = 200): Promise<{ items: JellyfinItem[]; total: number }> {
		const r = await this.req(
			'GET',
			`/Items${qs({ userId: this.source.userId, parentId, sortBy: 'SortName', sortOrder: 'Ascending', recursive: false, fields: FIELDS, startIndex: start, limit, enableImageTypes: 'Primary,Backdrop,Thumb' })}`
		);
		return { items: (r?.Items ?? []).map((i: any) => toItem(this.source, i)), total: r?.TotalRecordCount ?? 0 };
	}

	async seasons(seriesId: string): Promise<JellyfinItem[]> {
		const r = await this.req('GET', `/Shows/${seriesId}/Seasons${qs({ userId: this.source.userId, fields: FIELDS })}`);
		return (r?.Items ?? []).map((i: any) => toItem(this.source, i));
	}

	async episodes(seriesId: string, seasonId?: string): Promise<JellyfinItem[]> {
		const r = await this.req('GET', `/Shows/${seriesId}/Episodes${qs({ userId: this.source.userId, seasonId, fields: FIELDS })}`);
		return (r?.Items ?? []).map((i: any) => toItem(this.source, i));
	}

	/** Started items (films and episodes), most recent first. */
	async resume(limit = 20): Promise<JellyfinItem[]> {
		const r = await this.req('GET', `/UserItems/Resume${qs({ userId: this.source.userId, limit, fields: FIELDS, mediaTypes: 'Video', enableImageTypes: 'Primary,Backdrop,Thumb' })}`);
		return (r?.Items ?? []).map((i: any) => toItem(this.source, i));
	}

	/** Next episode to watch for series in progress. */
	async nextUp(limit = 20): Promise<JellyfinItem[]> {
		const r = await this.req('GET', `/Shows/NextUp${qs({ userId: this.source.userId, limit, fields: FIELDS })}`);
		return (r?.Items ?? []).map((i: any) => toItem(this.source, i));
	}

	async search(term: string, limit = 24): Promise<JellyfinItem[]> {
		const r = await this.req(
			'GET',
			`/Items${qs({ userId: this.source.userId, searchTerm: term, recursive: true, includeItemTypes: 'Movie,Series,Episode', limit, fields: FIELDS })}`
		);
		return (r?.Items ?? []).map((i: any) => toItem(this.source, i));
	}

	async item(itemId: string): Promise<JellyfinItem> {
		return toItem(this.source, await this.req('GET', `/Items/${itemId}${qs({ userId: this.source.userId, fields: FIELDS })}`));
	}

	/**
	 * Ask the server how to play an item. The profile says what Safari's and
	 * Edge's engines play as they are; for anything else the server converts
	 * to HLS (H.264 + AAC, up to 5.1), so no converter is needed here.
	 */
	async plan(itemId: string, opts: { maxChannels?: number; hevc?: boolean; maxHeight?: number } = {}): Promise<PlayPlan> {
		const channels = String(opts.maxChannels ?? 6);
		const video = opts.hevc ? 'h264,hevc' : 'h264';
		const profile = {
			Name: 'Quickwatch',
			MaxStreamingBitrate: 120_000_000,
			MaxStaticBitrate: 120_000_000,
			DirectPlayProfiles: [
				{ Container: 'mp4,m4v,mov', Type: 'Video', VideoCodec: video, AudioCodec: 'aac,mp3' },
				{ Container: 'webm', Type: 'Video', VideoCodec: 'vp8,vp9,av1', AudioCodec: 'opus,vorbis' }
			],
			TranscodingProfiles: [
				{ Container: 'ts', Type: 'Video', VideoCodec: 'h264', AudioCodec: 'aac', Protocol: 'hls', Context: 'Streaming', MaxAudioChannels: channels, MinSegments: 1, BreakOnNonKeyFrames: true }
			],
			ContainerProfiles: [],
			// The picture size limit of Settings > Display: bigger files are converted down.
			CodecProfiles: opts.maxHeight
				? [{ Type: 'Video', Conditions: [{ Condition: 'LessThanEqual', Property: 'Height', Value: String(opts.maxHeight), IsRequired: false }] }]
				: [],
			SubtitleProfiles: [{ Format: 'vtt', Method: 'Hls' }]
		};
		const info = await this.req(
			'POST',
			`/Items/${itemId}/PlaybackInfo${qs({ userId: this.source.userId, isPlayback: true, autoOpenLiveStream: true, maxStreamingBitrate: 120_000_000 })}`,
			{ DeviceProfile: profile }
		);
		const ms = info?.MediaSources?.[0];
		if (!ms) throw new Error('noMedia');
		const playSessionId = info.PlaySessionId ?? '';
		const duration = ms.RunTimeTicks ? Math.round(ms.RunTimeTicks / TICKS) : null;
		if (ms.SupportsDirectPlay || (ms.SupportsDirectStream && !ms.TranscodingUrl)) {
			const container = String(ms.Container ?? '').split(',')[0] || null;
			return {
				url: `${this.source.server}/Videos/${itemId}/stream${qs({ static: true, mediaSourceId: ms.Id, playSessionId, ApiKey: this.source.token, deviceId: this.source.deviceId })}`,
				method: 'direct',
				mediaSourceId: ms.Id,
				playSessionId,
				ext: container === 'mov' ? 'mp4' : container,
				duration
			};
		}
		if (!ms.TranscodingUrl) throw new Error('noMedia');
		const sep = ms.TranscodingUrl.includes('?') ? '&' : '?';
		const path = /[?&]ApiKey=/i.test(ms.TranscodingUrl) ? ms.TranscodingUrl : `${ms.TranscodingUrl}${sep}ApiKey=${encodeURIComponent(this.source.token)}`;
		return { url: `${this.source.server}${path}`, method: 'transcode', mediaSourceId: ms.Id, playSessionId, ext: 'm3u8', duration };
	}

	/** Ends this device's session on the server (used when the source is removed). */
	signOut() {
		return this.req('POST', '/Sessions/Logout');
	}

	private report(path: string, itemId: string, plan: PlayPlan, position: number, paused = false) {
		return this.req('POST', path, {
			ItemId: itemId,
			MediaSourceId: plan.mediaSourceId,
			PlaySessionId: plan.playSessionId,
			PositionTicks: Math.max(0, Math.round(position * TICKS)),
			IsPaused: paused,
			CanSeek: true,
			PlayMethod: plan.method === 'direct' ? 'DirectPlay' : 'Transcode'
		}).catch(() => null);
	}

	started(itemId: string, plan: PlayPlan, position: number) {
		return this.report('/Sessions/Playing', itemId, plan, position);
	}

	progress(itemId: string, plan: PlayPlan, position: number, paused: boolean) {
		return this.report('/Sessions/Playing/Progress', itemId, plan, position, paused);
	}

	/** Tells the server where playback stopped (it keeps the resume point) and ends the conversion. */
	async stopped(itemId: string, plan: PlayPlan, position: number) {
		await this.report('/Sessions/Playing/Stopped', itemId, plan, position);
		if (plan.method === 'transcode') {
			await this.req('DELETE', `/Videos/ActiveEncodings${qs({ deviceId: this.source.deviceId, playSessionId: plan.playSessionId })}`).catch(() => null);
		}
	}
}
