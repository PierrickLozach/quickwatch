// Live check of every data source built into Quickwatch.
//
//   node scripts/check-data-sources.mjs          (prints a report, exit 1 if a source is dead)
//
// Checks:
//  - each service: its home page answers, and its JustWatch names exist in the catalogue;
//  - the JustWatch catalogue API answers a real search;
//  - the ad-block lists download and contain rules;
//  - each community: Lemmy communities exist and had posts in the last 60 days.
// Reddit refuses scripts from servers: subreddits are listed but checked by hand
// (open https://www.reddit.com/r/NAME/ in a browser).

import { readFileSync } from 'node:fs';

const root = new URL('..', import.meta.url);
const providers = JSON.parse(readFileSync(new URL('src/shared/providers.json', root), 'utf8'));
const social = readFileSync(new URL('src/lib/social.ts', root), 'utf8');
const adblock = readFileSync(new URL('src-tauri/src/adblock.rs', root), 'utf8');

const UA = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15';
const problems = [];
const notes = [];
const ok = (label) => console.log(`  ok    ${label}`);
const bad = (label, why) => {
	problems.push(`${label}: ${why}`);
	console.log(`  DEAD  ${label}: ${why}`);
};

async function get(url, init = {}) {
	const controller = new AbortController();
	const timer = setTimeout(() => controller.abort(), 20000);
	try {
		return await fetch(url, { redirect: 'follow', ...init, headers: { 'User-Agent': UA, 'Accept-Language': 'fr-FR,fr;q=0.9', ...(init.headers ?? {}) }, signal: controller.signal });
	} finally {
		clearTimeout(timer);
	}
}

async function justwatch(query, variables) {
	const res = await get('https://apis.justwatch.com/graphql', {
		method: 'POST',
		headers: { 'Content-Type': 'application/json' },
		body: JSON.stringify({ query, variables })
	});
	if (!res.ok) throw new Error(`HTTP ${res.status}`);
	const json = await res.json();
	if (json.errors) throw new Error(json.errors[0].message);
	return json.data;
}

// ---------------------------------------------------------------------------
console.log('\nServices (home page)');
await Promise.all(
	providers.map(async (p) => {
		try {
			const res = await get(p.homeUrl);
			// 401/403 from anti-bot walls still prove the site is there.
			if (res.status >= 500 || res.status === 404 || res.status === 410) bad(p.name, `${p.homeUrl} answers ${res.status}`);
			else ok(`${p.name} (${res.status}${res.url !== p.homeUrl ? ` → ${new URL(res.url).host}` : ''})`);
		} catch (e) {
			bad(p.name, `${p.homeUrl} does not answer (${e.name})`);
		}
	})
);

console.log('\nServices (catalogue names, France)');
try {
	const data = await justwatch('query($c: Country!) { packages(country: $c, platform: WEB, includeAddons: true) { technicalName } }', { c: 'FR' });
	const known = new Set(data.packages.map((p) => p.technicalName));
	for (const p of providers) {
		if (!p.justwatch?.length) {
			notes.push(`${p.name}: not in the JustWatch catalogue (no search results for it)`);
			continue;
		}
		const missing = p.justwatch.filter((n) => !known.has(n));
		if (missing.length === p.justwatch.length) {
			// Catalogue names are per country; a service sold elsewhere only is not an error.
			if (p.regions?.includes('FR') || p.regions?.includes('*')) bad(p.name, `none of ${missing.join(', ')} is in the French catalogue`);
		} else {
			ok(`${p.name}${missing.length ? ` (unused: ${missing.join(', ')})` : ''}`);
			if (missing.length) notes.push(`${p.name}: ${missing.join(', ')} not in the French catalogue`);
		}
	}
} catch (e) {
	bad('JustWatch packages', e.message);
}

console.log('\nCatalogue search');
try {
	const data = await justwatch(
		'query($q: String!) { popularTitles(country: FR, first: 3, filter: { searchQuery: $q }) { edges { node { content(country: FR, language: "fr") { title } } } } }',
		{ q: 'Le Bureau des légendes' }
	);
	const titles = data.popularTitles.edges.map((e) => e.node.content.title);
	if (titles.length) ok(`JustWatch search → ${titles.join(' / ')}`);
	else bad('JustWatch search', 'no result');
} catch (e) {
	bad('JustWatch search', e.message);
}

console.log('\nAd-block lists');
for (const [, name, url] of adblock.matchAll(/const (EASYLIST|PETER_LOWE): &str = "([^"]+)"/g)) {
	try {
		const res = await get(url);
		const text = await res.text();
		const rules = text.split('\n').filter((l) => l && !l.startsWith('!') && !l.startsWith('#') && !l.startsWith('[')).length;
		if (!res.ok || rules < 1000) bad(name, `${res.status}, ${rules} rules`);
		else ok(`${name}: ${rules} rules`);
	} catch (e) {
		bad(name, `${url} does not answer (${e.name})`);
	}
}

console.log('\nCommunities (Lemmy, posts in the last 60 days)');
const sixtyDays = Date.now() - 60 * 86400e3;
for (const [, instance, community] of social.matchAll(/\{ instance: '([^']+)', community: '([^']+)' \}/g)) {
	const label = `${community} via ${instance}`;
	try {
		const res = await get(`https://${instance}/api/v3/post/list?community_name=${encodeURIComponent(community)}&sort=New&limit=20`);
		if (!res.ok) {
			bad(label, `HTTP ${res.status}`);
			continue;
		}
		const posts = (await res.json()).posts ?? [];
		const recent = posts.filter((p) => Date.parse(p.post.published) > sixtyDays).length;
		// Pinned posts come first whatever their age: take the newest date.
		const newest = posts.map((p) => Date.parse(p.post.published)).filter(Number.isFinite).sort((a, b) => b - a)[0];
		const last = newest ? new Date(newest).toISOString().slice(0, 10) : 'never';
		if (!posts.length) bad(label, 'no posts');
		else if (!recent) bad(label, `no post in 60 days (last ${last})`);
		else ok(`${label}: ${recent} recent posts (last ${last})`);
	} catch (e) {
		bad(label, `does not answer (${e.name})`);
	}
}

const subs = [...social.matchAll(/reddit: \[([^\]]*)\]/g)].flatMap((m) => [...m[1].matchAll(/'([^']+)'/g)].map((x) => x[1]));
console.log(`\nReddit (check by hand in a browser): ${subs.map((s) => `r/${s}`).join(', ')}`);

console.log(`\n${problems.length ? `${problems.length} problem(s):\n - ${problems.join('\n - ')}` : 'All sources answer.'}`);
if (notes.length) console.log(`\nNotes:\n - ${notes.join('\n - ')}`);
process.exit(problems.length ? 1 : 0);
