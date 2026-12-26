// Typed bridge to the native side.

import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type {
	DisplayEvent,
	DisplayInfo,
	DisplayMode,
	LockConfig,
	NativeSettings,
	PlayerSnapshot,
	Provider,
	Scope,
	SystemCheck,
	UpdateStatus
} from './types';

export interface PlaybackProbe {
	provider: string;
	result: {
		drm: { fairplay: boolean; playreadyHardware: boolean; playready: boolean; widevine: boolean };
		hdrScreen: boolean;
		codecs: Record<string, boolean>;
		filters: { formats: unknown; active: boolean };
		userAgent: string;
	};
}

export const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

export interface AppInfo {
	version: string;
	platform: 'macos' | 'windows' | 'linux' | string;
	arch: string;
	webview: string;
	updateNeedsPassword: boolean;
	adblockDomains: number;
}

function spec(provider: Provider) {
	return {
		id: provider.id,
		name: provider.name,
		homeUrl: provider.homeUrl,
		hosts: provider.hosts,
		cw: provider.cw ?? null
	};
}

export const api = {
	storeLoad: <T>(name: string) => invoke<T | null>('store_load', { name }),
	storeSave: (name: string, value: unknown) => invoke<void>('store_save', { name, value }),
	nativeSettings: (settings: NativeSettings, reloadViews: boolean) =>
		invoke<void>('native_settings_set', { settings, reloadViews }),

	open: (provider: Provider, url?: string | null) => invoke<void>('browser_open', { spec: spec(provider), url: url ?? null }),
	hide: (pause: boolean) => invoke<void>('browser_hide', { pause }),
	reveal: () => invoke<void>('browser_reveal'),
	bounds: (bounds: { x: number; y: number; width: number; height: number; viewportHeight: number }) => invoke<void>('browser_bounds', { bounds }),
	nav: (provider: string, action: 'back' | 'forward' | 'reload' | 'home') => invoke<void>('browser_nav', { provider, action }),
	seek: (provider: string, seconds: number) => invoke<void>('browser_seek', { provider, seconds }),
	close: (provider: string) => invoke<void>('browser_close', { provider }),
	cinema: (on: boolean) => invoke<void>('browser_cinema', { on }),
	probe: (provider?: string | null) => invoke<PlaybackProbe>('browser_probe', { provider: provider ?? null }),
	openExternal: (url: string, edge = false) => invoke<void>('open_external', { url, edge }),
	displayLinkStatus: () => invoke<boolean>('displaylink_status'),

	sourceFetch: (url: string, userAgent?: string) => invoke<string>('source_fetch', { url, userAgent: userAgent || null }),
	streamUrl: (url: string, userAgent?: string) => invoke<string>('source_stream_url', { url, userAgent: userAgent || null }),
	smbConnect: (id: string, share: { server: string; share: string; username: string; password: string }) =>
		invoke<{ root: string }>('smb_connect', { id, share }),
	smbList: (id: string, path: string) =>
		invoke<Array<{ name: string; path: string; dir: boolean; size: number; modified: number }>>('smb_list', { id, path }),
	smbFileUrl: (id: string, path: string) => invoke<string>('smb_file_url', { id, path }),
	smbDisconnect: (id: string) => invoke<void>('smb_disconnect', { id }),
	externalPlayerName: () => invoke<string | null>('external_player_name'),
	openExternalPlayer: (target: { url?: string; shareId?: string; path?: string }) =>
		invoke<void>('open_in_external_player', { url: target.url ?? null, shareId: target.shareId ?? null, path: target.path ?? null }),
	uiLog: (message: string) => invoke<boolean>('ui_log', { message }).catch(() => false),
	localPlay: (id: string, path: string) => invoke<{ url: string; mode: 'direct' | 'converted' }>('local_play', { id, path }),
	remotePlay: (url: string, userAgent?: string) => invoke<{ url: string; mode: 'direct' | 'converted' }>('remote_play', { url, userAgent: userAgent || null }),
	transcodeStop: () => invoke<void>('transcode_stop').catch(() => {}),
	transcodeAvailable: () => invoke<boolean>('transcode_available').catch(() => false),
	jellyfin: (request: { server: string; method: 'GET' | 'POST' | 'DELETE'; path: string; body?: unknown; token?: string | null; deviceId: string; deviceName: string }) =>
		invoke<any>('jellyfin_api', { request }),
	probeStreams: (urls: string[], userAgent?: string) => invoke<boolean[]>('source_probe', { urls, userAgent: userAgent || null }),
	proxyTest: (proxy: string) => invoke<{ ip: string; country: string }>('proxy_test', { proxy }),
	displayLinkSet: (running: boolean) => invoke<void>('displaylink_set', { running }),

	displays: () => invoke<DisplayInfo[]>('display_list'),
	applyMode: (displayId: string, mode: DisplayMode, scope: Scope, force = false) =>
		invoke<DisplayMode>('display_apply', { displayId, mode, scope, force }),
	setLock: (lock: LockConfig | null) => invoke<void>('display_set_lock', { lock }),
	setHdr: (displayId: string, enabled: boolean) => invoke<void>('display_set_hdr', { displayId, enabled }),
	displayEvents: () => invoke<DisplayEvent[]>('display_events'),
	clearDisplayEvents: () => invoke<void>('display_clear_events'),
	systemChecks: () => invoke<SystemCheck[]>('system_checks'),
	systemFix: (id: string, value: 'on' | 'off') => invoke<void>('system_fix', { id, value }),
	autostart: () => invoke<boolean>('autostart_get'),
	setAutostart: (enabled: boolean) => invoke<void>('autostart_set', { enabled }),

	justwatch: <T>(query: string, variables: Record<string, unknown>) =>
		invoke<{ data?: T; errors?: Array<{ message: string }> }>('jw_query', { body: { query, variables } }),
	lemmy: <T>(instance: string, path: string, query: Record<string, string | number>) =>
		invoke<T>('lemmy_get', { instance, path, query: Object.entries(query).map(([k, v]) => [k, String(v)]) }),
	reddit: <T>(url: string) => invoke<T>('reddit_read', { url }),

	updateStatus: () => invoke<UpdateStatus>('update_status'),
	updateCheck: () => invoke<UpdateStatus>('update_check'),
	updateRestart: () => invoke<void>('update_restart'),
	appInfo: () => invoke<AppInfo>('app_info')
};

export const events = {
	snapshot: (handler: (e: { provider: string; snapshot: PlayerSnapshot }) => void): Promise<UnlistenFn> =>
		listen<{ provider: string; snapshot: PlayerSnapshot }>('player-snapshot', (e) => handler(e.payload)),
	page: (handler: (e: { provider: string; url: string; loading: boolean }) => void) =>
		listen<{ provider: string; url: string; loading: boolean }>('provider-page', (e) => handler(e.payload)),
	cinema: (handler: (on: boolean) => void) => listen<boolean>('cinema', (e) => handler(e.payload)),
	display: (handler: (e: DisplayEvent) => void) => listen<DisplayEvent>('display-event', (e) => handler(e.payload)),
	update: (handler: (s: UpdateStatus) => void) => listen<UpdateStatus>('update-status', (e) => handler(e.payload))
};
