import { describe, expect, it } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

// formats.js is a plain script (it is injected into service pages): load it as one.
new Function(readFileSync(resolve(__dirname, '../src-tauri/scripts/formats.js'), 'utf8'))();
type Rules = {
	active: boolean;
	typeBlocked: (type: string) => boolean;
	decodingBlocked: (config: unknown) => boolean;
	mediaQueryBlocked: (query: string) => boolean;
	screenCap: (w: number, h: number) => { width: number; height: number } | null;
};
const make = (rules: unknown): Rules => (globalThis as unknown as { __qwFormatRules: (r: unknown) => Rules }).__qwFormatRules(rules);

const H264 = 'video/mp4; codecs="avc1.640028"';
const HEVC_SDR = 'video/mp4; codecs="hvc1.1.6.L120.90"';
const HEVC_HDR = 'video/mp4; codecs="hvc1.2.4.L153.B0"';
const DV = 'video/mp4; codecs="dvh1.05.06"';
const AV1_PQ = 'video/mp4; codecs="av01.0.12M.10.0.110.09.16.09.0"';
const AV1_SDR = 'video/mp4; codecs="av01.0.08M.08"';
const AAC = 'audio/mp4; codecs="mp4a.40.2"';
const DD = 'audio/mp4; codecs="ac-3"';
const DDP = 'audio/mp4; codecs="ec-3"';
const AC4 = 'audio/mp4; codecs="ac-4.02.01.01"';

describe('format rules', () => {
	it('change nothing on auto', () => {
		const r = make({});
		expect(r.active).toBe(false);
		for (const t of [H264, HEVC_HDR, DV, AV1_PQ, DDP, AC4]) expect(r.typeBlocked(t)).toBe(false);
	});

	it('SDR keeps SDR codecs only', () => {
		const r = make({ video: { range: 'sdr' } });
		expect(r.typeBlocked(H264)).toBe(false);
		expect(r.typeBlocked(HEVC_SDR)).toBe(false);
		expect(r.typeBlocked(AV1_SDR)).toBe(false);
		expect(r.typeBlocked(HEVC_HDR)).toBe(true);
		expect(r.typeBlocked(DV)).toBe(true);
		expect(r.typeBlocked(AV1_PQ)).toBe(true);
		expect(r.typeBlocked('video/webm; codecs="vp09.02.10.10.01.09.16.09.01"')).toBe(true);
		expect(r.typeBlocked('video/webm; codecs="vp09.00.10.08.01.01.01.01.00"')).toBe(false);
		expect(r.decodingBlocked({ video: { contentType: HEVC_SDR, transferFunction: 'pq', width: 3840, height: 2160 } })).toBe(true);
		expect(r.mediaQueryBlocked('(dynamic-range: high)')).toBe(true);
	});

	it('HDR10 keeps HDR10 but not Dolby Vision or HDR10+', () => {
		const r = make({ video: { range: 'hdr10' } });
		expect(r.typeBlocked(HEVC_HDR)).toBe(false);
		expect(r.typeBlocked(AV1_PQ)).toBe(false);
		expect(r.typeBlocked(DV)).toBe(true);
		const hdr = { contentType: HEVC_HDR, transferFunction: 'pq', colorGamut: 'rec2020' };
		expect(r.decodingBlocked({ video: { ...hdr, hdrMetadataType: 'smpteSt2086' } })).toBe(false);
		expect(r.decodingBlocked({ video: { ...hdr, hdrMetadataType: 'smpteSt2094-40' } })).toBe(true);
		expect(r.mediaQueryBlocked('(dynamic-range: high)')).toBe(false);
		const plus = make({ video: { range: 'hdr10plus' } });
		expect(plus.decodingBlocked({ video: { ...hdr, hdrMetadataType: 'smpteSt2094-40' } })).toBe(false);
		expect(plus.typeBlocked(DV)).toBe(true);
		expect(make({ video: { range: 'dolbyvision' } }).typeBlocked(DV)).toBe(false);
	});

	it('limits the picture size', () => {
		const r = make({ video: { maxHeight: 1080 } });
		expect(r.decodingBlocked({ video: { contentType: H264, width: 3840, height: 2160 } })).toBe(true);
		expect(r.decodingBlocked({ video: { contentType: H264, width: 1920, height: 1080 } })).toBe(false);
		expect(r.typeBlocked('video/mp4; codecs="avc1.640028"; width=3840; height=2160')).toBe(true);
		expect(r.screenCap(3840, 2160)).toEqual({ width: 1920, height: 1080 });
		expect(r.screenCap(1920, 1080)).toBeNull();
	});

	it('keeps only the chosen codecs', () => {
		const r = make({ video: { codecs: ['avc', 'hevc'] } });
		expect(r.typeBlocked(H264)).toBe(false);
		expect(r.typeBlocked(HEVC_HDR)).toBe(false);
		expect(r.typeBlocked(AV1_SDR)).toBe(true);
		expect(r.typeBlocked('video/webm; codecs="vp09.00.10.08"')).toBe(true);
		// Audio types are never blocked by video codec choices.
		expect(r.typeBlocked(AAC)).toBe(false);
	});

	it('stereo blocks every multichannel format', () => {
		const r = make({ audio: { format: 'stereo' } });
		expect(r.typeBlocked(AAC)).toBe(false);
		for (const t of [DD, DDP, AC4]) expect(r.typeBlocked(t)).toBe(true);
		expect(r.decodingBlocked({ audio: { contentType: AAC, channels: '6' } })).toBe(true);
		expect(r.decodingBlocked({ audio: { contentType: AAC, channels: '2' } })).toBe(false);
	});

	it('5.1 keeps Dolby Digital (Plus) but not Atmos or 7.1', () => {
		const r = make({ audio: { format: '5.1' } });
		expect(r.typeBlocked(DD)).toBe(false);
		expect(r.typeBlocked(DDP)).toBe(false);
		expect(r.typeBlocked(AC4)).toBe(true);
		expect(r.decodingBlocked({ audio: { contentType: DDP, channels: '6' } })).toBe(false);
		expect(r.decodingBlocked({ audio: { contentType: DDP, channels: '8' } })).toBe(true);
		expect(r.decodingBlocked({ audio: { contentType: DDP, channels: '16/JOC' } })).toBe(true);
		expect(r.decodingBlocked({ audio: { contentType: DDP, channels: '6', spatialRendering: true } })).toBe(true);
	});

	it('7.1 allows 8 channels, Atmos allows everything', () => {
		expect(make({ audio: { format: '7.1' } }).decodingBlocked({ audio: { contentType: DDP, channels: '8' } })).toBe(false);
		expect(make({ audio: { format: '7.1' } }).decodingBlocked({ audio: { contentType: DDP, channels: '16/JOC' } })).toBe(true);
		const atmos = make({ audio: { format: 'atmos' } });
		expect(atmos.decodingBlocked({ audio: { contentType: DDP, channels: '16/JOC', spatialRendering: true } })).toBe(false);
		expect(atmos.typeBlocked(AC4)).toBe(false);
	});
});
