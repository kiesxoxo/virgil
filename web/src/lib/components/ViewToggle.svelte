<script lang="ts">
	import { Image, ImageOff, LayoutGrid, List } from '@lucide/svelte';
	import type { View } from '../stored.ts';

	let { view = $bindable(), art = $bindable() }: { view: View; art: boolean } = $props();

	const options = [
		{ id: 'grid', label: 'Grid', icon: LayoutGrid },
		{ id: 'list', label: 'List', icon: List }
	] as const;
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
		{#each options as option (option.id)}
			<button
				type="button"
				class="press label flex w-11 items-center justify-center gap-2 border-l border-line text-[11px] md:w-auto md:px-4 {view === option.id ? 'bg-fg text-bg' : 'text-muted hover:text-fg'}"
				aria-pressed={view === option.id}
				aria-label="{option.label} view"
				title="{option.label} view"
				onclick={() => (view = option.id)}
			>
				<option.icon class="size-[18px]" />
				<span class="max-md:hidden">{option.label}</span>
			</button>
		{/each}
	</div>
</div>
