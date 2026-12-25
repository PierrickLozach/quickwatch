<script lang="ts">
	import { api } from '../lib/api';
	import { app } from '../lib/app.svelte';

	const status = $derived(app.update);
	let dismissed = $state(false);
</script>

{#if status && !dismissed && (status.phase === 'installed' || status.phase === 'ready')}
	<div class="banner" role="status">
		<span>✨ {app.t('update.ready', { version: status.available ?? '' })}</span>
		<span class="faint">{status.phase === 'ready' ? app.t('update.readyWindows') : app.t('update.readyMac')}</span>
		<button
			class="primary"
			onclick={() =>
				api.updateRestart().catch((e) => app.notify(String(e) === 'playbackActive' ? app.t('update.notDuringPlayback') : String(e), 'error'))}
		>
			{app.t('update.restart')}
		</button>
		<button class="ghost" onclick={() => (dismissed = true)}>{app.t('update.later')}</button>
	</div>
{/if}

<style>
	.banner {
		position: fixed;
		right: 18px;
		bottom: 18px;
		display: flex;
		align-items: center;
		gap: 12px;
		background: var(--bg-3);
		border: 1px solid var(--line);
		padding: 10px 12px 10px 16px;
		border-radius: 12px;
		box-shadow: 0 10px 30px #0009;
		z-index: 30;
		font-size: 13px;
	}
</style>
