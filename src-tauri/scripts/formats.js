/*
 * Quickwatch format rules: which video and audio formats a service page is
 * told the device supports. Services pick their stream from what the page
 * reports, so this is how a format is chosen "once and for all".
 *
 * Loaded before player.js in every service frame, and by the tests.
 *
 * rules = {
 *   video: {
 *     maxHeight: 0 | 480 | 720 | 1080 | 1440 | 2160,   // 0 = no limit
 *     range: 'auto' | 'sdr' | 'hdr10' | 'hdr10plus' | 'dolbyvision',
 *     codecs: ['avc', 'hevc', 'av1', 'vp9']            // allowed; empty = all
 *   },
 *   audio: { format: 'auto' | 'stereo' | '5.1' | '7.1' | 'atmos' }
 * }
 *
 * Nothing here can add a format the device cannot decode: it only stops the
 * page from choosing formats outside the rules.
 */
globalThis.__qwFormatRules = (rules) => {
	const video = Object.assign({ maxHeight: 0, range: 'auto', codecs: [] }, rules && rules.video);
	const audio = Object.assign({ format: 'auto' }, rules && rules.audio);
	const allowedCodecs = new Set(Array.isArray(video.codecs) && video.codecs.length ? video.codecs : ['avc', 'hevc', 'av1', 'vp9']);

	const codecsOf = (type) => {
		const match = /codecs\s*=\s*"?([^";]+)"?/i.exec(String(type || ''));
		return match ? match[1].split(',').map((codec) => codec.trim().toLowerCase()) : [];
	};
	const paramOf = (type, name) => {
		const match = new RegExp('[;\\s]' + name + '\\s*=\\s*"?([^";\\s]+)', 'i').exec(String(type || ''));
		return match ? match[1] : null;
	};

	const family = (codec) => {
		if (/^(avc1|avc3)\b/.test(codec)) return 'avc';
		if (/^(hev1|hvc1|dvh1|dvhe)\b/.test(codec)) return 'hevc';
		if (/^(av01|dav1)\b/.test(codec)) return 'av1';
		if (/^(vp09|vp9|vp8|vp08)\b/.test(codec)) return 'vp9';
		if (/^(dvav|dva1)\b/.test(codec)) return 'avc';
		return null;
	};
	const isDolbyVision = (codec) => /^(dvh1|dvhe|dav1|dva1|dvav)\b/.test(codec);
	// HEVC Main10, and AV1 / VP9 strings that declare PQ (16) or HLG (18).
	const isHdr = (codec) => {
		if (isDolbyVision(codec) || /^(hev1|hvc1)\.2\./.test(codec)) return true;
		// Transfer characteristics: 8th field for AV1 (av01.P.LLT.DD.M.CCC.cp.tc...),
		// 7th for VP9 (vp09.PP.LL.DD.CC.cp.tc...); 16 = PQ, 18 = HLG.
		const parts = codec.split('.');
		const transfer = parts[0] === 'av01' ? parts[7] : parts[0] === 'vp09' ? parts[6] : undefined;
		return transfer === '16' || transfer === '18';
	};

	const audioCodec = (codec) => {
		if (/^(mp4a|opus|flac|vorbis|mp3|alac)\b/.test(codec)) return 'stereoCapable';
		if (/^(ac-3|ac3)\b/.test(codec)) return 'ac3';
		if (/^(ec-3|eac3)\b/.test(codec)) return 'eac3';
		if (/^(ac-4)\b/.test(codec)) return 'ac4';
		if (/^(mhm1|mha1)\b/.test(codec)) return 'mpegh';
		if (/^(dtsx)\b/.test(codec)) return 'dtsx';
		if (/^(dtsc|dtse|dtsh|dtsl)\b/.test(codec)) return 'dts';
		return null;
	};
	const maxChannels = { auto: Infinity, stereo: 2, '5.1': 6, '7.1': 8, atmos: Infinity }[audio.format] ?? Infinity;
	const spatialAllowed = audio.format === 'auto' || audio.format === 'atmos';

	const audioCodecBlocked = (codec) => {
		const kind = audioCodec(codec);
		if (!kind || audio.format === 'auto' || audio.format === 'atmos') return false;
		if (audio.format === 'stereo') return kind !== 'stereoCapable';
		// 5.1 / 7.1: Dolby Digital (Plus) and DTS stay; object formats go.
		return kind === 'ac4' || kind === 'mpegh' || kind === 'dtsx';
	};

	const videoCodecBlocked = (codec) => {
		const kind = family(codec);
		if (!kind) return false;
		if (!allowedCodecs.has(kind)) return true;
		switch (video.range) {
			case 'sdr':
				return isHdr(codec);
			case 'hdr10':
			case 'hdr10plus':
				return isDolbyVision(codec);
			default:
				return false;
		}
	};

	// "16/JOC" (Atmos in Dolby Digital Plus), "6", "8"...
	const channelsBlocked = (value) => {
		if (value == null || value === '') return false;
		const text = String(value);
		if (/joc|atmos/i.test(text) && !spatialAllowed) return true;
		const n = parseFloat(text);
		return Number.isFinite(n) && n > maxChannels;
	};

	const heightBlocked = (height) => {
		const h = parseInt(height, 10);
		return video.maxHeight > 0 && Number.isFinite(h) && h > video.maxHeight;
	};

	/** MediaSource.isTypeSupported / canPlayType / EME content types. */
	const typeBlocked = (type) => {
		const codecs = codecsOf(type);
		if (codecs.some((codec) => videoCodecBlocked(codec) || audioCodecBlocked(codec))) return true;
		if (heightBlocked(paramOf(type, 'height'))) return true;
		if (channelsBlocked(paramOf(type, 'channels'))) return true;
		const eotf = paramOf(type, 'eotf');
		if (video.range === 'sdr' && eotf && /smpte2084|pq|hlg|arib/i.test(eotf)) return true;
		return false;
	};

	/** MediaCapabilities.decodingInfo configuration. */
	const decodingBlocked = (config) => {
		const v = config && config.video;
		const a = config && config.audio;
		if (v) {
			if (typeBlocked(v.contentType)) return true;
			if (heightBlocked(v.height)) return true;
			const transfer = String(v.transferFunction || '').toLowerCase();
			const gamut = String(v.colorGamut || '').toLowerCase();
			const metadata = String(v.hdrMetadataType || '');
			if (video.range === 'sdr' && (transfer === 'pq' || transfer === 'hlg' || gamut === 'rec2020' || metadata)) return true;
			// HDR10 is static metadata only; HDR10+ adds SMPTE ST 2094-40.
			if (video.range === 'hdr10' && /2094/.test(metadata)) return true;
			if (video.range === 'hdr10plus' && /2094-10/.test(metadata)) return true;
		}
		if (a) {
			if (typeBlocked(a.contentType)) return true;
			if (channelsBlocked(a.channels)) return true;
			if (a.spatialRendering === true && !spatialAllowed) return true;
		}
		return false;
	};

	/** CSS media queries that reveal HDR support. */
	const mediaQueryBlocked = (query) =>
		video.range === 'sdr' && /(video-)?dynamic-range\s*:\s*high|color-gamut\s*:\s*rec2020/i.test(String(query));

	/** Screen size to report, so services do not pick a larger picture. */
	const screenCap = (width, height) => {
		if (!(video.maxHeight > 0) || height <= video.maxHeight) return null;
		return { width: Math.round((video.maxHeight * 16) / 9), height: video.maxHeight };
	};

	const active =
		video.maxHeight > 0 ||
		video.range !== 'auto' ||
		allowedCodecs.size < 4 ||
		audio.format !== 'auto';

	return { active, typeBlocked, decodingBlocked, mediaQueryBlocked, screenCap, maxChannels, video, audio };
};
