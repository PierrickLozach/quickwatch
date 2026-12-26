<script lang="ts">
	import { onDestroy, onMount, tick } from 'svelte';
	import { api } from '../lib/api';
	import { app } from '../lib/app.svelte';
	import {
		checkStreams,
		emptySources,
		groups,
		needsCheck,
		newId,
		parseM3u,
		xtreamCategories,
		xtreamLogin,
		xtreamSeries,
		xtreamStreams,
		type Category,
		type Channel,
		type IptvSource,
		type Season,
		type ShareSource,
		type SourcesDoc
	} from '../lib/iptv';
	import { deviceName, Jellyfin, type JellyfinSource } from '../lib/jellyfin';
	import JellyfinBrowser from './JellyfinBrowser.svelte';

	let doc = $state<SourcesDoc>(emptySources());
	let loaded = $state(false);
	let selected = $state<string | null>(null);
	let adding = $state<'xtream' | 'm3u' | 'share' | 'jellyfin' | null>(null);
	let form = $state({ name: '', server: '', username: '', password: '', url: '', userAgent: '', share: '' });
	let formError = $state('');
	let importing = $state<{ done: number; total: number } | null>(null);
	let busy = $state(false);

	// Browsing state
	let tab = $state<'live' | 'movie' | 'series'>('live');
	let categories = $state<Category[]>([]);
	let category = $state('');
	let items = $state<Channel[]>([]);
	let filter = $state('');
	let seasons = $state<Season[] | null>(null);
	let seriesTitle = $state('');
	let account = $state('');
	let error = $state('');
	let m3uCache: Channel[] = [];
	/** Dead stream addresses for the selected source (hidden). */
	let dead = $state(new Set<string>());
	let checking = $state<{ done: number; total: number } | null>(null);
	let checkedAt = $state<number | null>(null);
	/** Xtream: categories already checked in this session. */
	const xtreamChecked = new Map<string, Set<string>>();

	let folder = $state('');
	let entries = $state<Array<{ name: string; path: string; dir: boolean; size: number }>>([]);
	let connected = $state<Record<string, boolean>>({});

	const current = $derived(
		(doc.iptv.find((s) => s.id === selected) as IptvSource | undefined) ??
			(doc.shares.find((s) => s.id === selected) as ShareSource | undefined) ??
			(doc.jellyfin.find((s) => s.id === selected) as JellyfinSource | undefined)
	);
	const isShare = $derived(!!doc.shares.find((s) => s.id === selected));
	const jellyfinSource = $derived(doc.jellyfin.find((s) => s.id === selected));
	const alive = $derived(items.filter((c) => !c.url || !dead.has(c.url)));
	const shown = $derived(
		filter.trim() ? alive.filter((c) => c.name.toLowerCase().includes(filter.trim().toLowerCase())) : alive
	);

	async function save() {
		await api.storeSave('sources', $state.snapshot(doc));
	}

	// --- Coming back where you were -----------------------------------------
	let content: HTMLElement | undefined = $state();
	const scroll: Record<string, number> = { ...(app.sourcesView?.scroll ?? {}) };
	const place = () => (isShare ? `share:${selected}:${folder}` : `tv:${selected}:${tab}:${category}`);
	function keepScroll() {
		if (content && selected) scroll[place()] = content.scrollTop;
	}
	async function restoreScroll() {
		await tick();
		// Let the grid lay out (images keep their size, so one frame is enough).
		requestAnimationFrame(() => {
			if (content) content.scrollTop = scroll[place()] ?? 0;
		});
	}
	onDestroy(() => {
		keepScroll();
		app.sourcesView = { selected, folder, tab, category, filter, scroll };
	});

	onMount(async () => {
		const stored = await api.storeLoad<SourcesDoc>('sources').catch(() => null);
		if (stored && stored.version === 1) doc = { ...emptySources(), ...stored };
		loaded = true;
		const last = app.sourcesView;
		const exists = (id: string | null | undefined) => !!id && (doc.iptv.some((s) => s.id === id) || doc.shares.some((s) => s.id === id) || doc.jellyfin.some((s) => s.id === id));
		if (last && exists(last.selected)) {
			await select(last.selected!, last);
			return;
		}
		const first = doc.jellyfin[0]?.id ?? doc.iptv[0]?.id ?? doc.shares[0]?.id ?? null;
		if (first) select(first);
	});

	const fetchText = (source: IptvSource) => (url: string) => api.sourceFetch(url, source.userAgent);

	function reset() {
		items = [];
		categories = [];
		category = '';
		seasons = null;
		error = '';
		account = '';
		filter = '';
		entries = [];
		folder = '';
		dead = new Set();
		checking = null;
		checkedAt = null;
	}

	const probe = (source: IptvSource) => (batch: string[]) => api.probeStreams(batch, source.userAgent);

	/** One check per source at a time (opening a source twice must not start a second one). */
	const running = new Map<string, Promise<Set<string>>>();

	/**
	 * Check a whole M3U list. Channels found dead so far, plus those dead at the
	 * last check, stay hidden while it runs; the new result replaces the old one
	 * at the end (so a channel that came back reappears).
	 */
	function checkM3u(source: IptvSource, channels: Channel[]): Promise<Set<string>> {
		const pending = running.get(source.id);
		if (pending) return pending;
		const run = (async () => {
			const urls = channels.map((c) => c.url);
			const total = new Set(urls).size;
			const previous = new Set(source.checked?.dead ?? []);
			const found = new Set<string>();
			if (selected === source.id) checking = { done: 0, total };
			await checkStreams(urls, probe(source), (lost, done) => {
				for (const u of lost) found.add(u);
				if (selected === source.id) {
					dead = new Set([...previous, ...found]);
					checking = { done, total };
				}
			});
			const entry = doc.iptv.find((x) => x.id === source.id);
			if (entry) {
				entry.checked = { at: Date.now(), total, dead: [...found] };
				await save();
			}
			if (selected === source.id) {
				dead = new Set(found);
				checking = null;
				checkedAt = entry?.checked?.at ?? null;
				categories = groups(m3uCache)
					.filter((g) => m3uCache.some((c) => c.group === g && !found.has(c.url)))
					.map((g) => ({ id: g, name: g || app.t('sources.noGroup') }));
				if (!categories.some((c) => c.id === category)) category = categories[0]?.id ?? '';
				items = m3uCache.filter((c) => c.group === category);
			}
			return found;
		})();
		running.set(source.id, run);
		run.finally(() => running.delete(source.id));
		return run;
	}

	/** Xtream: check the channels of the category on screen. */
	async function checkXtream(source: IptvSource, list: Channel[]) {
		const key = `${source.id}:${tab}:${category}`;
		const known = xtreamChecked.get(key);
		if (known) {
			dead = new Set([...dead, ...known]);
			return;
		}
		const urls = list.filter((c) => c.url && c.kind !== 'series').map((c) => c.url);
		if (!urls.length || running.has(key)) return;
		let release = () => {};
		running.set(key, new Promise<Set<string>>((resolve) => (release = () => resolve(new Set()))));
		const found = new Set<string>();
		checking = { done: 0, total: urls.length };
		await checkStreams(urls, probe(source), (lost, done) => {
			for (const u of lost) found.add(u);
			if (selected === source.id) {
				dead = new Set([...dead, ...lost]);
				checking = { done, total: urls.length };
			}
		});
		xtreamChecked.set(key, found);
		running.delete(key);
		release();
		if (selected === source.id) checking = null;
	}

	async function select(id: string, restore?: { folder: string; tab: 'live' | 'movie' | 'series'; category: string; filter: string }) {
		if (id === selected && !adding && (items.length || entries.length || busy || checking)) return;
		keepScroll();
		selected = id;
		adding = null;
		reset();
		const iptv = doc.iptv.find((s) => s.id === id);
		if (iptv) return openIptv(iptv, restore);
		const share = doc.shares.find((s) => s.id === id);
		if (share) return openShare(share, restore?.folder ?? '');
		// Jellyfin sources are shown by JellyfinBrowser.
	}

	/** Errors from the Rust side are in English: show them in the app's language. */
	function message(e: unknown): string {
		const text = String(e instanceof Error ? e.message : e);
		if (text === 'badLogin') return app.t('sources.badLogin');
		if (text === 'notJson') return app.t('sources.notXtream');
		if (text === 'notJellyfin') return app.t('jellyfin.notJellyfin');
		const unreachable = /^(.+) cannot be reached/.exec(text);
		if (unreachable) return app.t('sources.err.unreachable', { server: unreachable[1] });
		if (/user name or password was refused/.test(text)) return app.t('sources.err.refused');
		if (/already connected to this server with another user name/.test(text)) return app.t('sources.err.otherUser');
		if (/^the server cannot be reached/.test(text)) return app.t('sources.err.offline');
		const status = /^the server answered (\d+)/.exec(text);
		if (status) return app.t('sources.err.status', { code: status[1] });
		if (/^invalid (server|share name|share address)/.test(text)) return app.t('sources.err.invalid');
		if (/^invalid address|^only http and https/.test(text)) return app.t('sources.err.badUrl');
		if (/the list is too large/.test(text)) return app.t('sources.err.tooLarge');
		if (/^the share could not be opened/.test(text)) return app.t('sources.err.share', { detail: text.replace(/^.*\(|\)$/g, '') });
		return text;
	}

	async function openIptv(source: IptvSource, restore?: { tab: 'live' | 'movie' | 'series'; category: string; filter: string }) {
		if (restore && source.kind === 'xtream') tab = restore.tab;
		busy = true;
		try {
			if (source.kind === 'xtream') {
				const info = await xtreamLogin(source, fetchText(source));
				account = info.expires
					? app.t('sources.expires', { date: new Date(info.expires).toLocaleDateString(app.lang) })
					: info.status;
				await loadCategories(source, restore?.category);
				if (restore) filter = restore.filter;
				await restoreScroll();
			} else {
				m3uCache = parseM3u(await api.sourceFetch(source.url, source.userAgent));
				dead = new Set(source.checked?.dead ?? []);
				checkedAt = source.checked?.at ?? null;
				categories = groups(m3uCache)
					.filter((g) => m3uCache.some((c) => c.group === g && !dead.has(c.url)))
					.map((g) => ({ id: g, name: g || app.t('sources.noGroup') }));
				category = categories.find((c) => c.id === restore?.category)?.id ?? categories[0]?.id ?? '';
				items = m3uCache.filter((c) => c.group === category);
				if (restore) filter = restore.filter;
				busy = false;
				await restoreScroll();
				// Lists change every day: check again in the background.
				if (running.has(source.id) || needsCheck(source.checked, Date.now())) {
					checking = checking ?? { done: 0, total: new Set(m3uCache.map((c) => c.url)).size };
					await checkM3u(source, m3uCache);
				}
			}
		} catch (e) {
			error = message(e);
		} finally {
			busy = false;
		}
	}

	async function loadCategories(source: IptvSource, wanted?: string) {
		categories = await xtreamCategories(source, tab, fetchText(source));
		category = categories.find((c) => c.id === wanted)?.id ?? categories[0]?.id ?? '';
		await loadItems(source);
	}

	async function loadItems(source: IptvSource) {
		seasons = null;
		if (source.kind === 'm3u') {
			items = m3uCache.filter((c) => c.group === category);
			return;
		}
		busy = true;
		try {
			items = await xtreamStreams(source, tab, category, fetchText(source));
		} catch (e) {
			error = message(e);
		} finally {
			busy = false;
		}
		// Checked in the background: dead channels disappear as answers come in.
		if (tab !== 'series') void checkXtream(source, items);
	}

	async function chooseTab(next: 'live' | 'movie' | 'series') {
		keepScroll();
		tab = next;
		const source = current as IptvSource;
		busy = true;
		try {
			await loadCategories(source);
		} catch (e) {
			error = message(e);
		} finally {
			busy = false;
		}
	}

	async function openChannel(channel: Channel) {
		const source = current as IptvSource;
		if (channel.kind === 'series' && channel.seriesId != null) {
			busy = true;
			try {
				seasons = await xtreamSeries(source, channel.seriesId, fetchText(source));
				seriesTitle = channel.name;
			} catch (e) {
				error = message(e);
			} finally {
				busy = false;
			}
			return;
		}
		app.play({
			name: 'player',
			title: channel.kind === 'episode' && seriesTitle ? `${seriesTitle} · ${channel.name}` : channel.name,
			url: channel.url,
			ext: channel.ext ?? null,
			userAgent: source.userAgent,
			live: channel.kind === 'live',
			key: channel.kind === 'live' ? undefined : `${source.id}:${channel.id}`
		});
	}

	async function openShare(share: ShareSource, where = '') {
		busy = true;
		try {
			await api.smbConnect(share.id, { server: share.server, share: share.share, username: share.username, password: share.password });
			connected[share.id] = true;
			// A folder that was moved or deleted: back to the share's root.
			await browse(where);
		} catch (e) {
			error = message(e);
		} finally {
			busy = false;
		}
	}

	async function browse(path: string) {
		keepScroll();
		busy = true;
		try {
			entries = await api.smbList(selected!, path);
			folder = path;
			error = '';
		} catch (e) {
			// A folder that was moved or deleted: show the share's root instead.
			if (path) {
				busy = false;
				return browse('');
			}
			error = message(e);
		} finally {
			busy = false;
		}
		await restoreScroll();
	}

	function playFile(entry: { name: string; path: string }) {
		const ext = entry.name.split('.').pop()?.toLowerCase() ?? '';
		app.play({
			name: 'player',
			title: entry.name.replace(/\.[^.]+$/, ''),
			url: `smb:${selected}/${entry.path}`,
			ext,
			local: { shareId: selected!, path: entry.path },
			key: `${selected}:${entry.path}`
		});
	}

	function startAdding(kind: 'xtream' | 'm3u' | 'share' | 'jellyfin') {
		adding = kind;
		selected = null;
		formError = '';
		form = { name: '', server: '', username: '', password: '', url: '', userAgent: '', share: '' };
	}

	async function add() {
		formError = '';
		busy = true;
		try {
			if (adding === 'jellyfin') {
				const deviceId = newId('qw');
				const auth = await Jellyfin.login(form.server, form.username.trim(), form.password, deviceId, deviceName(app.info?.platform ?? ''), (r) => api.jellyfin(r));
				const source: JellyfinSource = {
					id: newId('jf'),
					name: form.name.trim() || (auth.serverName && !/^[0-9a-f]{8,}$/i.test(auth.serverName) ? auth.serverName : 'Jellyfin'),
					server: auth.server,
					username: form.username.trim(),
					userId: auth.userId,
					token: auth.token,
					deviceId,
					serverName: auth.serverName
				};
				doc.jellyfin.push(source);
				await save();
				adding = null;
				await select(source.id);
				app.syncJellyfin();
				return;
			}
			if (adding === 'share') {
				const share: ShareSource = {
					id: newId('smb'),
					name: form.name.trim() || `${form.share.trim()} (${form.server.trim()})`,
					server: form.server.trim().replace(/^smb:\/\//i, '').replace(/[\\/].*$/, ''),
					share: form.share.trim().replace(/^[\\/]+|[\\/]+$/g, ''),
					username: form.username.trim(),
					password: form.password
				};
				await api.smbConnect(share.id, share);
				doc.shares.push(share);
			} else {
				const source: IptvSource = {
					id: newId('tv'),
					name: form.name.trim() || (adding === 'xtream' ? form.server.trim() : app.t('sources.playlist')),
					kind: adding!,
					server: form.server.trim(),
					username: form.username.trim(),
					password: form.password,
					url: form.url.trim(),
					userAgent: form.userAgent.trim()
				};
				if (source.kind === 'xtream') {
					await xtreamLogin(source, fetchText(source));
				} else {
					const channels = parseM3u(await api.sourceFetch(source.url, source.userAgent));
					if (!channels.length) throw new Error(app.t('sources.emptyPlaylist'));
					// Check every stream before importing: lists are full of dead channels.
					const urls = channels.map((c) => c.url);
					const total = new Set(urls).size;
					importing = { done: 0, total };
					const found = await checkStreams(urls, probe(source), (_lost, done) => (importing = { done, total }));
					importing = null;
					if (found.size >= total) throw new Error(app.t('sources.allDead', { n: total }));
					source.checked = { at: Date.now(), total, dead: [...found] };
				}
				doc.iptv.push(source);
			}
			await save();
			const id = adding === 'share' ? doc.shares.at(-1)!.id : doc.iptv.at(-1)!.id;
			adding = null;
			await select(id);
		} catch (e) {
			formError = message(e);
		} finally {
			busy = false;
		}
	}

	async function remove(id: string) {
		if (doc.shares.some((s) => s.id === id)) await api.smbDisconnect(id).catch(() => {});
		doc.iptv = doc.iptv.filter((s) => s.id !== id);
		doc.shares = doc.shares.filter((s) => s.id !== id);
		const jf = doc.jellyfin.find((s) => s.id === id);
		if (jf) {
			// Sign this Quickwatch out of the server too.
			await app.jellyfinClient(jf).signOut().catch(() => {});
			doc.jellyfin = doc.jellyfin.filter((s) => s.id !== id);
		}
		await save();
		selected = null;
		reset();
	}

	const breadcrumbs = $derived(folder ? folder.split('/') : []);
	function size(bytes: number) {
		if (bytes > 1e9) return `${(bytes / 1e9).toFixed(1)} GB`;
		if (bytes > 1e6) return `${Math.round(bytes / 1e6)} MB`;
		return `${Math.round(bytes / 1e3)} kB`;
	}
</script>

<div class="page">
	<aside class="list">
		<h2>{app.t('nav.sources')}</h2>
		{#if doc.iptv.length}<h4>{app.t('sources.tv')}</h4>{/if}
		{#each doc.iptv as s (s.id)}
			<button class="item ghost" class:active={selected === s.id} onclick={() => select(s.id)}>
				<span class="glyph">{s.kind === 'xtream' ? '📡' : '📃'}</span>{s.name}
			</button>
		{/each}
		{#if doc.shares.length}<h4>{app.t('sources.shares')}</h4>{/if}
		{#each doc.shares as s (s.id)}
			<button class="item ghost" class:active={selected === s.id} onclick={() => select(s.id)}>
				<span class="glyph">🗄</span>{s.name}
			</button>
		{/each}
		{#if doc.jellyfin.length}<h4>Jellyfin</h4>{/if}
		{#each doc.jellyfin as s (s.id)}
			<button class="item ghost" class:active={selected === s.id} onclick={() => select(s.id)}>
				<span class="glyph">🎬</span>{s.name}
			</button>
		{/each}
		<h4>{app.t('sources.add')}</h4>
		<button class="item ghost" onclick={() => startAdding('jellyfin')}>＋ {app.t('sources.addJellyfin')}</button>
		<button class="item ghost" onclick={() => startAdding('xtream')}>＋ {app.t('sources.addXtream')}</button>
		<button class="item ghost" onclick={() => startAdding('m3u')}>＋ {app.t('sources.addM3u')}</button>
		<button class="item ghost" onclick={() => startAdding('share')}>＋ {app.t('sources.addShare')}</button>
		<p class="faint small legal">{app.t('sources.legal')}</p>
	</aside>

	<section class="content" bind:this={content}>
		{#if adding}
			<h2>{app.t(`sources.addTitle.${adding}`)}</h2>
			<p class="muted small">{app.t(`sources.addHint.${adding}`)}</p>
			<div class="card form">
				<label><span>{app.t('sources.name')}</span><input type="text" bind:value={form.name} placeholder={adding === 'share' ? 'NAS' : adding === 'jellyfin' ? 'Jellyfin' : 'IPTV'} /></label>
				{#if adding === 'jellyfin'}
					<label><span>{app.t('sources.server')}</span><input type="url" bind:value={form.server} placeholder="http://192.168.1.20:8096" autocomplete="off" autocapitalize="off" spellcheck="false" /></label>
				{:else if adding === 'xtream'}
					<label><span>{app.t('sources.server')}</span><input type="url" bind:value={form.server} placeholder="http://line.example.com:8080" autocomplete="off" /></label>
				{:else if adding === 'm3u'}
					<label><span>{app.t('sources.url')}</span><input type="url" bind:value={form.url} placeholder="https://… .m3u" autocomplete="off" /></label>
				{:else}
					<label><span>{app.t('sources.smbServer')}</span><input type="text" bind:value={form.server} placeholder="nas.local / 192.168.1.20" autocomplete="off" /></label>
					<label><span>{app.t('sources.smbShare')}</span><input type="text" bind:value={form.share} placeholder="Video" autocomplete="off" /></label>
				{/if}
				{#if adding !== 'm3u'}
					<label><span>{app.t('sources.username')}</span><input type="text" bind:value={form.username} autocomplete="off" autocapitalize="off" autocorrect="off" spellcheck="false" /></label>
					<label><span>{app.t('sources.password')}</span><input type="password" bind:value={form.password} autocomplete="off" /></label>
				{/if}
				{#if adding !== 'share' && adding !== 'jellyfin'}
					<details>
						<summary class="small">{app.t('sources.advanced')}</summary>
						<label><span>{app.t('sources.userAgent')}</span><input type="text" bind:value={form.userAgent} placeholder="VLC/3.0.20 LibVLC/3.0.20" /></label>
					</details>
				{/if}
				{#if formError}<p class="error">{formError}</p>{/if}
				<div class="row">
					<button class="primary" onclick={add} disabled={busy}>
						{importing ? app.t('sources.checking', { done: importing.done, total: importing.total }) : busy ? app.t('common.loading') : app.t('sources.connect')}
					</button>
					<button class="ghost" onclick={() => (adding = null)}>{app.t('common.back')}</button>
				</div>
				<small class="faint">{adding === 'jellyfin' ? app.t('jellyfin.stored') : app.t('sources.stored')}</small>
			</div>
		{:else if current}
			<div class="head">
				<h2>{current.name}</h2>
				{#if account}<span class="pill">{account}</span>{/if}
				<span class="spacer"></span>
				<button class="ghost small" onclick={() => remove(current.id)}>{app.t('common.remove')}</button>
			</div>
			{#if error}<p class="error">{error}</p>{/if}

			{#if jellyfinSource}
				{#key jellyfinSource.id}<JellyfinBrowser source={jellyfinSource} {content} />{/key}
			{:else if isShare}
				<nav class="crumbs">
					<button class="ghost small" onclick={() => browse('')}>{current.name}</button>
					{#each breadcrumbs as part, i}
						<span>›</span><button class="ghost small" onclick={() => browse(breadcrumbs.slice(0, i + 1).join('/'))}>{part}</button>
					{/each}
				</nav>
				{#if busy}<p class="muted">{app.t('common.loading')}</p>{/if}
				<div class="files">
					{#each entries as entry (entry.path)}
						<button class="file ghost" onclick={() => (entry.dir ? browse(entry.path) : playFile(entry))}>
							<span class="glyph">{entry.dir ? '📁' : '🎞'}</span>
							<span class="name">{entry.name}</span>
							{#if !entry.dir}<span class="faint small">{size(entry.size)}</span>{/if}
						</button>
					{:else}
						{#if !busy && !error}<p class="muted">{app.t('sources.emptyFolder')}</p>{/if}
					{/each}
				</div>
			{:else}
				{#if (current as IptvSource).kind === 'xtream'}
					<div class="tabs">
						{#each ['live', 'movie', 'series'] as t}
							<button class:active={tab === t} class="ghost" onclick={() => chooseTab(t as 'live' | 'movie' | 'series')}>{app.t(`sources.tab.${t}`)}</button>
						{/each}
					</div>
				{/if}
				{#if checking}
					<p class="faint small">{app.t('sources.checking', { done: checking.done, total: checking.total })}</p>
				{:else if (current as IptvSource).kind === 'm3u' && checkedAt}
					<p class="faint small">
						{app.t('sources.checkedSummary', { alive: Math.max(0, new Set(m3uCache.map((c) => c.url)).size - dead.size), total: new Set(m3uCache.map((c) => c.url)).size, when: new Date(checkedAt).toLocaleString(app.lang, { dateStyle: 'short', timeStyle: 'short' }) })}
						<button class="link" onclick={() => checkM3u(current as IptvSource, m3uCache)}>{app.t('sources.checkAgain')}</button>
					</p>
				{/if}
				<div class="row">
					<select bind:value={category} onfocus={keepScroll} onchange={() => loadItems(current as IptvSource).then(restoreScroll)} aria-label={app.t('sources.category')}>
						{#each categories as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
					</select>
					<input type="search" bind:value={filter} placeholder={app.t('sources.filter')} />
				</div>
				{#if busy}<p class="muted">{app.t('common.loading')}</p>{/if}
				{#if seasons}
					<button class="ghost small" onclick={() => (seasons = null)}>‹ {seriesTitle}</button>
					{#each seasons as season (season.season)}
						<h4>{app.t('sources.season', { n: season.season })}</h4>
						<div class="files">
							{#each season.episodes as ep (ep.id)}
								<button class="file ghost" onclick={() => openChannel(ep)}><span class="glyph">▶</span><span class="name">{ep.name}</span></button>
							{/each}
						</div>
					{/each}
				{:else}
					<div class="grid">
						{#each shown.slice(0, 600) as channel (channel.id)}
							<button class="channel ghost" onclick={() => openChannel(channel)} title={channel.name}>
								{#if channel.logo}<img src={channel.logo} alt="" loading="lazy" referrerpolicy="no-referrer" />{:else}<span class="logo">{channel.name.slice(0, 2)}</span>{/if}
								<span class="name">{channel.name}</span>
								{#if channel.year}<span class="faint small">{channel.year}</span>{/if}
							</button>
						{/each}
					</div>
					{#if !busy && !checking && items.length && !alive.length}<p class="muted">{app.t('sources.categoryDead')}</p>{/if}
					{#if shown.length > 600}<p class="faint small">{app.t('sources.more', { n: shown.length - 600 })}</p>{/if}
				{/if}
			{/if}
		{:else if loaded}
			<div class="empty">
				<!-- Shown once, here, when nothing is selected. -->
				<h2>{app.t('sources.title')}</h2>
				<p class="muted">{app.t('sources.intro')}</p>
			</div>
		{/if}
	</section>
</div>

<style>
	.page {
		display: grid;
		grid-template-columns: 250px 1fr;
		height: 100%;
		min-height: 0;
	}
	.list {
		border-right: 1px solid var(--line);
		padding: 18px 12px;
		overflow: auto;
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.list h2 {
		margin: 0 6px 8px;
	}
	.list h4 {
		margin: 14px 8px 4px;
		font-size: 11px;
		text-transform: uppercase;
		letter-spacing: 0.08em;
		color: var(--fg-3);
	}
	.item {
		text-align: left;
		display: flex;
		gap: 8px;
		align-items: center;
		padding: 7px 10px;
		border-radius: 8px;
	}
	.item.active {
		background: var(--bg-3);
	}
	.glyph {
		width: 20px;
		text-align: center;
		flex: none;
	}
	.legal {
		margin: 16px 8px 0;
	}
	.content {
		padding: 22px 26px;
		overflow: auto;
		min-width: 0;
	}
	.head {
		display: flex;
		align-items: center;
		gap: 10px;
	}
	.head h2 {
		margin: 0;
	}
	.tabs {
		display: flex;
		gap: 4px;
		margin: 14px 0 10px;
	}
	.tabs .active {
		background: var(--bg-3);
	}
	.row {
		display: flex;
		gap: 8px;
		align-items: center;
		margin: 10px 0;
	}
	.row input[type='search'] {
		flex: 1;
	}
	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
		gap: 10px;
	}
	.channel {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 6px;
		padding: 10px;
		border: 1px solid var(--line);
		border-radius: 10px;
		min-width: 0;
	}
	.channel img,
	.channel .logo {
		width: 100%;
		height: 70px;
		object-fit: contain;
	}
	.channel .logo {
		display: grid;
		place-items: center;
		font-size: 22px;
		color: var(--fg-3);
		background: var(--bg-3);
		border-radius: 6px;
	}
	.channel .name,
	.file .name {
		font-size: 13px;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		max-width: 100%;
	}
	.files {
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.file {
		display: flex;
		align-items: center;
		gap: 10px;
		text-align: left;
		padding: 8px 10px;
		border-radius: 8px;
	}
	.file .name {
		flex: 1;
	}
	.crumbs {
		display: flex;
		align-items: center;
		gap: 2px;
		flex-wrap: wrap;
		margin: 12px 0;
	}
	.empty {
		max-width: 560px;
	}
	.small {
		font-size: 12px;
	}
	details {
		margin-top: 4px;
	}
	.link {
		all: unset;
		cursor: pointer;
		color: var(--accent);
		margin-left: 6px;
	}
	.link:hover {
		text-decoration: underline;
	}
</style>
