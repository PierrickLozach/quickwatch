<script lang="ts">
	import type { Provider } from '../lib/types';
	import { faviconUrl } from '../lib/providers';

	let { provider, size = 22 }: { provider: Provider; size?: number } = $props();
	let failed = $state(false);
</script>

<span class="icon" style="width:{size}px;height:{size}px;background:{provider.color};font-size:{Math.round(size * 0.38)}px">
	{#if !failed}
		<img src={faviconUrl(provider)} alt="" width={size} height={size} onerror={() => (failed = true)} />
	{:else}
		{provider.mark}
	{/if}
</span>

<style>
	.icon {
		display: inline-grid;
		place-items: center;
		border-radius: 6px;
		overflow: hidden;
		flex: none;
		color: white;
		font-weight: 800;
		letter-spacing: -0.04em;
	}
	img {
		width: 100%;
		height: 100%;
		object-fit: cover;
		background: white;
	}
</style>
