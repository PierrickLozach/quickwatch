// Title helpers: cleaning page titles, recognising episodes, comparing names.

const PROVIDER_SUFFIXES = [
	/\s*[|\-–—:]\s*(netflix|canal\+|mycanal|canalplus|prime video|amazon\.\w+|disney\+|apple tv\+?|hbo max|max|paramount\+|france\.tv|france tv|arte|tf1\+?|m6\+?|6play|youtube|crunchyroll|molotov|ocs)\s*$/i,
	/^\s*(regarder|watch|ver|guarda|assistir|kijk)\s+/i,
	/\s*[|\-–—]\s*(regarder|streaming|en streaming|watch online).*$/i,
	/\s+(en replay|en streaming|en direct|en vod|en intégralité)\s*$/i
];

/** Remove service names and "Watch ..." wrappers from a page or player title. */
export function cleanTitle(raw: string | null | undefined): string {
	if (!raw) return '';
	let title = raw.replace(/\s+/g, ' ').trim();
	for (let i = 0; i < 3; i++) {
		const before = title;
		for (const pattern of PROVIDER_SUFFIXES) {
			title = title.replace(pattern, '').trim();
		}
		if (title === before) break;
	}
	return title;
}

/** Lowercase, no accents, no punctuation: for comparing titles. */
export function normalizeTitle(value: string): string {
	return value
		.normalize('NFKD')
		.replace(/[\u0300-\u036f]/g, '')
		.toLowerCase()
		.replace(/&/g, ' and ')
		.replace(/['’`]/g, '')
		.replace(/[^a-z0-9]+/g, ' ')
		.replace(/^(the|le|la|les|l|el|il|lo|der|die|das|de|het|o|a) /, '')
		.trim();
}

export function slug(value: string): string {
	return normalizeTitle(value).replace(/ /g, '-').slice(0, 80) || 'untitled';
}

export interface EpisodeInfo {
	season: number | null;
	episode: number;
	label: string;
	/** Where the marker is in the text, to split "Series S1:E3 Title". */
	index?: number;
	length?: number;
}

const EPISODE_PATTERNS: Array<[RegExp, (m: RegExpMatchArray) => EpisodeInfo]> = [
	[/\bS\s*(\d{1,2})\s*[:.\- ]?\s*[EÉ]\s*(\d{1,3})\b/i, (m) => ep(+m[1], +m[2])],
	[/\b(?:saison|season|staffel|temporada|stagione|seizoen)\s*(\d{1,2})\D{1,20}?(?:[ée]pisode|episode|folge|episodio|episódio|aflevering|ep\.?|e)\s*(\d{1,3})\b/i, (m) => ep(+m[1], +m[2])],
	[/\b(\d{1,2})x(\d{1,3})\b/, (m) => ep(+m[1], +m[2])],
	[/\b(?:[ée]pisode|episode|folge|episodio|episódio|aflevering|ép\.?|ep\.?)\s*(\d{1,3})\b/i, (m) => ({ season: null, episode: +m[1], label: `E${+m[1]}` })]
];

function ep(season: number, episode: number): EpisodeInfo {
	return { season, episode, label: `S${season}:E${episode}` };
}

export function parseEpisode(text: string | null | undefined): EpisodeInfo | null {
	if (!text) return null;
	for (const [pattern, build] of EPISODE_PATTERNS) {
		const match = text.match(pattern);
		if (match) return { ...build(match), index: match.index ?? 0, length: match[0].length };
	}
	return null;
}

/** Similarity between two titles, 0..1 (token overlap with a bonus for exact). */
export function titleSimilarity(a: string, b: string): number {
	const na = normalizeTitle(a);
	const nb = normalizeTitle(b);
	if (!na || !nb) return 0;
	if (na === nb) return 1;
	const ta = new Set(na.split(' '));
	const tb = new Set(nb.split(' '));
	let common = 0;
	for (const token of ta) if (tb.has(token)) common++;
	return (2 * common) / (ta.size + tb.size);
}
