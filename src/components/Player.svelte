<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import { api } from '../lib/api';
	import { app } from '../lib/app.svelte';
	import { engineFor } from '../lib/iptv';

	let {
		title,
		url,
		ext = null,
		userAgent = '',
		local = undefined,
		live = false,
		key = '',
		resumeAt = 0
	}: {
		title: string;
		url: string;
		ext?: string | null;
		userAgent?: string;
		local?: { shareId: string; path: string };
		live?: boolean;
		key?: string;
		resumeAt?: number;
	} = $props();

	let video: HTMLVideoElement | undefined = $state();
	let error = $state('');
	let externalName = $state<string | null>(null);
	let destroy: (() => void) | null = null;
	let watchdog: ReturnType<typeof setTimeout> | undefined;
	/** Played through on-the-fly conversion (shown in the toolbar). */
	let converted = $state(false);
	let diag: ReturnType<typeof setInterval> | undefined;

	/** How to play a file of a share, reconnecting the share if needed. */
	async function localTarget(file: { shareId: string; path: string }) {
		try {
			return await api.localPlay(file.shareId, file.path);
		} catch (e) {
			if (!/not connected/.test(String(e))) throw e;
			if (!(await app.ensureShare(file.shareId))) throw new Error('shareGone');
			return await api.localPlay(file.shareId, file.path);
		}
	}

	function explain(e: unknown): string {
		const text = String(e instanceof Error ? e.message : e);
		if (text === 'shareGone') return app.t('player.shareGone');
		if (/cannot be reached/.test(text)) return app.t('sources.err.unreachable', { server: text.replace(/ cannot be reached.*$/, '') });
		if (/user name or password was refused/.test(text)) return app.t('sources.err.refused');
		if (/not in a shared folder|No such file|os error 2/i.test(text)) return app.t('player.fileGone');
		if (/ffmpeg missing/.test(text)) return app.t(app.info.platform === 'windows' ? 'player.needsFfmpegWindows' : 'player.needsFfmpegMac');
		if (/cannot be read/.test(text)) return app.t('player.unreadable');
		return text;
	}
	const engine = $derived(engineFor(url, ext));

	async function start() {
		error = '';
		if (!video) return;
		// Files: the app says whether the engine plays them as they are, or
		// converts them on the fly (AVI, MKV, AC-3 sound...). Remote films in
		// such formats are converted too; live streams keep their engine.
		let src: string;
		let mode = engine;
		try {
			if (local) {
				const target = await localTarget(local);
				src = target.url;
				mode = target.mode === 'converted' ? 'hls' : 'native';
			} else if (engine === 'external' && !live) {
				src = (await api.remotePlay(url, userAgent)).url;
				mode = 'hls';
			} else if (engine === 'external') {
				error = app.t('player.needsExternal');
				return;
			} else {
				src = await api.streamUrl(url, userAgent);
			}
		} catch (e) {
			error = explain(e);
			return;
		}
		converted = mode === 'hls' && (Boolean(local) || engine === 'external');
		const fail = (detail: string) => {
			if (!error) error = app.t('player.failed', { detail });
			clearTimeout(watchdog);
		};
		// The engines report some failures only as an error on the element
		// (the crossed-out play icon), and dead servers sometimes never answer.
		video.addEventListener('error', () => fail(video?.error?.message || `code ${video?.error?.code ?? '?'}`), { once: true });
		video.addEventListener('playing', () => clearTimeout(watchdog), { once: true });
		watchdog = setTimeout(() => {
			if (video && video.readyState < 2 && !error) error = app.t('player.noAnswer');
		}, 20000);
		if (mode === 'hls' && !video.canPlayType('application/vnd.apple.mpegurl')) {
			const { default: Hls } = await import('hls.js/light');
			if (!Hls.isSupported()) return fail('HLS');
			const hls = new Hls({ lowLatencyMode: live, backBufferLength: 30 });
			hls.on(Hls.Events.ERROR, (_e: unknown, data: { fatal: boolean; details: string }) => {
				if (data.fatal) fail(data.details);
			});
			hls.loadSource(src);
			hls.attachMedia(video);
			destroy = () => hls.destroy();
		} else if (mode === 'mpegts') {
			const mpegts = (await import('mpegts.js')).default;
			if (!mpegts.getFeatureList().mseLivePlayback) return fail('MPEG-TS');
			const player = mpegts.createPlayer({ type: ext === 'flv' ? 'flv' : 'mpegts', isLive: live, url: src });
			player.on(mpegts.Events.ERROR, (type: string, detail: string) => fail(`${type} ${detail}`));
			player.attachMediaElement(video);
			player.load();
			destroy = () => {
				player.destroy();
			};
		} else {
			video.src = src;
		}
		if (!live && resumeAt > 5) {
			video.addEventListener('loadedmetadata', () => (video!.currentTime = resumeAt), { once: true });
		}
		video.play().catch(() => {});
	}

	function remember() {
		if (!video || live || !key || !Number.isFinite(video.duration)) return;
		const nearEnd = video.duration - video.currentTime < 60;
		app.recordLocalPlayback({ key, title, position: video.currentTime, duration: video.duration, local, url, ext, userAgent, finished: nearEnd });
	}

	async function openExternal() {
		try {
			await api.openExternalPlayer(local ? { shareId: local.shareId, path: local.path } : { url });
		} catch (e) {
			error = String(e);
		}
	}

	function keys(event: KeyboardEvent) {
		if (!video || (event.target as HTMLElement)?.tagName === 'INPUT') return;
		if (event.key === ' ') {
			event.preventDefault();
			video.paused ? video.play() : video.pause();
		} else if (event.key === 'ArrowRight' && !live) video.currentTime += 10;
		else if (event.key === 'ArrowLeft' && !live) video.currentTime -= 10;
		else if (event.key === 'f') video.requestFullscreen?.();
	}

	let timer: ReturnType<typeof setInterval> | undefined;
	onMount(() => {
		api.externalPlayerName().then((n) => (externalName = n)).catch(() => {});
		start();
		timer = setInterval(remember, 5000);
		api.uiLog('player opened').then((debug) => {
			// WebKit gives Web Audio no sound from HLS: leave converted streams alone.
			if (!debug || !video || converted || engine === 'hls') return;
			// Debug only: measure the sound level the page actually outputs.
			let level = () => -1;
			try {
				const ctx = new AudioContext();
				const source = ctx.createMediaElementSource(video);
				const analyser = ctx.createAnalyser();
				analyser.fftSize = 2048;
				source.connect(analyser);
				analyser.connect(ctx.destination);
				const buf = new Float32Array(analyser.fftSize);
				level = () => {
					analyser.getFloatTimeDomainData(buf);
					let sum = 0;
					for (const x of buf) sum += x * x;
					return Math.sqrt(sum / buf.length);
				};
				video.addEventListener('play', () => ctx.resume());
			} catch (e) {
				api.uiLog(`analyser failed ${e}`);
			}
			diag = setInterval(() => {
				if (!video) return;
				const v = video;
				const ranges = Array.from({ length: v.buffered.length }, (_, i) => `${v.buffered.start(i).toFixed(0)}-${v.buffered.end(i).toFixed(0)}`).join(',');
				const tracks = (v as HTMLVideoElement & { audioTracks?: { length: number; [i: number]: { enabled: boolean } } }).audioTracks;
				const at = tracks ? `${tracks.length}:${Array.from({ length: tracks.length }, (_, i) => (tracks[i].enabled ? 1 : 0)).join('')}` : '?';
				api.uiLog(`player t=${v.currentTime.toFixed(1)} paused=${v.paused} vol=${v.volume} rs=${v.readyState} rms=${level().toFixed(4)} tracks=${at} buf=${ranges}`);
			}, 2000);
		});
		window.addEventListener('keydown', keys);
	});
	onDestroy(() => {
		remember();
		clearInterval(timer);
		clearTimeout(watchdog);
		clearInterval(diag);
		if (converted) api.transcodeStop();
		window.removeEventListener('keydown', keys);
		destroy?.();
		if (video) {
			video.removeAttribute('src');
			video.load();
		}
	});
</script>

<div class="player">
	<div class="toolbar">
		<button class="ghost" onclick={() => app.go({ name: 'sources' })}>‹ {app.t('nav.sources')}</button>
		<strong class="title">{title}</strong>
		{#if live}<span class="pill live">{app.t('player.live')}</span>{/if}
		{#if converted}<span class="pill" title={app.t('player.convertedHint')}>{app.t('player.converted')}</span>{/if}
		<span class="spacer"></span>
		{#if externalName}
			<button class="ghost small" onclick={openExternal}>{app.t('player.openIn', { app: externalName })}</button>
		{/if}
	</div>
	<!-- svelte-ignore a11y_media_has_caption -->
	<video bind:this={video} controls playsinline autoplay crossorigin="anonymous" onpause={remember}></video>
	{#if error}
		<div class="error-box" role="alert">
			<p>{error}</p>
			{#if externalName}
				<button onclick={openExternal}>{app.t('player.openIn', { app: externalName })}</button>
			{:else}
				<p class="faint small">{app.t('player.installExternal')}</p>
			{/if}
		</div>
	{/if}
</div>

<style>
	.player {
		display: flex;
		flex-direction: column;
		height: 100%;
		background: #000;
		position: relative;
	}
	.toolbar {
		height: var(--toolbar);
		display: flex;
		align-items: center;
		gap: 10px;
		padding: 0 10px;
		background: var(--bg-2);
		border-bottom: 1px solid var(--line);
		flex: none;
	}
	.title {
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.live {
		background: #c62828;
		color: #fff;
	}
	video {
		flex: 1;
		width: 100%;
		min-height: 0;
		background: #000;
	}
	.error-box {
		position: absolute;
		inset: auto 0 40% 0;
		margin: auto;
		max-width: 520px;
		background: var(--bg-2);
		border: 1px solid var(--line);
		border-radius: 12px;
		padding: 16px 20px;
		text-align: center;
	}
	.small {
		font-size: 12px;
	}
</style>
