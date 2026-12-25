// Service catalogue and helpers.

import catalogue from '../shared/providers.json';
import type { Provider, ProviderState } from './types';

export const BUILTIN: Provider[] = catalogue as Provider[];

export function availableIn(provider: Provider, country: string): boolean {
	return provider.regions.includes('*') || provider.regions.includes(country);
}

/** First-run choice: the big services for the country, Canal+ first in France. */
export function defaultProviderState(country: string): ProviderState {
	const preferred = ['canalplus', 'netflix', 'primevideo', 'disneyplus', 'hbomax', 'appletv', 'francetv', 'arte', 'youtube'];
	const enabled = preferred.filter((id) => {
		const provider = BUILTIN.find((p) => p.id === id);
		return provider && availableIn(provider, country);
	});
	return { enabled, order: BUILTIN.map((p) => p.id), custom: [] };
}

export function allProviders(state: ProviderState): Provider[] {
	const byId = new Map<string, Provider>();
	for (const provider of [...BUILTIN, ...state.custom]) byId.set(provider.id, provider);
	const ordered: Provider[] = [];
	for (const id of state.order) {
		const provider = byId.get(id);
		if (provider) {
			ordered.push(provider);
			byId.delete(id);
		}
	}
	return [...ordered, ...byId.values()];
}

export function enabledProviders(state: ProviderState): Provider[] {
	const enabled = new Set(state.enabled);
	return allProviders(state).filter((p) => enabled.has(p.id));
}

export function providerForUrl(providers: Provider[], url: string): Provider | null {
	let host: string;
	try {
		host = new URL(url).hostname.toLowerCase();
	} catch {
		return null;
	}
	return providers.find((p) => p.hosts.some((h) => host === h || host.endsWith('.' + h))) ?? null;
}

export function providerForPackage(providers: Provider[], technicalName: string): Provider | null {
	return providers.find((p) => p.justwatch.includes(technicalName)) ?? null;
}

export function searchUrl(provider: Provider, query: string): string | null {
	if (!provider.search || !query.trim()) return null;
	return provider.search.replace('{query}', encodeURIComponent(query.trim()));
}

/** Build a custom site the user adds by hand. */
export function customProvider(name: string, homeUrl: string, search: string | null): Provider {
	const url = new URL(homeUrl);
	if (url.protocol !== 'https:') throw new Error('https');
	const host = url.hostname.replace(/^www\./, '');
	if (search) {
		const test = new URL(search.replace('{query}', 'test'));
		if (test.protocol !== 'https:' || !search.includes('{query}')) throw new Error('search');
	}
	const id =
		'c-' +
		host
			.replace(/[^a-z0-9]+/gi, '-')
			.toLowerCase()
			.slice(0, 30);
	return {
		id,
		name: name.trim() || host,
		color: '#3a3f5c',
		mark: (name.trim() || host).slice(0, 2).toUpperCase(),
		homeUrl: url.toString(),
		hosts: [host],
		search: search || null,
		justwatch: [],
		resume: 'seek',
		cw: null,
		regions: ['*'],
		custom: true
	};
}

export function faviconUrl(provider: Provider): string {
	return `https://icons.duckduckgo.com/ip3/${provider.hosts[0]}.ico`;
}
