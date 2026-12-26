// Application state (Svelte 5 runes), persistence and the glue between the
// player snapshots, the library, search and recommendations.

import { api, events, isTauri, type AppInfo } from './api';
import { resolveLanguage, systemCountry, translate } from './i18n';
import { bestMatch, popular, search, similar, type Locale } from './justwatch';
import { allProviders, defaultProviderState, enabledProviders } from './providers';
import { profileFor, rankCandidates, rankContinueWatching, seedsFor, type Recommendation } from './recommend';
import { aggregate, gatherMentions, resolvePicks } from './social';
import { applyScores, DEFAULT_SCORES, serverFilter } from './scores';
import { applyLocalPlayback, applySnapshot, continueWatching, emptyLibrary, jellyfinKey, mergeProviderQueue, mergeRemoteResume, resumePosition, SOURCES_PROVIDER, type LocalPlayback } from './tracking';
import { deviceName, Jellyfin, type JellyfinItem, type JellyfinSource } from './jellyfin';
import type {
	CommunityPick,
	DisplayEvent,
	FormatRules,
	Library,
	NativeSettings,
	Offer,
	PlayerSnapshot,
	Provider,
	ProviderState,
	Settings,
	Title,
	UpdateStatus,
	WatchItem
} from './types';

export interface SourcesView {
	selected: string | null;
	folder: string;
	tab: 'live' | 'movie' | 'series';
	category: string;
	filter: string;
	/** Scroll position per place: "share:<id>:<folder>" or "tv:<id>:<tab>:<category>". */
	scroll: Record<string, number>;
}

export type View =
	| { name: 'home' }
	| { name: 'search'; query: string }
	| { name: 'provider'; id: string }
	| { name: 'settings'; tab?: string }
	| { name: 'sources' }
	| {
			name: 'player';
			title: string;
			url: string;
			ext?: string | null;
			userAgent?: string;
			local?: { shareId: string; path: string };
			live?: boolean;
			key?: string;
			resumeAt?: number;
			/** A Jellyfin item: the player asks the server how to play it. */
			jellyfin?: { sourceId: string; itemId: string; kind: 'movie' | 'episode'; artwork: string | null; episodeLabel: string | null };
	  }
	| { name: 'history' }
	| { name: 'community' }
	| { name: 'onboarding' };

export function defaultSettings(): Settings {
	return {
		version: 1,
		language: 'auto',
		country: systemCountry(),
		onboarded: false,
		native: { sdrOnly: false, stereoOnly: false, formats: defaultFormats(), proxies: {}, keepAwake: true, autoUpdate: true, userAgent: '', keepPlaying: true, blockAds: true, blockAdsExcept: [...ADBLOCK_REFUSED] },
		display: { lock: null },
		recommendations: { timeAware: true, social: true, socialLanguages: [] },
		showRentals: false,
		scores: { ...DEFAULT_SCORES }
	};
}

/** 1.0.x had two switches; 1.1 has format rules. */
export function migrateNative(native: NativeSettings): NativeSettings {
	const formats = native.formats ?? defaultFormats();
	const video = { ...defaultFormats().video, ...(formats.video ?? {}) };
	const audio = { ...defaultFormats().audio, ...(formats.audio ?? {}) };
	if (native.sdrOnly && video.range === 'auto') video.range = 'sdr';
	if (native.stereoOnly && audio.format === 'auto') audio.format = 'stereo';
	return { ...native, sdrOnly: false, stereoOnly: false, formats: { video, audio } };
}

export function defaultFormats(): FormatRules {
	return { video: { maxHeight: 0, range: 'auto', codecs: [] }, audio: { format: 'auto' } };
}

/** Services that refuse to play when their ads are blocked (tested: france.tv). */
export const ADBLOCK_REFUSED = ['francetv', 'tf1', 'm6'];

const COMMUNITY_MAX_AGE = 12 * 3600_000;
const RECO_MAX_AGE = 30 * 60_000;

class AppStore {
	ready = $state(false);
	settings = $state<Settings>(defaultSettings());
	providerState = $state<ProviderState>(defaultProviderState(systemCountry()));
	library = $state<Library>(emptyLibrary());
	view = $state<View>({ name: 'home' });
	previousView: View = { name: 'home' };
	activeProvider = $state<string | null>(null);
	pageUrl = $state<Record<string, string>>({});
	loading = $state<Record<string, boolean>>({});
	playing = $state<Record<string, boolean>>({});
	/** Providers playing DRM-protected video right now. */
	protectedPlaying = $state<Record<string, boolean>>({});
	cinema = $state(false);
	overlay = $state(false);
	info = $state<AppInfo>({ version: '', platform: 'macos', arch: '', webview: '', updateNeedsPassword: false, adblockDomains: 0 });
	update = $state<UpdateStatus | null>(null);
	displayEvents = $state<DisplayEvent[]>([]);
	recommendations = $state<Recommendation[]>([]);
	recommendationsAt = 0;
	recommendationsLoading = $state(false);
	community = $state<CommunityPick[]>([]);
	communityAt = $state(0);
	communityLoading = $state(false);
	communityError = $state<string | null>(null);
	toast = $state<{ text: string; kind: 'info' | 'error' } | null>(null);

	private pendingResume: { providerId: string; position: number; until: number } | null = null;
	private saveTimer: ReturnType<typeof setTimeout> | null = null;
	private saveDue = 0;
	private enrichQueue = new Set<string>();
	private enrichTried = new Set<string>();
	private enriching = false;

	lang = $derived(resolveLanguage(this.settings.language));
	providers = $derived(allProviders(this.providerState));
	enabled = $derived(enabledProviders(this.providerState));
	enabledIds = $derived(new Set(this.providerState.enabled));
	locale = $derived<Locale>({ country: this.settings.country, language: resolveLanguage(this.settings.language) });

	t = (key: string, params: Record<string, string | number> = {}) => translate(this.lang, key, params);

	provider(id: string | null | undefined): Provider | undefined {
		return id ? this.providers.find((p) => p.id === id) : undefined;
	}

	continueWatching = $derived.by(() => {
		const now = Date.now();
		const items = continueWatching(this.library, now, this.enabledIds);
		if (!this.settings.recommendations.timeAware) return items;
		return rankContinueWatching(items, profileFor(this.library, new Date(now)), now);
	});

	// -------------------------------------------------------------------------
	// Startup and persistence

	async init() {
		if (!isTauri) {
			this.ready = true;
			return;
		}
		const [settings, providers, library, info, update, displayEvents, social] = await Promise.all([
			api.storeLoad<Settings>('settings'),
			api.storeLoad<ProviderState>('providers'),
			api.storeLoad<Library>('library'),
			api.appInfo(),
			api.updateStatus().catch(() => null),
			api.displayEvents().catch(() => []),
			api.storeLoad<{ at: number; key: string; picks: CommunityPick[] }>('social-cache')
		]);
		if (settings)
			this.settings = {
				...defaultSettings(),
				...settings,
				native: migrateNative({ ...defaultSettings().native, ...settings.native }),
				scores: { ...DEFAULT_SCORES, ...(settings.scores ?? {}) }
			};
		if (providers) this.providerState = providers;
		else this.providerState = defaultProviderState(this.settings.country);
		if (library?.version === 1) this.library = library;
		this.info = info;
		this.update = update;
		this.displayEvents = displayEvents;
		if (social && social.key === this.socialKey()) {
			this.community = social.picks;
			this.communityAt = social.at;
		}
		if (!this.settings.onboarded) this.view = { name: 'onboarding' };
		await api.nativeSettings(this.settings.native, false);
		await api.setLock(this.settings.display.lock);

		await events.snapshot(({ provider, snapshot }) => this.onSnapshot(provider, snapshot));
		await events.page(({ provider, url, loading }) => {
			this.pageUrl[provider] = url;
			this.loading[provider] = loading;
		});
		await events.cinema((on) => (this.cinema = on));
		await events.update((status) => (this.update = status));
		await events.display((event) => {
			this.displayEvents = [...this.displayEvents, event].slice(-300);
			if (event.cause === 'external' && event.duringPlayback) {
				this.notify(this.t('display.changedDuringPlayback', { from: event.from, to: event.to }), 'error');
			}
		});
		this.ready = true;
		for (const item of Object.values(this.library.items)) if (!item.jwId) this.enrichQueue.add(item.key);
		this.runEnrichment();
		setTimeout(() => this.refreshCommunity(false), 45_000);
		setTimeout(() => this.syncJellyfin(), 3_000);
		setInterval(() => this.syncJellyfin(), 10 * 60_000);
	}

	async saveSettings(reloadViews = false) {
		const snapshot = $state.snapshot(this.settings) as Settings;
		await api.storeSave('settings', snapshot);
		await api.nativeSettings(snapshot.native, reloadViews);
		await api.setLock(snapshot.display.lock);
	}

	async saveProviders() {
		await api.storeSave('providers', $state.snapshot(this.providerState));
	}

	/** Save soon, at most once per `delay`: a pending save is never pushed back,
	 * only brought forward, so playback (one snapshot a second) still saves. */
	saveLibrary(delay = 8000) {
		const due = Date.now() + delay;
		if (this.saveTimer && this.saveDue <= due) return;
		if (this.saveTimer) clearTimeout(this.saveTimer);
		this.saveDue = due;
		this.saveTimer = setTimeout(() => {
			this.saveTimer = null;
			api.storeSave('library', $state.snapshot(this.library)).catch((e) => console.error('library save', e));
		}, delay);
	}

	notify(text: string, kind: 'info' | 'error' = 'info') {
		this.toast = { text, kind };
		setTimeout(() => {
			if (this.toast?.text === text) this.toast = null;
		}, 6000);
	}

	// -------------------------------------------------------------------------
	// Navigation

	go(view: View) {
		if (view.name !== 'provider' && this.view.name === 'provider') {
			// Leaving a service pauses it, like closing a TV app.
			api.hide(true).catch(() => {});
			this.activeProvider = null;
		}
		if (this.view.name !== 'provider') this.previousView = this.view;
		this.view = view;
		if (view.name === 'provider') api.reveal().catch(() => {});
	}

	async openProvider(provider: Provider, url?: string | null) {
		if (this.view.name !== 'provider') this.previousView = this.view;
		this.view = { name: 'provider', id: provider.id };
		this.activeProvider = provider.id;
		try {
			await api.open(provider, url ?? null);
		} catch (error) {
			this.notify(String(error), 'error');
		}
	}

	/** Progress from the built-in player (IPTV VOD, files on shares). */
	recordLocalPlayback(p: LocalPlayback) {
		if (applyLocalPlayback(this.library, p, Date.now())) this.saveLibrary(3000);
	}

	/** Where "My sources" was left (source, folder, tab, category, filter, scroll), to come back there. */
	sourcesView: SourcesView | null = null;
	/** Where a Jellyfin page was left (library, series, season, filter, scroll). */
	jellyfinView: { sourceId: string; library: string; seriesId: string | null; season: string; filter: string; scroll: number } | null = null;

	/**
	 * Reconnect a network share saved in "My sources" (after a restart, the
	 * app has not connected it yet). Returns false if it no longer exists.
	 */
	async ensureShare(shareId: string): Promise<boolean> {
		const doc = await api.storeLoad<{ shares?: Array<{ id: string; server: string; share: string; username: string; password: string }> }>('sources').catch(() => null);
		const share = doc?.shares?.find((s) => s.id === shareId);
		if (!share) return false;
		await api.smbConnect(share.id, { server: share.server, share: share.share, username: share.username, password: share.password });
		return true;
	}

	/** Open the built-in player (IPTV, network shares). */
	play(view: Extract<View, { name: 'player' }>) {
		this.go(view);
	}

	async openItem(item: WatchItem) {
		const jf = item.local?.jellyfin;
		if (item.providerId === SOURCES_PROVIDER && jf) {
			this.play({
				name: 'player',
				title: item.title,
				url: '',
				key: jellyfinKey(jf.sourceId, jf.itemId),
				resumeAt: item.finished ? 0 : Math.max(0, item.position - 5),
				jellyfin: { sourceId: jf.sourceId, itemId: jf.itemId, kind: jf.kind ?? (item.kind === 'episode' ? 'episode' : 'movie'), artwork: item.artwork ?? null, episodeLabel: item.episodeLabel ?? null }
			});
			return;
		}
		if (item.providerId === SOURCES_PROVIDER && item.local) {
			this.play({
				name: 'player',
				title: item.title,
				url: item.local.url,
				ext: item.local.ext,
				userAgent: item.local.userAgent,
				local: item.local.share,
				key: item.key.slice(SOURCES_PROVIDER.length + 1),
				resumeAt: item.finished ? 0 : Math.max(0, item.position - 5)
			});
			return;
		}
		const provider = this.provider(item.providerId);
		if (!provider) return;
		const position = resumePosition(item, provider);
		this.pendingResume = position !== null ? { providerId: provider.id, position, until: Date.now() + 120_000 } : null;
		await this.openProvider(provider, item.url);
	}

	// --- Jellyfin ------------------------------------------------------------

	async jellyfinSources(): Promise<JellyfinSource[]> {
		const doc = await api.storeLoad<{ jellyfin?: JellyfinSource[] }>('sources').catch(() => null);
		return doc?.jellyfin ?? [];
	}

	jellyfinClient(source: JellyfinSource): Jellyfin {
		return new Jellyfin(source, (r) => api.jellyfin(r), deviceName(this.info?.platform ?? ''));
	}

	/** Play a Jellyfin film or episode in the built-in player. */
	playJellyfin(source: JellyfinSource, item: JellyfinItem, fromStart = false) {
		const episode = item.type === 'Episode';
		const label = episode && item.season !== null && item.episode !== null ? `S${item.season}:E${item.episode}` : null;
		this.play({
			name: 'player',
			title: episode ? (item.seriesName ?? item.name) : item.name,
			url: '',
			key: jellyfinKey(source.id, item.id),
			resumeAt: fromStart || item.played ? 0 : Math.max(0, item.position - 5),
			jellyfin: { sourceId: source.id, itemId: item.id, kind: episode ? 'episode' : 'movie', artwork: item.backdrop ?? item.image, episodeLabel: label && item.name ? `${label} · ${item.name}` : label }
		});
	}

	/** Resume points kept by the Jellyfin servers (started on the TV, a phone…). */
	async syncJellyfin() {
		const sources = await this.jellyfinSources();
		let changed = false;
		for (const source of sources) {
			try {
				const items = await this.jellyfinClient(source).resume(30);
				changed =
					mergeRemoteResume(
						this.library,
						items
							.filter((i) => i.duration && i.lastPlayed)
							.map((i) => ({
								sourceId: source.id,
								itemId: i.id,
								title: i.type === 'Episode' ? (i.seriesName ?? i.name) : i.name,
								kind: i.type === 'Episode' ? ('episode' as const) : ('movie' as const),
								episodeLabel: i.type === 'Episode' && i.season !== null && i.episode !== null ? `S${i.season}:E${i.episode} · ${i.name}` : null,
								position: i.position,
								duration: i.duration!,
								lastPlayed: i.lastPlayed!,
								artwork: i.backdrop ?? i.image,
								// Listed as "resume" by the server: started, not finished.
								finished: false
							}))
					) || changed;
			} catch {
				// Server off or away from home: keep what we have.
			}
		}
		if (changed) this.saveLibrary(1000);
	}

	async openOffer(offer: Offer) {
		const provider = offer.providerId ? this.provider(offer.providerId) : undefined;
		if (provider) {
			await this.openProvider(provider, offer.url);
		} else {
			await api.openExternal(offer.url);
		}
	}

	/** Open the first offer of a title on one of the user's services. */
	async watch(title: Title) {
		const offer =
			title.offers.find((o) => o.providerId && this.enabledIds.has(o.providerId) && ['FLATRATE', 'FREE', 'ADS'].includes(o.monetization)) ??
			title.offers.find((o) => o.providerId && this.enabledIds.has(o.providerId)) ??
			title.offers[0];
		if (offer) await this.openOffer(offer);
	}

	leaveProvider() {
		api.hide(true).catch(() => {});
		this.activeProvider = null;
		const back = this.previousView.name === 'provider' ? { name: 'home' as const } : this.previousView;
		this.view = back;
	}

	setOverlay(open: boolean) {
		this.overlay = open;
		if (this.view.name !== 'provider') return;
		if (open) api.hide(false).catch(() => {});
		else api.reveal().catch(() => {});
	}

	// -------------------------------------------------------------------------
	// Player snapshots

	private onSnapshot(providerId: string, snapshot: PlayerSnapshot) {
		const provider = this.provider(providerId);
		if (!provider) return;
		const now = Date.now();
		this.pageUrl[providerId] = snapshot.url;
		this.playing[providerId] = !!snapshot.video && !snapshot.video.paused && !snapshot.video.ended;
		this.protectedPlaying[providerId] = this.playing[providerId] && !!snapshot.video?.drm;

		let save = false;
		for (const event of snapshot.events ?? []) {
			if (event.type === 'cw' && mergeProviderQueue(this.library, provider, event.payload, now)) save = true;
		}

		const result = applySnapshot(this.library, provider, snapshot, now);
		if (result.changed && result.key) {
			save = true;
			const item = this.library.items[result.key];
			if (!item.jwId && !this.enrichTried.has(item.key)) {
				this.enrichQueue.add(item.key);
				this.runEnrichment();
			}
		}
		if (save) this.saveLibrary(result.important ? 1000 : 8000);

		const pending = this.pendingResume;
		if (pending && pending.providerId === providerId) {
			const video = snapshot.video;
			if (now > pending.until) {
				this.pendingResume = null;
			} else if (video && !video.live && !video.paused && (video.d ?? 0) > pending.position) {
				this.pendingResume = null;
				if (video.t + 30 < pending.position) {
					api.seek(providerId, pending.position).catch(() => {});
				}
			}
		}
	}

	/** Look titles up in the catalogue (genres, type, poster) for recommendations. */
	private async runEnrichment() {
		if (this.enriching) return;
		this.enriching = true;
		try {
			while (this.enrichQueue.size) {
				const key = this.enrichQueue.values().next().value as string;
				this.enrichQueue.delete(key);
				this.enrichTried.add(key);
				const item = this.library.items[key];
				if (!item || item.jwId || item.kind === 'live') continue;
				try {
					const results = await search(item.title, this.locale, this.providers, 6);
					const match = bestMatch(results, item.title, {
						objectType: item.kind === 'episode' ? 'SHOW' : item.kind === 'movie' ? 'MOVIE' : null,
						providerId: item.providerId
					});
					if (match) {
						item.jwId = match.jwId;
						item.genres = match.genres;
						item.objectType = match.objectType;
						if (!item.artwork && match.poster) item.artwork = match.poster;
						this.saveLibrary();
					}
				} catch {
					// Offline: try again next launch.
					this.enrichTried.delete(key);
					break;
				}
				await new Promise((r) => setTimeout(r, 400));
			}
		} finally {
			this.enriching = false;
		}
	}

	hideItem(item: WatchItem) {
		const stored = this.library.items[item.key];
		if (stored) {
			stored.hidden = true;
			this.saveLibrary(500);
		}
	}

	markFinished(item: WatchItem) {
		const stored = this.library.items[item.key];
		if (stored) {
			stored.finished = true;
			stored.kind === 'episode' ? (stored.updatedAt = Date.now()) : (stored.hidden = true);
			this.saveLibrary(500);
		}
	}

	async clearHistory() {
		this.library = emptyLibrary();
		await api.storeSave('library', $state.snapshot(this.library));
	}

	// -------------------------------------------------------------------------
	// Recommendations

	async refreshRecommendations(force = false) {
		if (!isTauri || this.recommendationsLoading) return;
		if (!force && Date.now() - this.recommendationsAt < RECO_MAX_AGE && this.recommendations.length) return;
		this.recommendationsLoading = true;
		try {
			const now = new Date();
			const library = $state.snapshot(this.library) as Library;
			const profile = profileFor(library, now);
			const candidates: Array<{ title: Title; from: 'similar' | 'genre' | 'popular'; because?: string }> = [];
			const jobs: Array<Promise<void>> = [];

			for (const seed of seedsFor(profile, library, 3)) {
				jobs.push(
					similar(seed.jwId!, this.locale, this.providers, 15).then((titles) => {
						for (const title of titles) candidates.push({ title, from: 'similar', because: seed.title });
					})
				);
			}
			const objectTypes: Array<'MOVIE' | 'SHOW'> = profile.seriesShare >= 0.5 ? ['SHOW'] : ['MOVIE'];
			const genres = profile.genres.slice(0, 2).map((g) => g.genre);
			// JustWatch's package filter is unreliable (and slow with many
			// packages): ask for what is popular, keep what is on your services.
			const monetizationTypes = ['FLATRATE', 'FREE', 'ADS'];
			const scoreFilter = serverFilter(this.settings.scores);
			for (const genre of genres) {
				jobs.push(
					popular({ genres: [genre], objectTypes, monetizationTypes, ...scoreFilter }, this.locale, this.providers, 40).then((titles) => {
						for (const title of titles) candidates.push({ title, from: 'genre' });
					})
				);
			}
			jobs.push(
				popular({ objectTypes, monetizationTypes, ...scoreFilter }, this.locale, this.providers, 40).then((titles) => {
					for (const title of titles) candidates.push({ title, from: 'popular' });
				})
			);
			if (profile.evidence < 1) {
				// Little history: mix in the other kind so the row is not one-sided.
				const other: Array<'MOVIE' | 'SHOW'> = objectTypes[0] === 'SHOW' ? ['MOVIE'] : ['SHOW'];
				jobs.push(
					popular({ objectTypes: other, monetizationTypes, ...scoreFilter }, this.locale, this.providers, 20).then((titles) => {
						for (const title of titles) candidates.push({ title, from: 'popular' });
					})
				);
			}
			await Promise.allSettled(jobs);
			const filter = { ...this.settings.scores, sort: 'relevance' as const };
			const kept = candidates.filter((c) => applyScores([c.title], filter, (t) => t).length > 0);
			this.recommendations = rankCandidates(kept, profile, library, this.enabledIds, 24);
			this.recommendationsAt = Date.now();
		} finally {
			this.recommendationsLoading = false;
		}
	}

	/** Community picks after the score filter (and sorted by score if chosen). */
	communityShown = $derived(applyScores(this.community, this.settings.scores, (p) => p.title));

	momentLabel(): string {
		const now = new Date();
		const day = now.toLocaleDateString(this.lang, { weekday: 'long' });
		const part = profileFor(this.library, now).part;
		return this.t(`moment.${part}`, { day });
	}

	private socialLanguages(): string[] {
		const chosen = this.settings.recommendations.socialLanguages;
		return chosen.length ? chosen : [this.lang];
	}

	private socialKey(): string {
		return `${this.settings.country}:${this.socialLanguages().join(',')}`;
	}

	async refreshCommunity(force: boolean) {
		if (!isTauri || this.communityLoading || !this.settings.recommendations.social) return;
		if (!force && Date.now() - this.communityAt < COMMUNITY_MAX_AGE && this.community.length) return;
		this.communityLoading = true;
		this.communityError = null;
		try {
			const mentions = await gatherMentions(this.socialLanguages());
			const groups = aggregate(mentions);
			const library = $state.snapshot(this.library) as Library;
			const picks = await resolvePicks(groups, this.locale, this.providers, this.enabledIds, library);
			this.community = picks.slice(0, 40);
			this.communityAt = Date.now();
			await api.storeSave('social-cache', { at: this.communityAt, key: this.socialKey(), picks: $state.snapshot(this.community) });
			if (!picks.length) this.communityError = this.t('community.empty');
		} catch (error) {
			this.communityError = String(error);
		} finally {
			this.communityLoading = false;
		}
	}
}

export const app = new AppStore();
