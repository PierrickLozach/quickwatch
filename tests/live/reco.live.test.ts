import { describe, expect, it, vi } from 'vitest';

vi.mock('../../src/lib/api', () => ({
	api: {
		justwatch: async (query: string, variables: Record<string, unknown>) => {
			const r = await fetch('https://apis.justwatch.com/graphql', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ query, variables }) });
			return r.json();
		}
	}
}));

import { popular, search, similar } from '../../src/lib/justwatch';
import { BUILTIN, defaultProviderState, enabledProviders } from '../../src/lib/providers';
import { profileFor, rankCandidates } from '../../src/lib/recommend';
import { emptyLibrary } from '../../src/lib/tracking';

describe.runIf(process.env.QW_LIVE)('live JustWatch', () => {
	it('recommends something with no history', async () => {
		const state = defaultProviderState('FR');
		const enabled = enabledProviders(state);
		const locale = { country: 'FR', language: 'fr' };
		void enabled;
		const titles = await popular({ objectTypes: ['MOVIE'], monetizationTypes: ['FLATRATE', 'FREE', 'ADS'] }, locale, BUILTIN, 40);
		console.log('popular', titles.length, titles.slice(0, 3).map((t) => [t.title, t.offers.map((o) => o.providerId + ':' + o.monetization)]));
		const ranked = rankCandidates(titles.map((title) => ({ title, from: 'popular' as const })), profileFor(emptyLibrary(), new Date()), emptyLibrary(), new Set(state.enabled));
		console.log('ranked', ranked.length);
		expect(ranked.length).toBeGreaterThan(5);
		const found = await search('Le Bureau des légendes', locale, BUILTIN, 5);
		expect(found[0].offers.some((o) => o.providerId === 'canalplus')).toBe(true);
		const sim = await similar(found[0].jwId, locale, BUILTIN, 5);
		expect(sim.length).toBeGreaterThan(0);
	}, 60000);
});
