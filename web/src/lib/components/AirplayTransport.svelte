<script lang="ts">
	import { api } from '../api.ts';
	import { hub } from '../hub.svelte.ts';
	import Glyph from './Glyph.svelte';

	let { compact = false }: { compact?: boolean } = $props();
	let playing = $derived(hub.source.airplay?.playing);
	const cell = 'press grid flex-1 place-items-center border-l border-line';
</script>

{#if hub.source.airplay?.controls}
	<div class="flex {compact ? 'w-36 shrink-0 md:w-48' : 'h-16 border-y border-r border-line'}">
		<button type="button" class={cell} aria-label="Previous on AirPlay" onclick={() => api.airplay('previous')}>
			<Glyph name="previous" class={compact ? 'size-5' : 'size-6'} />
		</button>
		<button type="button" class="{cell} bg-accent text-accent-fg"
			aria-label={playing == null ? 'Play or pause AirPlay' : playing ? 'Pause AirPlay' : 'Play AirPlay'}
			onclick={() => api.airplay('toggle')}>
			<Glyph name={playing === false ? 'play' : 'pause'} class={compact ? 'size-6' : 'size-7'} />
		</button>
		<button type="button" class={cell} aria-label="Next on AirPlay" onclick={() => api.airplay('next')}>
			<Glyph name="next" class={compact ? 'size-5' : 'size-6'} />
		</button>
	</div>
{:else if !compact}
	<p class="py-2 text-center text-sm text-muted">Use the sending device to control playback.</p>
{/if}
