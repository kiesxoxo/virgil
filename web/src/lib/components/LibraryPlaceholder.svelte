<script lang="ts">
	import { coverGrid } from '../virtual.ts';

	let { kind }: { kind: 'album' | 'artist' | 'genre' } = $props();
	let width = $state(0);
	let layout = $derived(coverGrid(width, kind));
</script>

<div class="gallery grid justify-between" bind:clientWidth={width}
	style:grid-template-columns="repeat({layout.columns}, {layout.tile}px)" aria-hidden="true">
	{#each { length: layout.columns * 3 } as _, i (i)}
		<div class="relative mb-20 aspect-square bg-surface"></div>
	{/each}
</div>
