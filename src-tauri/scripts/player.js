/*
 * Quickwatch player bridge. Injected at document start in every frame of a
 * streaming service page.
 *
 * - Optionally hides HDR / Dolby Vision and multichannel audio from the page,
 *   so the service sends a stream whose signal never changes mid-playback
 *   (projectors and AV receivers re-sync on HDR or audio format changes).
 * - Tracks the main <video> (position, duration, title) so the app can offer
 *   "resume" for any service.
 * - Exposes window.__QW for the app to poll. Nothing here can call the app:
 *   the app reads __QW.poll() itself, so pages get no access to it.
 *
 * The app replaces the configuration marker below with a JSON object:
 *   { providerId, hosts: [...], sdrOnly, stereoOnly }
 */
(() => {
	const CFG = /*QW_CONFIG*/ null;
	if (globalThis.__QW_INSTALLED) {
		return;
	}
	Object.defineProperty(globalThis, '__QW_INSTALLED', { value: true });

	const isTop = (() => {
		try {
			return window.top === window;
		} catch (_) {
			return false;
		}
	})();
	const hostMatches = (host) =>
		CFG.hosts.some((allowed) => host === allowed || host.endsWith('.' + allowed));

	// ---------------------------------------------------------------------
	// 1. Capability filters (SDR only / stereo only)
	// ---------------------------------------------------------------------

	const codecsOf = (type) => {
		const match = /codecs\s*=\s*"?([^";]+)"?/i.exec(String(type || ''));
		return match ? match[1].split(',').map((codec) => codec.trim().toLowerCase()) : [];
	};

	// Dolby Vision, HEVC Main10, and AV1/VP9 strings that declare PQ or HLG.
	const isHdrCodec = (codec) => {
		if (/^(dvh1|dvhe|dav1|dva1|dvav)\b/.test(codec)) {
			return true;
		}
		if (/^(hev1|hvc1)\.2\./.test(codec)) {
			return true;
		}
		const parts = codec.split('.');
		if ((parts[0] === 'av01' || parts[0] === 'vp09') && parts.length >= 7) {
			return parts[6] === '16' || parts[6] === '18';
		}
		return false;
	};

	const isMultichannelCodec = (codec) =>
		/^(ec-3|ac-3|ac-4|eac3|ac3|mhm1|mha1|dtsc|dtse|dtsh|dtsl|dtsx|opus\..*\.6)/.test(codec);

	const blockedType = (type) => {
		const codecs = codecsOf(type);
		return codecs.some(
			(codec) => (CFG.sdrOnly && isHdrCodec(codec)) || (CFG.stereoOnly && isMultichannelCodec(codec))
		);
	};

	const unsupported = () => ({ supported: false, smooth: false, powerEfficient: false });

	const wrapIsTypeSupported = (Source) => {
		if (!Source || typeof Source.isTypeSupported !== 'function') {
			return;
		}
		const original = Source.isTypeSupported.bind(Source);
		Source.isTypeSupported = (type) => (blockedType(type) ? false : original(type));
	};

	if (CFG.sdrOnly || CFG.stereoOnly) {
		wrapIsTypeSupported(globalThis.MediaSource);
		wrapIsTypeSupported(globalThis.ManagedMediaSource);
		wrapIsTypeSupported(globalThis.WebKitMediaSource);

		const canPlayType = HTMLMediaElement.prototype.canPlayType;
		HTMLMediaElement.prototype.canPlayType = function (type) {
			return blockedType(type) ? '' : canPlayType.call(this, type);
		};

		const capabilities = navigator.mediaCapabilities;
		if (capabilities && typeof capabilities.decodingInfo === 'function') {
			const decodingInfo = capabilities.decodingInfo.bind(capabilities);
			capabilities.decodingInfo = (config) => {
				const video = config && config.video;
				const audio = config && config.audio;
				if (CFG.sdrOnly && video) {
					const hdr =
						['pq', 'hlg'].includes(String(video.transferFunction || '').toLowerCase()) ||
						String(video.colorGamut || '').toLowerCase() === 'rec2020' ||
						Boolean(video.hdrMetadataType) ||
						blockedType(video.contentType);
					if (hdr) {
						return Promise.resolve(unsupported());
					}
				}
				if (CFG.stereoOnly && audio) {
					const channels = parseFloat(audio.channels);
					if ((Number.isFinite(channels) && channels > 2) || blockedType(audio.contentType)) {
						return Promise.resolve(unsupported());
					}
				}
				return decodingInfo(config);
			};
		}

		if (CFG.sdrOnly && typeof window.matchMedia === 'function') {
			const matchMedia = window.matchMedia.bind(window);
			window.matchMedia = (query) =>
				/(video-)?dynamic-range\s*:\s*high|color-gamut\s*:\s*rec2020/i.test(String(query))
					? matchMedia('not all')
					: matchMedia(query);
		}

		if (typeof navigator.requestMediaKeySystemAccess === 'function') {
			const request = navigator.requestMediaKeySystemAccess.bind(navigator);
			const keep = (capability) => !blockedType(capability && capability.contentType);
			navigator.requestMediaKeySystemAccess = (keySystem, configs) => {
				const filtered = (Array.isArray(configs) ? configs : [])
					.map((config) => {
						const copy = { ...config };
						let emptied = false;
						if (Array.isArray(config.videoCapabilities) && config.videoCapabilities.length) {
							copy.videoCapabilities = config.videoCapabilities.filter(keep);
							emptied ||= copy.videoCapabilities.length === 0;
						}
						if (Array.isArray(config.audioCapabilities) && config.audioCapabilities.length) {
							copy.audioCapabilities = config.audioCapabilities.filter(keep);
							emptied ||= copy.audioCapabilities.length === 0;
						}
						return emptied ? null : copy;
					})
					.filter(Boolean);
				if (Array.isArray(configs) && configs.length && !filtered.length) {
					return Promise.reject(
						new DOMException('Unsupported configuration', 'NotSupportedError')
					);
				}
				return request(keySystem, filtered);
			};
		}
	}

	// ---------------------------------------------------------------------
	// 1b. Keep playing in the background
	//
	// Players (and ad players especially) pause when the page becomes hidden
	// or loses focus, e.g. when you switch to another app. Quickwatch hides
	// and pauses a service itself when you leave it, so the page can always
	// be told it is visible.
	// ---------------------------------------------------------------------

	if (CFG.keepPlaying) {
		const defineGetter = (target, name, value) => {
			try {
				Object.defineProperty(target, name, { configurable: true, get: () => value });
			} catch (_) {}
		};
		defineGetter(Document.prototype, 'hidden', false);
		defineGetter(Document.prototype, 'webkitHidden', false);
		defineGetter(Document.prototype, 'visibilityState', 'visible');
		defineGetter(Document.prototype, 'webkitVisibilityState', 'visible');
		try {
			Document.prototype.hasFocus = () => true;
		} catch (_) {}
		const swallow = (event) => {
			if (event.target === document || event.target === window) {
				event.stopImmediatePropagation();
			}
		};
		for (const type of ['visibilitychange', 'webkitvisibilitychange', 'blur', 'pagehide', 'freeze']) {
			window.addEventListener(type, swallow, true);
			document.addEventListener(type, swallow, true);
		}
		// Players that check focus with an IntersectionObserver-free timer still
		// read document.hidden, which is now always false.
	}

	// ---------------------------------------------------------------------
	// 2. Video tracking
	// ---------------------------------------------------------------------

	const videos = new Set();
	const shadowRoots = [];

	const attachShadow = Element.prototype.attachShadow;
	if (typeof attachShadow === 'function') {
		Element.prototype.attachShadow = function (...args) {
			const root = attachShadow.apply(this, args);
			if (shadowRoots.length < 500) {
				shadowRoots.push(new WeakRef(root));
			}
			return root;
		};
	}

	const remember = (element) => {
		if (element instanceof HTMLVideoElement) {
			videos.add(new WeakRef(element));
		}
	};

	const play = HTMLMediaElement.prototype.play;
	HTMLMediaElement.prototype.play = function (...args) {
		remember(this);
		return play.apply(this, args);
	};
	document.addEventListener('playing', (event) => remember(event.target), true);

	// Recent media events (DRM, errors, buffering), for the playback check and debug logs.
	const mediaLog = [];
	const note = (text) => {
		mediaLog.push(Math.round(performance.now() / 100) / 10 + 's ' + text);
		if (mediaLog.length > 30) mediaLog.shift();
	};
	for (const type of ['encrypted', 'webkitneedkey', 'waiting', 'stalled', 'emptied', 'loadedmetadata', 'canplay', 'playing', 'pause', 'error', 'abort']) {
		document.addEventListener(
			type,
			(event) => {
				const target = event.target;
				if (!(target instanceof HTMLMediaElement)) return;
				let extra = '';
				if (type === 'error' && target.error) extra = ' code=' + target.error.code + ' ' + String(target.error.message || '').slice(0, 120);
				if (type === 'encrypted') extra = ' ' + (event.initDataType || '');
				note(type + extra + ' rs=' + target.readyState);
			},
			true
		);
	}
	document.addEventListener('visibilitychange', () => note('visibility ' + document.visibilityState), true);
	if (globalThis.MediaKeySession && MediaKeySession.prototype.generateRequest) {
		const generate = MediaKeySession.prototype.generateRequest;
		MediaKeySession.prototype.generateRequest = function (...args) {
			note('generateRequest ' + args[0]);
			this.addEventListener('keystatuseschange', () => {
				const statuses = [];
				try {
					this.keyStatuses.forEach((status) => statuses.push(status));
				} catch (_) {}
				note('keystatuses ' + statuses.join(','));
			});
			return generate.apply(this, args).catch((error) => {
				note('generateRequest failed ' + String(error && error.message).slice(0, 120));
				throw error;
			});
		};
	}
	if (navigator.requestMediaKeySystemAccess) {
		const request = navigator.requestMediaKeySystemAccess.bind(navigator);
		navigator.requestMediaKeySystemAccess = (keySystem, configs) =>
			request(keySystem, configs).then(
				(access) => {
					note('keySystem ok ' + keySystem);
					return access;
				},
				(error) => {
					note('keySystem refused ' + keySystem);
					throw error;
				}
			);
	}
	document.addEventListener('loadedmetadata', (event) => remember(event.target), true);

	const scan = () => {
		document.querySelectorAll('video').forEach(remember);
		for (const ref of shadowRoots) {
			const root = ref.deref();
			root?.querySelectorAll?.('video').forEach(remember);
		}
	};

	const liveVideos = () => {
		const out = [];
		for (const ref of videos) {
			const video = ref.deref();
			if (!video || !video.isConnected) {
				videos.delete(ref);
			} else if (!out.includes(video)) {
				out.push(video);
			}
		}
		return out;
	};

	const area = (video) => {
		const rect = video.getBoundingClientRect();
		return Math.max(0, rect.width) * Math.max(0, rect.height);
	};

	const mainVideo = () => {
		scan();
		const candidates = liveVideos().filter((video) => video.readyState > 0 && area(video) > 2000);
		candidates.sort(
			(a, b) =>
				Number(!b.paused) - Number(!a.paused) ||
				(Number.isFinite(b.duration) ? b.duration : 1e9) -
					(Number.isFinite(a.duration) ? a.duration : 1e9) ||
				area(b) - area(a)
		);
		return candidates[0] || null;
	};

	const describe = (video) => {
		if (!video) {
			return null;
		}
		const live = video.duration === Infinity;
		return {
			t: Math.round(video.currentTime * 10) / 10,
			d: Number.isFinite(video.duration) ? Math.round(video.duration) : null,
			paused: video.paused,
			ended: video.ended,
			live,
			w: video.videoWidth,
			h: video.videoHeight,
			// Frames decoded/shown and dropped: tells "decoded but not shown" from "not decoded".
			frames: (() => {
				try {
					const q = video.getVideoPlaybackQuality?.();
					return q ? { total: q.totalVideoFrames, dropped: q.droppedVideoFrames } : null;
				} catch (_) {
					return null;
				}
			})(),
			drm: video.mediaKeys ? video.mediaKeys.keySystem || 'eme' : video.webkitKeys ? 'com.apple.fps (legacy)' : null
		};
	};

	const clip = (value, max = 300) =>
		typeof value === 'string' ? value.replace(/\s+/g, ' ').trim().slice(0, max) : null;

	const mediaMetadata = () => {
		const metadata = navigator.mediaSession && navigator.mediaSession.metadata;
		if (!metadata) {
			return null;
		}
		let artwork = null;
		let best = 0;
		for (const item of metadata.artwork || []) {
			const size = parseInt(String(item.sizes || '0').split('x')[0], 10) || 1;
			if (size >= best && /^https:/.test(item.src || '')) {
				best = size;
				artwork = item.src;
			}
		}
		return {
			title: clip(metadata.title),
			artist: clip(metadata.artist),
			album: clip(metadata.album),
			artwork
		};
	};

	const metaContent = (selector) => clip(document.querySelector(selector)?.getAttribute('content'), 1000);

	// Small per-service hints for the episode/series line. Generic sources
	// (Media Session, Open Graph, document title) cover the rest.
	const serviceHints = () => {
		try {
			switch (CFG.providerId) {
				case 'netflix': {
					const box = document.querySelector('[data-uia="video-title"]');
					if (!box) return null;
					const series = clip(box.querySelector('h4')?.textContent);
					const spans = [...box.querySelectorAll('span')].map((span) => clip(span.textContent));
					return series
						? { series, episodeLabel: spans[0] || null, episodeTitle: spans[1] || null }
						: { title: clip(box.textContent) };
				}
				case 'primevideo': {
					const title = clip(document.querySelector('.atvwebplayersdk-title-text')?.textContent);
					const sub = clip(document.querySelector('.atvwebplayersdk-subtitle-text')?.textContent);
					return title ? { series: sub ? title : null, title: sub ? null : title, episodeLabel: sub } : null;
				}
				case 'disneyplus': {
					const title = clip(document.querySelector('[data-testid="title-field"], .title-field')?.textContent);
					const sub = clip(document.querySelector('[data-testid="subtitle-field"], .subtitle-field')?.textContent);
					return title ? { series: sub ? title : null, title: sub ? null : title, episodeLabel: sub } : null;
				}
				default:
					return null;
			}
		} catch (_) {
			return null;
		}
	};

	const fullscreen = () => Boolean(document.fullscreenElement || document.webkitFullscreenElement);

	// ---------------------------------------------------------------------
	// 3. Frames report to the top document; the top document answers polls
	// ---------------------------------------------------------------------

	if (!isTop) {
		setInterval(() => {
			const video = mainVideo();
			if (!video) {
				return;
			}
			try {
				window.top.postMessage(
					{ __qw: 'frame', video: describe(video), media: mediaMetadata(), fullscreen: fullscreen() },
					'*'
				);
			} catch (_) {}
		}, 2000);
		return;
	}

	let frameReport = null;
	window.addEventListener('message', (event) => {
		const data = event.data;
		if (!data || data.__qw !== 'frame') {
			return;
		}
		try {
			if (!hostMatches(new URL(event.origin).hostname)) {
				return;
			}
		} catch (_) {
			return;
		}
		frameReport = { at: Date.now(), video: data.video, media: data.media, fullscreen: Boolean(data.fullscreen) };
	});

	const outbox = [];
	const push = (item) => {
		outbox.push(item);
		if (outbox.length > 50) {
			outbox.shift();
		}
	};

	// Continue Watching readers (from Wianu) post their results here.
	const handlers = new Proxy(
		{},
		{
			get: (_, name) => ({
				postMessage: (payload) => {
					if (typeof payload === 'string' && payload.length < 400000) {
						push({ type: 'cw', handler: String(name), payload });
					}
				}
			})
		}
	);
	Object.defineProperty(globalThis, '__qwHandlers', { value: handlers });

	let probeState = null;
	let endedReported = null;
	document.addEventListener(
		'ended',
		(event) => {
			const video = event.target;
			if (video instanceof HTMLVideoElement && Number.isFinite(video.duration) && video.duration > 120) {
				if (endedReported !== location.href) {
					endedReported = location.href;
					push({ type: 'ended', url: location.href });
				}
			}
		},
		true
	);

	const api = {
		poll() {
			const video = mainVideo();
			const fromFrame = !video && frameReport && Date.now() - frameReport.at < 6000 ? frameReport : null;
			const snapshot = {
				v: 1,
				url: location.href,
				title: clip(document.title),
				video: video ? describe(video) : fromFrame ? fromFrame.video : null,
				media: (video ? mediaMetadata() : fromFrame?.media) || mediaMetadata(),
				og: {
					title: metaContent('meta[property="og:title"]'),
					image: metaContent('meta[property="og:image"]')
				},
				hints: serviceHints(),
				fullscreen: fullscreen() || Boolean(fromFrame?.fullscreen),
				events: outbox.splice(0, outbox.length),
				mediaLog: mediaLog.slice(-12),
				hosts: (() => {
					const counts = {};
					try {
						for (const entry of performance.getEntriesByType('resource')) {
							const host = new URL(entry.name).hostname;
							counts[host] = (counts[host] || 0) + 1;
						}
					} catch (_) {}
					return Object.entries(counts)
						.sort((a, b) => b[1] - a[1])
						.slice(0, 60)
						.map(([host, n]) => host + ':' + n);
				})(),
				visibility: document.visibilityState
			};
			return JSON.stringify(snapshot);
		},
		fs() {
			return fullscreen();
		},
		seek(seconds) {
			const video = mainVideo();
			if (!video || !Number.isFinite(seconds) || seconds < 0) {
				return false;
			}
			if (Number.isFinite(video.duration) && seconds > video.duration - 5) {
				return false;
			}
			if (Math.abs(video.currentTime - seconds) < 10) {
				return true;
			}
			video.currentTime = seconds;
			return true;
		},
		pauseAll() {
			scan();
			for (const video of liveVideos()) {
				try {
					video.pause();
				} catch (_) {}
			}
		},
		/** What the page can play: DRM systems, HDR, codecs (as filtered above). */
		probe() {
			if (probeState && probeState.running) return true;
			probeState = { running: true, result: null };
			const video = (contentType) => [{ contentType, robustness: '' }];
			const tryKey = async (keySystem, initDataTypes, contentType) => {
				if (typeof navigator.requestMediaKeySystemAccess !== 'function') return false;
				try {
					await navigator.requestMediaKeySystemAccess(keySystem, [
						{ initDataTypes, videoCapabilities: video(contentType), audioCapabilities: [{ contentType: 'audio/mp4; codecs="mp4a.40.2"' }] }
					]);
					return true;
				} catch (_) {
					return false;
				}
			};
			const avc = 'video/mp4; codecs="avc1.640028"';
			const mse = globalThis.MediaSource || globalThis.ManagedMediaSource;
			const can = (type) => {
				try {
					return Boolean(mse && mse.isTypeSupported(type));
				} catch (_) {
					return false;
				}
			};
			(async () => {
				const drm = {
					fairplay: (await tryKey('com.apple.fps', ['sinf', 'skd'], avc)) ||
						Boolean(globalThis.WebKitMediaKeys?.isTypeSupported?.('com.apple.fps.1_0', 'video/mp4')),
					playreadyHardware: await tryKey('com.microsoft.playready.recommendation.3000', ['cenc'], avc),
					playready: (await tryKey('com.microsoft.playready.recommendation', ['cenc'], avc)) || (await tryKey('com.microsoft.playready', ['cenc'], avc)),
					widevine: await tryKey('com.widevine.alpha', ['cenc'], avc)
				};
				probeState.result = JSON.stringify({
					drm,
					hdrScreen: window.matchMedia('(dynamic-range: high)').matches,
					codecs: {
						h264: can(avc),
						hevc: can('video/mp4; codecs="hvc1.1.6.L120.90"'),
						hevcMain10: can('video/mp4; codecs="hvc1.2.4.L153.B0"'),
						dolbyVision: can('video/mp4; codecs="dvh1.05.06"'),
						av1: can('video/mp4; codecs="av01.0.08M.08"'),
						aac: can('audio/mp4; codecs="mp4a.40.2"'),
						eac3: can('audio/mp4; codecs="ec-3"')
					},
					filters: { sdrOnly: CFG.sdrOnly, stereoOnly: CFG.stereoOnly },
					userAgent: navigator.userAgent
				});
				probeState.running = false;
			})();
			return true;
		},
		probeResult() {
			return probeState && probeState.result ? probeState.result : null;
		},
		exitFullscreen() {
			if (fullscreen()) {
				(document.exitFullscreen || document.webkitExitFullscreen)?.call(document);
			}
		}
	};
	Object.defineProperty(globalThis, '__QW', { value: Object.freeze(api) });
})();
