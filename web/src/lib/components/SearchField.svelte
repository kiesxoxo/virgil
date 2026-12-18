<script lang="ts">
	import { Search, X } from '@lucide/svelte';
	import { search } from '../search.svelte.ts';

	// Wide screens: the library's search field, in the controls row. Phones search from the bottom bar.
	let { placeholder }: { placeholder: string } = $props();
</script>

<label class="relative ml-auto block h-11 w-2/5 max-w-[26rem] border border-line bg-surface focus-within:border-fg max-lg:hidden">
	<Search class="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted" />
	<input
		type="search"
		aria-label={placeholder}
		aria-keyshortcuts="/"
		bind:value={search.query}
		{@attach search.register}
		{placeholder}
		autocomplete="off"
		spellcheck="false"
		class="size-full bg-transparent pr-10 pl-10 text-sm placeholder:text-muted focus:outline-none [&::-webkit-search-cancel-button]:hidden"
	/>
	{#if search.query}
		<button
			type="button"
			class="press absolute inset-y-0 right-0 grid w-11 place-items-center text-muted"
			aria-label="Clear search"
			onclick={() => search.clear()}
		>
			<X class="size-4" />
		</button>
	{:else}
		<kbd class="pointer-events-none absolute top-1/2 right-3 -translate-y-1/2 border border-line bg-bg px-1.5 py-0.5 font-mono text-[11px] text-muted" aria-hidden="true">/</kbd>
	{/if}
</label>
