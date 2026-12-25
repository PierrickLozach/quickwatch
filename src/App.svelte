<script lang="ts">
	import { onMount } from 'svelte';
	import { app } from './lib/app.svelte';
	import Sidebar from './components/Sidebar.svelte';
	import Home from './components/Home.svelte';
	import SearchView from './components/SearchView.svelte';
	import ProviderView from './components/ProviderView.svelte';
	import Settings from './components/Settings.svelte';
	import History from './components/History.svelte';
	import Community from './components/Community.svelte';
	import Sources from './components/Sources.svelte';
	import Player from './components/Player.svelte';
	import Onboarding from './components/Onboarding.svelte';
	import CommandPalette from './components/CommandPalette.svelte';
	import UpdateBanner from './components/UpdateBanner.svelte';

	let palette = $state(false);

	onMount(() => {
		app.init().catch((error) => {
			console.error(error);
			app.notify(String(error), 'error');
			app.ready = true;
		});
		const onKey = (event: KeyboardEvent) => {
			const mod = event.metaKey || event.ctrlKey;
			if (mod && (event.key === 'k' || event.key === 'f')) {
				event.preventDefault();
				palette = true;
			} else if (event.key === 'Escape' && palette) {
				palette = false;
			}
		};
		window.addEventListener('keydown', onKey);
		return () => window.removeEventListener('keydown', onKey);
	});

	$effect(() => {
		document.documentElement.lang = app.lang;
	});

	$effect(() => {
		app.setOverlay(palette);
	});
</script>

{#if !app.ready}
	<div class="splash"><img src="/icon.png" alt="" width="72" height="72" /></div>
{:else if app.view.name === 'onboarding'}
	<Onboarding />
{:else}
	<div class="shell">
		<Sidebar onsearch={() => (palette = true)} />
		<main>
			{#if app.view.name === 'home'}
				<Home />
			{:else if app.view.name === 'search'}
				<SearchView query={app.view.query} />
			{:else if app.view.name === 'provider'}
				<ProviderView id={app.view.id} />
			{:else if app.view.name === 'settings'}
				<Settings tab={app.view.tab} />
			{:else if app.view.name === 'history'}
				<History />
			{:else if app.view.name === 'community'}
				<Community />
			{:else if app.view.name === 'sources'}
				<Sources />
			{:else if app.view.name === 'player'}
				{#key app.view.url + (app.view.local?.path ?? '')}
					<Player {...app.view} />
				{/key}
			{/if}
		</main>
	</div>
	<UpdateBanner />
{/if}

{#if palette}
	<CommandPalette onclose={() => (palette = false)} />
{/if}

{#if app.toast}
	<div class="toast {app.toast.kind}" role="status">{app.toast.text}</div>
{/if}

<style>
	.splash {
		height: 100%;
		display: grid;
		place-items: center;
	}
	.shell {
		display: grid;
		grid-template-columns: var(--sidebar) 1fr;
		height: 100%;
	}
	main {
		min-width: 0;
		height: 100%;
		overflow: hidden;
		position: relative;
	}
	.toast {
		position: fixed;
		left: 50%;
		bottom: 22px;
		transform: translateX(-50%);
		background: var(--bg-3);
		border: 1px solid var(--line);
		padding: 10px 16px;
		border-radius: 10px;
		max-width: 70%;
		box-shadow: 0 8px 30px #0008;
		z-index: 50;
	}
	.toast.error {
		border-color: #6b2b2b;
	}
</style>
