<script lang="ts">
	import { app } from '../lib/app.svelte';
	import ProviderIcon from './ProviderIcon.svelte';

	const items = $derived(
		Object.values(app.library.items)
			.sort((a, b) => b.updatedAt - a.updatedAt)
	);
	const watchedMinutes = $derived(Math.round(app.library.sessions.reduce((sum, s) => sum + s.seconds, 0) / 60));

	function when(ms: number) {
		return new Date(ms).toLocaleString(app.lang, { dateStyle: 'medium', timeStyle: 'short' });
	}

	let confirming = $state(false);
	async function clear() {
		if (!confirming) {
			confirming = true;
			setTimeout(() => (confirming = false), 5000);
			return;
		}
		confirming = false;
		await app.clearHistory();
	}
</script>

<div class="page">
	<div class="row">
		<h1>{app.t('history.title')}</h1>
		<span class="spacer"></span>
		<button onclick={clear} disabled={!items.length} class:danger={confirming}>
			{confirming ? app.t('history.clearConfirm') : app.t('history.clear')}
		</button>
	</div>
	<p class="muted">{app.t('history.summary', { n: items.length, minutes: watchedMinutes })}</p>

	{#if !items.length}
		<p class="muted">{app.t('history.empty')}</p>
	{:else}
		<table>
			<tbody>
				{#each items as item (item.key)}
					{@const provider = app.provider(item.providerId)}
					<tr class:hidden={item.hidden}>
						<td class="svc">{#if provider}<ProviderIcon {provider} size={20} />{/if}</td>
						<td>
							<button class="link" onclick={() => app.openItem(item)}>{item.title}</button>
							<div class="faint small">
								{[item.episodeLabel, item.episodeTitle].filter(Boolean).join(' · ')}
								{#if item.kind === 'live'}{app.t('kind.live')}{/if}
							</div>
						</td>
						<td class="small muted">
							{#if item.finished}{app.t('history.finished')}{:else if item.progress != null}{Math.round(item.progress * 100)} %{/if}
						</td>
						<td class="small faint">{when(item.updatedAt)}</td>
						<td>
							{#if !item.hidden}<button class="ghost small" onclick={() => app.hideItem(item)}>{app.t('cw.remove')}</button>{/if}
						</td>
					</tr>
				{/each}
			</tbody>
		</table>
	{/if}
</div>

<style>
	table {
		width: 100%;
		border-collapse: collapse;
		margin-top: 16px;
	}
	td {
		padding: 9px 8px;
		border-bottom: 1px solid var(--line);
		vertical-align: middle;
	}
	.svc {
		width: 34px;
	}
	.small {
		font-size: 12px;
	}
	.link {
		all: unset;
		cursor: pointer;
		font-weight: 600;
	}
	.link:hover {
		text-decoration: underline;
	}
	.danger {
		border-color: var(--bad);
		color: var(--bad);
	}
	tr.hidden {
		opacity: 0.5;
	}
</style>
