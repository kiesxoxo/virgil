<script lang="ts" generics="V extends AlbumView">
	import { Image, ImageOff, LayoutGrid, List, SlidersVertical } from '@lucide/svelte';
	import type { AlbumView } from '../stored.ts';

	let { view = $bindable(), art = $bindable(), tuner = false }: { view: V; art: boolean; tuner?: boolean } = $props();

	const options = [
		{ id: 'grid', label: 'Grid', icon: LayoutGrid },
		{ id: 'list', label: 'List', icon: List },
		{ id: 'tuner', label: 'Tuner', icon: SlidersVertical }
	] as const;
	let shown = $derived(tuner ? options : options.slice(0, 2));
</script>

<div class="flex shrink-0 items-stretch self-stretch">
	{#if view === 'list'}
		<button
			type="button"
			class="press grid w-11 place-items-center border-l border-line hover:bg-surface"
			aria-pressed={art}
			aria-label={art ? 'Hide artwork' : 'Show artwork'}
			title={art ? 'Hide artwork' : 'Show artwork'}
			onclick={() => (art = !art)}
		>
			{#if art}<Image class="size-[18px]" />{:else}<ImageOff class="size-[18px]" />{/if}
		</button>
	{/if}
	<div class="flex">
		{#each shown as option (option.id)}
			<button
				type="button"
				class="press label flex w-11 items-center justify-center gap-2 border-l border-line text-[11px] md:w-auto md:px-4 {view === option.id ? 'bg-fg text-bg' : 'text-muted hover:text-fg'}"
				aria-pressed={view === option.id}
				aria-label="{option.label} view"
				title="{option.label} view"
				onclick={() => (view = option.id as V)}
			>
				<option.icon class="size-[18px]" />
				<span class="max-md:hidden">{option.label}</span>
			</button>
		{/each}
	</div>
</div>
