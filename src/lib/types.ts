// Shared types for the interface.

export type ResumeStrategy = 'native' | 'seek';

export interface Provider {
	id: string;
	name: string;
	/** Brand colour for the tile. */
	color: string;
	/** Short text shown when no favicon is available. */
	mark: string;
	homeUrl: string;
	hosts: string[];
	/** URL template with {query}, or null when the service has no search URL. */
	search: string | null;
	/** JustWatch package technical names that belong to this service. */
	justwatch: string[];
	/** "native": the service resumes by itself; "seek": Quickwatch seeks. */
	resume: ResumeStrategy;
	/** Wianu Continue Watching reader to install, if any. */
	cw?: string | null;
	/** Countries where the service is offered (ISO codes), or ["*"]. */
	regions: string[];
	/** Has live TV channels. */
	live?: boolean;
	custom?: boolean;
}

export interface ProviderState {
	enabled: string[];
	order: string[];
	custom: Provider[];
}

export type ItemKind = 'movie' | 'episode' | 'live' | 'unknown';

export interface WatchItem {
	key: string;
	providerId: string;
	kind: ItemKind;
	/** Movie title, or series title for episodes. */
	title: string;
	episodeLabel?: string | null;
	episodeTitle?: string | null;
	/** Page to open to resume. */
	url: string;
	artwork?: string | null;
	position: number;
	duration?: number | null;
	progress?: number | null;
	finished: boolean;
	updatedAt: number;
	/** "player": seen playing in Quickwatch; "provider": read from the service's own row. */
	source: 'player' | 'provider';
	genres?: string[];
	jwId?: string | null;
	objectType?: 'MOVIE' | 'SHOW' | null;
	hidden?: boolean;
}

export interface WatchSession {
	key: string;
	providerId: string;
	kind: ItemKind;
	start: number;
	end: number;
	seconds: number;
}

export interface Library {
	version: 1;
	items: Record<string, WatchItem>;
	sessions: WatchSession[];
}

export interface VideoState {
	t: number;
	d: number | null;
	paused: boolean;
	ended: boolean;
	live: boolean;
	w: number;
	h: number;
	frames?: { total: number; dropped: number } | null;
	drm?: string | null;
}

export interface PlayerSnapshot {
	v: 1;
	url: string;
	title: string | null;
	video: VideoState | null;
	media: { title: string | null; artist: string | null; album: string | null; artwork: string | null } | null;
	og: { title: string | null; image: string | null } | null;
	hints: {
		title?: string | null;
		series?: string | null;
		episodeLabel?: string | null;
		episodeTitle?: string | null;
	} | null;
	fullscreen: boolean;
	events: Array<{ type: 'cw'; handler: string; payload: string } | { type: 'ended'; url: string }>;
}

export interface Offer {
	providerId: string | null;
	packageName: string;
	technicalName: string;
	monetization: string;
	url: string;
}

export interface Title {
	jwId: string;
	objectType: 'MOVIE' | 'SHOW';
	title: string;
	year: number | null;
	poster: string | null;
	description: string | null;
	runtime: number | null;
	genres: string[];
	imdbScore: number | null;
	scores: Scores;
	offers: Offer[];
}

export interface Scores {
	/** IMDb rating 0-10 and number of votes. */
	imdb: number | null;
	imdbVotes: number | null;
	/** TMDB rating 0-10. */
	tmdb: number | null;
	/** Rotten Tomatoes Tomatometer, 0-100 %. */
	rottenTomatoes: number | null;
	certifiedFresh: boolean;
}

export type ScoreSource = 'imdb' | 'tmdb' | 'rottenTomatoes';

export interface ScoreFilter {
	source: ScoreSource;
	/** On the source's own scale (IMDb/TMDB 0-10, Rotten Tomatoes 0-100). */
	min: number | null;
	/** IMDb only: ignore ratings based on too few votes. */
	minVotes: number;
	sort: 'relevance' | 'score';
}

export interface DisplayMode {
	width: number;
	height: number;
	pixelWidth: number;
	pixelHeight: number;
	refresh: number;
	bits: number;
	interlaced: boolean;
	nativeId: number;
}

export interface DisplayInfo {
	id: string;
	name: string;
	primary: boolean;
	builtin: boolean;
	current: DisplayMode;
	modes: DisplayMode[];
	hdr: { supported: boolean; enabled: boolean } | null;
}

export type Scope = 'app' | 'session' | 'permanent';
export type RestorePolicy = 'never' | 'whenStopped' | 'immediately';

export interface LockConfig {
	displayId: string;
	mode: DisplayMode;
	scope: Scope;
	applyAtLaunch: boolean;
	restore: RestorePolicy;
	hdr: boolean | null;
}

export interface DisplayEvent {
	at: number;
	displayId: string;
	from: string;
	to: string;
	hdrFrom: boolean | null;
	hdrTo: boolean | null;
	duringPlayback: boolean;
	provider: string | null;
	cause: 'external' | 'quickwatch' | 'restore' | 'gaveUp';
}

export interface SystemCheck {
	id: string;
	state: string;
	recommended: string;
	fixable: boolean;
}

export interface UpdateStatus {
	current: string;
	available: string | null;
	notes: string | null;
	phase: 'idle' | 'checking' | 'downloading' | 'ready' | 'installed' | 'error' | 'upToDate';
	error: string | null;
	lastCheck: number | null;
}

export interface NativeSettings {
	sdrOnly: boolean;
	stereoOnly: boolean;
	keepAwake: boolean;
	autoUpdate: boolean;
	userAgent: string;
	keepPlaying: boolean;
	blockAds: boolean;
	blockAdsExcept: string[];
}

export interface Settings {
	version: 1;
	/** "auto" follows the system language. */
	language: string;
	country: string;
	onboarded: boolean;
	native: NativeSettings;
	display: { lock: LockConfig | null };
	recommendations: {
		timeAware: boolean;
		social: boolean;
		/** Languages to read community picks in; empty = interface language. */
		socialLanguages: string[];
	};
	/** Show titles you can only rent or buy in search results. */
	showRentals: boolean;
	/** Score filter used by recommendations and community picks (search has its own, starting from this one). */
	scores: ScoreFilter;
}

export interface CommunityPick {
	title: Title;
	mentions: number;
	score: number;
	quotes: Array<{ text: string; source: string; url: string; score: number }>;
}
