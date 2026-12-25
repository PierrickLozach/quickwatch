// Translations. English is the reference; a missing key falls back to it.

import en from '../i18n/en.json';
import fr from '../i18n/fr.json';
import de from '../i18n/de.json';
import es from '../i18n/es.json';
import it from '../i18n/it.json';
import pt from '../i18n/pt.json';
import nl from '../i18n/nl.json';

type Dict = Record<string, string>;

export const LANGUAGES: Array<{ code: string; name: string }> = [
	{ code: 'en', name: 'English' },
	{ code: 'fr', name: 'Français' },
	{ code: 'de', name: 'Deutsch' },
	{ code: 'es', name: 'Español' },
	{ code: 'it', name: 'Italiano' },
	{ code: 'pt', name: 'Português' },
	{ code: 'nl', name: 'Nederlands' }
];

const DICTS: Record<string, Dict> = { en, fr, de, es, it, pt, nl };

export function systemLanguage(): string {
	const candidates = typeof navigator !== 'undefined' ? [...(navigator.languages ?? []), navigator.language] : [];
	for (const tag of candidates) {
		const code = String(tag || '').slice(0, 2).toLowerCase();
		if (DICTS[code]) return code;
	}
	return 'en';
}

export function resolveLanguage(setting: string): string {
	return setting === 'auto' || !DICTS[setting] ? systemLanguage() : setting;
}

/** Country guess from the system locale ("fr-FR" -> "FR"). */
export function systemCountry(): string {
	const tag = typeof navigator !== 'undefined' ? navigator.language || 'en-US' : 'en-US';
	const region = tag.split('-')[1];
	if (region && /^[A-Za-z]{2}$/.test(region)) return region.toUpperCase();
	const lang = tag.slice(0, 2).toLowerCase();
	return ({ fr: 'FR', de: 'DE', es: 'ES', it: 'IT', pt: 'PT', nl: 'NL', en: 'US' } as Record<string, string>)[lang] ?? 'US';
}

export function translate(lang: string, key: string, params: Record<string, string | number> = {}): string {
	const template = DICTS[lang]?.[key] ?? DICTS.en[key] ?? key;
	return template.replace(/\{(\w+)\}/g, (_, name) => (name in params ? String(params[name]) : `{${name}}`));
}

export function missingKeys(lang: string): string[] {
	return Object.keys(DICTS.en).filter((key) => !(key in (DICTS[lang] ?? {})));
}

export function placeholdersOf(text: string): string[] {
	return [...text.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();
}

export const dictionaries = DICTS;

export function regionName(lang: string, code: string): string {
	try {
		return new Intl.DisplayNames([lang], { type: 'region' }).of(code) ?? code;
	} catch {
		return code;
	}
}

export function languageName(lang: string, code: string): string {
	try {
		const name = new Intl.DisplayNames([lang], { type: 'language' }).of(code) ?? code;
		return name.charAt(0).toLocaleUpperCase(lang) + name.slice(1);
	} catch {
		return code;
	}
}
