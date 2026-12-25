<script lang="ts">
	import { onMount } from 'svelte';
	import { api, type PlaybackProbe } from '../lib/api';
	import { app } from '../lib/app.svelte';
	import type { DisplayInfo, DisplayMode, LockConfig, RestorePolicy, Scope, SystemCheck } from '../lib/types';

	let displays = $state<DisplayInfo[]>([]);
	let displayId = $state('');
	let resolution = $state('');
	let mode = $state<DisplayMode | null>(null);
	let scope = $state<Scope>('session');
	let exactW = $state<number | null>(null);
	let exactH = $state<number | null>(null);
	let exactHz = $state<number | null>(null);
	let message = $state<{ text: string; kind: 'ok' | 'error' } | null>(null);
	let busy = $state(false);
	let checks = $state<SystemCheck[]>([]);
	let autostart = $state(false);
	let playbackBlocked = $state(false);
	let probeService = $state(app.enabled[0]?.id ?? '');
	let probe = $state<PlaybackProbe | null>(null);
	let probing = $state(false);

	async function runProbe() {
		const provider = app.provider(probeService || app.enabled[0]?.id);
		if (!provider) return;
		probing = true;
		probe = null;
		message = null;
		try {
			const wasActive = app.view.name === 'provider';
			await api.open(provider, null);
			if (!wasActive) await api.hide(false);
			await new Promise((r) => setTimeout(r, 2500));
			probe = await api.probe(provider.id);
		} catch (error) {
			message = { text: app.t('display.probeFailed', { error: String(error) }), kind: 'error' };
		} finally {
			probing = false;
		}
	}

	const isWindows = $derived(app.info.platform === 'windows');
	const display = $derived(displays.find((d) => d.id === displayId) ?? null);
	const lock = $derived(app.settings.display.lock);

	const resKey = (m: DisplayMode) => `${m.pixelWidth}x${m.pixelHeight}|${m.width}x${m.height}`;
	const resolutions = $derived.by(() => {
		const seen = new Map<string, DisplayMode>();
		for (const m of display?.modes ?? []) if (!seen.has(resKey(m))) seen.set(resKey(m), m);
		return [...seen.entries()];
	});
	const rates = $derived((display?.modes ?? []).filter((m) => resKey(m) === resolution));

	function hz(value: number): string {
		return Number.isInteger(value) ? `${value} Hz` : `${value.toFixed(3).replace(/0+$/, '')} Hz`;
	}

	function resLabel(m: DisplayMode): string {
		const base = `${m.pixelWidth} × ${m.pixelHeight}`;
		return m.width !== m.pixelWidth ? `${base} (${app.t('display.looksLike', { size: `${m.width} × ${m.height}` })})` : base;
	}

	function modeLabel(m: DisplayMode): string {
		return `${resLabel(m)} · ${hz(m.refresh)}${m.interlaced ? ' i' : ''}${m.bits && m.bits !== 32 ? ` · ${m.bits} bit` : ''}`;
	}

	function same(a: DisplayMode, b: DisplayMode): boolean {
		return a.pixelWidth === b.pixelWidth && a.pixelHeight === b.pixelHeight && a.width === b.width && Math.abs(a.refresh - b.refresh) < 0.05 && a.bits === b.bits && a.interlaced === b.interlaced;
	}

	async function load() {
		try {
			displays = await api.displays();
		} catch (error) {
			message = { text: String(error), kind: 'error' };
			return;
		}
		const preferred = lock?.displayId && displays.some((d) => d.id === lock.displayId) ? lock.displayId : (displays.find((d) => !d.builtin && !d.primary) ?? displays.find((d) => d.primary) ?? displays[0])?.id;
		if (!displayId || !displays.some((d) => d.id === displayId)) displayId = preferred ?? '';
		pickCurrent();
		if (isWindows) {
			checks = await api.systemChecks().catch(() => []);
			autostart = await api.autostart().catch(() => false);
		}
	}

	function pickCurrent() {
		const d = displays.find((x) => x.id === displayId);
		if (!d) return;
		const base = lock && lock.displayId === d.id ? lock.mode : d.current;
		const match = d.modes.find((m) => same(m, base)) ?? d.modes.find((m) => same(m, d.current)) ?? d.current;
		mode = match;
		resolution = resKey(match);
		scope = lock?.displayId === d.id ? lock.scope : isWindows ? 'permanent' : 'session';
	}

	onMount(() => {
		load();
		api.displayEvents().then((e) => (app.displayEvents = e)).catch(() => {});
		const timer = setInterval(() => api.displays().then((d) => (displays = d)).catch(() => {}), 5000);
		return () => clearInterval(timer);
	});

	function onResolution() {
		mode = rates.find((m) => display && Math.abs(m.refresh - display.current.refresh) < 0.05) ?? rates[0] ?? null;
	}

	function findExact() {
		message = null;
		if (!display || !exactW || !exactH || !exactHz) return;
		const found = display.modes
			.filter((m) => m.pixelWidth === exactW && m.pixelHeight === exactH && Math.abs(m.refresh - exactHz!) < 0.05)
			.sort((a, b) => Math.abs(a.width - exactW!) - Math.abs(b.width - exactW!))[0];
		if (found) {
			mode = found;
			resolution = resKey(found);
			message = { text: app.t('display.found', { mode: modeLabel(found) }), kind: 'ok' };
		} else {
			const close = display.modes.filter((m) => m.pixelWidth === exactW && m.pixelHeight === exactH).map((m) => hz(m.refresh));
			message = {
				text: close.length ? app.t('display.notOfferedRates', { rates: [...new Set(close)].join(', ') }) : app.t('display.notOffered'),
				kind: 'error'
			};
		}
	}

	async function apply(force = false) {
		if (!display || !mode) return;
		busy = true;
		message = null;
		playbackBlocked = false;
		try {
			const applied = await api.applyMode(display.id, $state.snapshot(mode) as DisplayMode, scope, force);
			message = { text: app.t('display.applied', { mode: modeLabel(applied) }), kind: 'ok' };
			await load();
		} catch (error) {
			if (String(error) === 'playbackActive') {
				playbackBlocked = true;
				message = { text: app.t('display.playbackActive'), kind: 'error' };
			} else {
				message = { text: String(error), kind: 'error' };
			}
		} finally {
			busy = false;
		}
	}

	async function setLock(enabled: boolean) {
		if (enabled && display && mode) {
			const next: LockConfig = {
				displayId: display.id,
				mode: $state.snapshot(mode) as DisplayMode,
				scope,
				applyAtLaunch: lock?.applyAtLaunch ?? true,
				restore: lock?.restore ?? (isWindows ? 'immediately' : 'whenStopped'),
				hdr: lock?.hdr ?? null
			};
			app.settings.display.lock = next;
		} else {
			app.settings.display.lock = null;
		}
		await app.saveSettings();
		if (enabled) await apply(false);
	}

	async function updateLock(patch: Partial<LockConfig>) {
		if (!lock) return;
		app.settings.display.lock = { ...lock, ...patch };
		await app.saveSettings();
	}

	async function fix(check: SystemCheck, value: 'on' | 'off') {
		try {
			await api.systemFix(check.id, value);
			checks = await api.systemChecks();
		} catch (error) {
			message = { text: String(error), kind: 'error' };
		}
	}

	async function fixAll() {
		for (const check of checks) {
			if (check.fixable && check.state !== check.recommended) await api.systemFix(check.id, check.recommended as 'on' | 'off').catch(() => {});
		}
		checks = await api.systemChecks().catch(() => checks);
		message = { text: app.t('display.windowsFixed'), kind: 'ok' };
	}

	async function toggleAutostart() {
		try {
			await api.setAutostart(!autostart);
			autostart = await api.autostart();
		} catch (error) {
			message = { text: String(error), kind: 'error' };
		}
	}

	const VIDEO_CODECS = ['avc', 'hevc', 'av1', 'vp9'] as const;
	function activeCodecs(): string[] {
		const list = app.settings.native.formats.video.codecs;
		return list.length ? list : [...VIDEO_CODECS];
	}
	function codecOn(c: string) {
		return activeCodecs().includes(c);
	}
	function toggleCodec(c: string) {
		const set = new Set(activeCodecs());
		if (set.has(c)) set.delete(c);
		else set.add(c);
		// All four ticked is the same as "no rule".
		app.settings.native.formats.video.codecs = set.size === VIDEO_CODECS.length ? [] : VIDEO_CODECS.filter((x) => set.has(x));
		savePlayback();
	}

	async function savePlayback() {
		await app.saveSettings(true);
		message = { text: app.t('display.playbackSaved'), kind: 'ok' };
	}

	const events = $derived([...app.displayEvents].reverse().slice(0, 100));
	const unfixed = $derived(checks.filter((c) => c.fixable && c.state !== c.recommended).length);
	function when(ms: number) {
		return new Date(ms).toLocaleString(app.lang, { dateStyle: 'short', timeStyle: 'medium' });
	}
</script>

<p class="muted intro">{app.t('display.intro')}</p>

{#if message}<div class="msg {message.kind}">{message.text}
	{#if playbackBlocked}<button class="small" onclick={() => apply(true)}>{app.t('display.applyAnyway')}</button>{/if}
</div>{/if}

<section class="card form">
	<h2>{app.t('display.mode')}</h2>
	{#if !displays.length}
		<p class="muted">{app.t('display.none')}</p>
	{:else}
		<label>
			<span>{app.t('display.screen')}</span>
			<select bind:value={displayId} onchange={pickCurrent}>
				{#each displays as d (d.id)}
					<option value={d.id}>{d.name}{d.primary ? ` (${app.t('display.primary')})` : ''} — {modeLabel(d.current)}</option>
				{/each}
			</select>
		</label>
		{#if display}
			<div class="now">
				<span class="muted">{app.t('display.current')}</span>
				<strong>{modeLabel(display.current)}</strong>
				{#if display.hdr?.supported}<span class="pill" class:warn={display.hdr.enabled}>HDR {display.hdr.enabled ? app.t('common.on') : app.t('common.off')}</span>{/if}
			</div>
			<div class="two">
				<label>
					<span>{app.t('display.resolution')}</span>
					<select bind:value={resolution} onchange={onResolution}>
						{#each resolutions as [key, m] (key)}<option value={key}>{resLabel(m)}</option>{/each}
					</select>
				</label>
				<label>
					<span>{app.t('display.refresh')}</span>
					<select value={mode ? rates.findIndex((m) => same(m, mode!)) : -1} onchange={(e) => (mode = rates[+(e.target as HTMLSelectElement).value])}>
						{#each rates as m, i}<option value={i}>{hz(m.refresh)}{m.interlaced ? ' (i)' : ''}{m.bits && m.bits !== 32 ? ` · ${m.bits} bit` : ''}</option>{/each}
					</select>
				</label>
			</div>
			<details>
				<summary>{app.t('display.exact')}</summary>
				<div class="row exact">
					<input type="number" min="320" max="16384" placeholder="3840" bind:value={exactW} aria-label={app.t('display.width')} />
					<span>×</span>
					<input type="number" min="200" max="16384" placeholder="2160" bind:value={exactH} aria-label={app.t('display.height')} />
					<span>@</span>
					<input type="number" min="1" max="500" step="0.001" placeholder="23.976" bind:value={exactHz} aria-label={app.t('display.refresh')} />
					<span>Hz</span>
					<button onclick={findExact}>{app.t('display.find')}</button>
				</div>
				<small class="faint">{app.t('display.exactHint')}</small>
			</details>
			<label>
				<span>{app.t('display.scope')}</span>
				<select bind:value={scope}>
					<option value="app">{app.t('display.scope.app')}</option>
					<option value="session">{app.t('display.scope.session')}</option>
					<option value="permanent">{app.t('display.scope.permanent')}</option>
				</select>
			</label>
			<div class="row">
				<button class="primary" onclick={() => apply(false)} disabled={busy || !mode}>{app.t('display.applyNow')}</button>
				<small class="faint">{app.t('display.applyHint')}</small>
			</div>
		{/if}
	{/if}
</section>

<section class="card form">
	<h2>{app.t('display.lock')}</h2>
	<p class="muted small">{app.t('display.lockHint')}</p>
	<label class="check">
		<input type="checkbox" checked={!!lock} onchange={(e) => setLock((e.target as HTMLInputElement).checked)} disabled={!mode} />
		<span>{lock ? app.t('display.lockedOn', { mode: modeLabel(lock.mode) }) : app.t('display.lockThis')}</span>
	</label>
	{#if lock}
		<label>
			<span>{app.t('display.restore')}</span>
			<select value={lock.restore} onchange={(e) => updateLock({ restore: (e.target as HTMLSelectElement).value as RestorePolicy })}>
				<option value="immediately">{app.t('display.restore.immediately')}</option>
				<option value="whenStopped">{app.t('display.restore.whenStopped')}</option>
				<option value="never">{app.t('display.restore.never')}</option>
			</select>
		</label>
		<label class="check">
			<input type="checkbox" checked={lock.applyAtLaunch} onchange={(e) => updateLock({ applyAtLaunch: (e.target as HTMLInputElement).checked })} />
			<span>{app.t('display.applyAtLaunch')}</span>
		</label>
		{#if isWindows && display?.hdr?.supported}
			<label>
				<span>{app.t('display.hdrLock')}</span>
				<select
					value={lock.hdr === null ? 'leave' : lock.hdr ? 'on' : 'off'}
					onchange={(e) => {
						const v = (e.target as HTMLSelectElement).value;
						updateLock({ hdr: v === 'leave' ? null : v === 'on' });
					}}
				>
					<option value="leave">{app.t('display.hdr.leave')}</option>
					<option value="off">{app.t('display.hdr.off')}</option>
					<option value="on">{app.t('display.hdr.on')}</option>
				</select>
			</label>
		{/if}
	{/if}
	{#if isWindows}
		<label class="check">
			<input type="checkbox" checked={autostart} onchange={toggleAutostart} />
			<span>{app.t('display.autostart')}</span>
		</label>
		<small class="faint">{app.t('display.autostartHint')}</small>
	{/if}
</section>

{#if isWindows}
	<section class="card form">
		<div class="row">
			<h2>{app.t('display.windows')}</h2>
			<span class="spacer"></span>
			<button class="primary" onclick={fixAll} disabled={!unfixed}>{app.t('display.fixAll', { n: unfixed })}</button>
		</div>
		<p class="muted small">{app.t('display.windowsHint')}</p>
		{#each checks as check (check.id)}
			<div class="check-row">
				<div class="grow">
					<strong>{app.t(`check.${check.id}`)}</strong>
					<div class="faint small">{app.t(`check.${check.id}.why`)}</div>
				</div>
				<span class="pill" class:ok={check.state === check.recommended} class:warn={check.state !== check.recommended}>
					{app.t(`state.${check.state}`)}
				</span>
				{#if check.fixable}
					<button class="small" onclick={() => fix(check, check.state === 'on' ? 'off' : 'on')}>
						{check.state === 'on' ? app.t('common.turnOff') : app.t('common.turnOn')}
					</button>
				{/if}
			</div>
		{/each}
		<small class="faint">{app.t('display.windowsManual')}</small>
	</section>
{/if}

<section class="card form">
	<h2>{app.t('display.signal')}</h2>
	<p class="muted small">{app.t('formats.intro')}</p>
	<label>
		<span>{app.t('formats.maxHeight')}</span>
		<select bind:value={app.settings.native.formats.video.maxHeight} onchange={savePlayback}>
			{#each [0, 2160, 1440, 1080, 720, 480] as h}<option value={h}>{h === 0 ? app.t('formats.noLimit') : h === 2160 ? '2160p (4K)' : `${h}p`}</option>{/each}
		</select>
	</label>
	<label>
		<span>{app.t('formats.range')}</span>
		<select bind:value={app.settings.native.formats.video.range} onchange={savePlayback}>
			{#each ['auto', 'sdr', 'hdr10', 'hdr10plus', 'dolbyvision'] as r}<option value={r}>{app.t(`formats.range.${r}`)}</option>{/each}
		</select>
		<small class="faint">{app.t(`formats.rangeHint.${app.settings.native.formats.video.range}`)}</small>
	</label>
	<fieldset>
		<legend>{app.t('formats.codecs')}</legend>
		{#each VIDEO_CODECS as c}
			<label class="check inline">
				<input
					type="checkbox"
					checked={codecOn(c)}
					disabled={codecOn(c) && activeCodecs().length === 1}
					onchange={() => toggleCodec(c)}
				/>
				<span>{app.t(`formats.codec.${c}`)}</span>
			</label>
		{/each}
		<small class="faint">{app.t('formats.codecsHint')}</small>
	</fieldset>
	<label>
		<span>{app.t('formats.audio')}</span>
		<select bind:value={app.settings.native.formats.audio.format} onchange={savePlayback}>
			{#each ['auto', 'stereo', '5.1', '7.1', 'atmos'] as a}<option value={a}>{app.t(`formats.audio.${a}`)}</option>{/each}
		</select>
		<small class="faint">{app.t(`formats.audioHint.${app.settings.native.formats.audio.format}`)}</small>
	</label>
	{#if app.settings.native.formats.audio.format !== 'auto' && app.settings.native.formats.audio.format !== 'stereo'}
		<small class="faint">{app.t(app.info.platform === 'windows' ? 'formats.speakersWindows' : 'formats.speakersMac')}</small>
	{/if}
	<small class="faint">{app.t('formats.reload')}</small>
	<small class="faint">{app.t('display.noExclusive')}</small>
</section>

<section class="card form">
	<h2>{app.t('display.probe')}</h2>
	<p class="muted small">{app.t('display.probeHint')}</p>
	<div class="row">
		<select bind:value={probeService}>
			{#each app.enabled as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
		</select>
		<button onclick={runProbe} disabled={probing || !app.enabled.length}>{probing ? app.t('common.loading') : app.t('display.probeRun')}</button>
	</div>
	{#if probe}
		<div class="probe">
			<div><strong>{app.t('display.probeDrm')}</strong>
				{#each Object.entries(probe.result.drm) as [name, ok]}<span class="pill" class:ok={ok}>{ok ? '✓' : '✗'} {app.t(`drm.${name}`)}</span>{/each}
			</div>
			<div><strong>{app.t('display.probeCodecs')}</strong>
				{#each Object.entries(probe.result.codecs) as [name, ok]}<span class="pill" class:ok={ok}>{ok ? '✓' : '✗'} {app.t(`codec.${name}`)}</span>{/each}
			</div>
			<div><strong>{app.t('display.probeScreen')}</strong>
				<span class="pill" class:warn={probe.result.hdrScreen}>{probe.result.hdrScreen ? app.t('display.probeHdrYes') : app.t('display.probeHdrNo')}</span>
				{#if probe.result.filters.active}<span class="pill ok">{app.t('formats.probeActive')}</span>{/if}
			</div>
			<small class="faint">{probe.result.userAgent}</small>
		</div>
	{/if}
</section>

<section class="card form">
	<div class="row">
		<h2>{app.t('display.log')}</h2>
		<span class="spacer"></span>
		<button class="small" onclick={() => api.clearDisplayEvents().then(() => (app.displayEvents = []))} disabled={!events.length}>{app.t('common.clear')}</button>
	</div>
	<p class="muted small">{app.t('display.logHint')}</p>
	{#if !events.length}
		<p class="faint">{app.t('display.logEmpty')}</p>
	{:else}
		<table>
			<tbody>
				{#each events as e (e.at + e.cause + e.to)}
					<tr>
						<td class="faint small nowrap">{when(e.at)}</td>
						<td class="small">
							{e.from} → <strong>{e.to}</strong>
							{#if e.hdrFrom !== e.hdrTo && e.hdrTo !== null}<span class="pill warn">HDR {e.hdrTo ? app.t('common.on') : app.t('common.off')}</span>{/if}
						</td>
						<td class="small">
							{#if e.duringPlayback}<span class="pill bad">{app.t('display.duringPlayback', { service: app.provider(e.provider)?.name ? `· ${app.provider(e.provider)?.name}` : '' })}</span>{/if}
						</td>
						<td class="small muted">{app.t(`display.cause.${e.cause}`)}</td>
					</tr>
				{/each}
			</tbody>
		</table>
	{/if}
</section>

<style>
	.intro {
		max-width: 820px;
	}
	section {
		margin-bottom: 18px;
		max-width: 820px;
	}
	.form {
		display: flex;
		flex-direction: column;
		gap: 12px;
	}
	label {
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	label > span {
		color: var(--fg-2);
		font-size: 13px;
	}
	label.check {
		flex-direction: row;
		align-items: center;
		gap: 10px;
	}
	label.check > span {
		color: var(--fg);
		font-size: 14px;
	}
	.two {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: 12px;
	}
	.now {
		display: flex;
		gap: 10px;
		align-items: center;
	}
	.exact {
		margin: 10px 0 6px;
	}
	.exact input {
		width: 100px;
	}
	summary {
		cursor: pointer;
		color: var(--fg-2);
	}
	.small {
		font-size: 12px;
	}
	button.small {
		padding: 4px 10px;
	}
	.msg {
		max-width: 820px;
		padding: 10px 14px;
		border-radius: 10px;
		margin-bottom: 14px;
		display: flex;
		align-items: center;
		gap: 12px;
	}
	.msg.ok {
		background: #12382b;
		border: 1px solid #1f5c45;
	}
	.msg.error {
		background: #3a1717;
		border: 1px solid #6b2b2b;
	}
	.check-row {
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 8px 0;
		border-top: 1px solid var(--line);
	}
	.grow {
		flex: 1;
	}
	table {
		width: 100%;
		border-collapse: collapse;
	}
	td {
		padding: 7px 6px;
		border-top: 1px solid var(--line);
	}
	.probe {
		display: flex;
		flex-direction: column;
		gap: 10px;
	}
	.probe div {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
		align-items: center;
	}
	.probe strong {
		min-width: 150px;
	}
	.nowrap {
		white-space: nowrap;
	}
	fieldset {
		border: 1px solid var(--line);
		border-radius: 8px;
		padding: 8px 12px 10px;
		display: flex;
		flex-wrap: wrap;
		gap: 4px 16px;
		align-items: center;
	}
	legend {
		font-size: 13px;
		color: var(--fg-2);
		padding: 0 4px;
	}
	.inline {
		display: inline-flex;
	}
	fieldset small {
		flex-basis: 100%;
	}
</style>
