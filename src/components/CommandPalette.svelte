<script lang="ts">
	import { app } from '../lib/app.svelte';
	import { normalizeTitle } from '../lib/titles';
	import ProviderIcon from './ProviderIcon.svelte';

	let { onclose }: { onclose: () => void } = $props();
	let query = $state('');
	let selected = $state(0);
	let input: HTMLInputElement | undefined = $state();

	$effect(() => {
		input?.focus();
	});

	type Entry = { label: string; hint: string; run: () => void; icon?: string; providerId?: string };

	const entries = $derived.by<Entry[]>(() => {
		const q = normalizeTitle(query);
		const list: Entry[] = [];
		if (query.trim()) {
			list.push({ label: app.t('palette.searchAll', { query: query.trim() }), hint: app.t('palette.allServices'), icon: '⌕', run: () => app.go({ name: 'search', query: query.trim() }) });
		}
		for (const item of app.continueWatching) {
			if (!q || normalizeTitle(item.title).includes(q)) {
				list.push({ label: item.title, hint: app.t('palette.resume'), providerId: item.providerId, run: () => app.openItem(item) });
			}
		}
		for (const provider of app.enabled) {
			if (!q || normalizeTitle(provider.name).includes(q)) {
				list.push({ label: provider.name, hint: app.t('palette.open'), providerId: provider.id, run: () => app.openProvider(provider) });
			}
		}
		if (!q || normalizeTitle(app.t('nav.settings')).includes(q)) {
			list.push({ label: app.t('nav.settings'), hint: '', icon: '⚙', run: () => app.go({ name: 'settings' }) });
		}
		return list.slice(0, 12);
	});

	$effect(() => {
		void query;
		selected = 0;
	});

	function choose(entry: Entry | undefined) {
		if (!entry) return;
		onclose();
		entry.run();
	}

	function onKey(event: KeyboardEvent) {
		if (event.key === 'ArrowDown') {
			selected = Math.min(entries.length - 1, selected + 1);
			event.preventDefault();
		} else if (event.key === 'ArrowUp') {
			selected = Math.max(0, selected - 1);
			event.preventDefault();
		} else if (event.key === 'Enter') {
			choose(entries[selected]);
		} else if (event.key === 'Escape') {
			onclose();
		}
	}
</script>

<div class="backdrop" role="presentation" onclick={onclose}>
	<div class="palette" role="dialog" aria-modal="true" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={onKey}>
		<input bind:this={input} type="search" placeholder={app.t('search.placeholder')} bind:value={query} />
		<ul>
			{#each entries as entry, index}
				{@const provider = app.provider(entry.providerId)}
				<li>
					<button class:on={index === selected} onmouseenter={() => (selected = index)} onclick={() => choose(entry)}>
						{#if provider}<ProviderIcon {provider} size={18} />{:else}<span class="glyph">{entry.icon}</span>{/if}
						<span class="label">{entry.label}</span>
						<span class="faint">{entry.hint}</span>
					</button>
				</li>
			{/each}
		</ul>
	</div>
</div>

<style>
	.backdrop {
		position: fixed;
		inset: 0;
		background: #05060cb0;
		display: flex;
		justify-content: center;
		align-items: flex-start;
		padding-top: 12vh;
		z-index: 40;
	}
	.palette {
		width: min(620px, 90vw);
		background: var(--bg-2);
		border: 1px solid var(--line);
		border-radius: 14px;
		box-shadow: 0 30px 80px #000c;
		overflow: hidden;
	}
	input {
		width: 100%;
		border: 0;
		border-bottom: 1px solid var(--line);
		border-radius: 0;
		font-size: 18px;
		padding: 16px 18px;
		background: transparent;
	}
	ul {
		list-style: none;
		margin: 0;
		padding: 6px;
		max-height: 50vh;
		overflow-y: auto;
	}
	li button {
		width: 100%;
		display: flex;
		align-items: center;
		gap: 10px;
		text-align: left;
		background: transparent;
		border-color: transparent;
	}
	li button.on {
		background: var(--bg-3);
	}
	.label {
		flex: 1;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.glyph {
		width: 18px;
		text-align: center;
	}
</style>
