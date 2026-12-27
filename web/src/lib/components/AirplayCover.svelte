<script lang="ts">
	import { Airplay } from '@lucide/svelte';
	import { hub } from '../hub.svelte.ts';

	let { class: cls }: { class: string } = $props();
	let art = $derived(hub.source.airplay?.art);
	let failed = $state<string | null>(null);
</script>

<div class="relative grid shrink-0 place-items-center bg-surface text-info {cls}">
	<Airplay class="size-1/3" strokeWidth={1.5} />
	{#if art && failed !== art}
		{#key art}
			<img class="absolute inset-0 size-full object-cover" src="/api/airplay/art/{art}" alt="" onerror={() => failed = art ?? null} />
		{/key}
	{/if}
</div>
