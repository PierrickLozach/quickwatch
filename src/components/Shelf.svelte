<script lang="ts">
	import type { Snippet } from 'svelte';

	let { title, subtitle = '', action, children }: { title: string; subtitle?: string; action?: Snippet; children: Snippet } = $props();
	let track: HTMLDivElement | undefined = $state();

	function scroll(direction: number) {
		track?.scrollBy({ left: direction * track.clientWidth * 0.8, behavior: 'smooth' });
	}
</script>

<section>
	<header class="row">
		<div>
			<h2>{title}</h2>
			{#if subtitle}<div class="muted sub">{subtitle}</div>{/if}
		</div>
		<span class="spacer"></span>
		{#if action}{@render action()}{/if}
		<button class="ghost arrow" onclick={() => scroll(-1)} aria-label="‹">‹</button>
		<button class="ghost arrow" onclick={() => scroll(1)} aria-label="›">›</button>
	</header>
	<div class="track" bind:this={track}>
		{@render children()}
	</div>
</section>

<style>
	section {
		margin-bottom: 34px;
	}
	header {
		margin-bottom: 12px;
	}
	.sub {
		font-size: 12px;
		margin-top: 3px;
	}
	.arrow {
		font-size: 18px;
		padding: 2px 10px;
		color: var(--fg-2);
	}
	.track {
		display: flex;
		gap: 16px;
		overflow-x: auto;
		padding: 4px 2px 10px;
		scroll-snap-type: x proximity;
	}
	.track > :global(*) {
		scroll-snap-align: start;
	}
</style>
