import { describe, expect, it, vi } from 'vitest';

vi.mock('../../src/lib/api', () => ({
	api: {
		justwatch: async (query: string, variables: Record<string, unknown>) =>
			(await fetch('https://apis.justwatch.com/graphql', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ query, variables }) })).json(),
		lemmy: async (instance: string, path: string, query: Record<string, string | number>) => {
			const url = new URL(`https://${instance}${path}`);
			for (const [k, v] of Object.entries(query)) url.searchParams.set(k, String(v));
			return (await fetch(url)).json();
		},
		reddit: async () => {
			throw new Error('reddit needs the app');
		}
	}
}));

import { aggregate, gatherMentions, resolvePicks } from '../../src/lib/social';
import { BUILTIN, defaultProviderState } from '../../src/lib/providers';
import { emptyLibrary } from '../../src/lib/tracking';

describe.runIf(process.env.QW_LIVE)('live community picks', () => {
	it('finds French recommendations on Lemmy and matches them', async () => {
		const mentions = await gatherMentions([process.env.QW_LANG ?? 'fr'], 6);
		console.log('mentions', mentions.length, mentions.slice(0, 8).map((m) => m.candidate.name));
		const groups = aggregate(mentions);
		const picks = await resolvePicks(groups, { country: 'FR', language: 'fr' }, BUILTIN, new Set(defaultProviderState('FR').enabled), emptyLibrary(), 30);
		console.log('picks', picks.slice(0, 10).map((p) => `${p.title.title} (${p.mentions})`));
		expect(mentions.length).toBeGreaterThan(0);
	}, 120000);
});
