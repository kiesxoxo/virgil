<script lang="ts">
	import type { Snippet } from 'svelte';
	import { search } from '../search.svelte.ts';
	import LibraryTabs from './LibraryTabs.svelte';
	import SearchField from './SearchField.svelte';

	// The library's sticky controls: which library (tablets) or the search field (wide screens), the
	// view keys, the sort words, and a list's column heads under them.
	let {
		placeholder,
		count = null,
		controls,
		order,
		heads
	}: { placeholder: string; count?: number | null; controls: Snippet; order: Snippet; heads?: Snippet } = $props();

	// A new search starts at the top of its results, not wherever the old list was scrolled to.
	let seen = search.query;
	$effect(() => {
		const query = search.query;
		if (query === seen) return;
		seen = query;
		scrollTo({ top: 0, behavior: 'instant' });
	});
</script>

<div class="top-safe sticky z-20 border-y border-line bg-bg max-md:fixed max-md:top-auto max-md:inset-x-0 max-md:border-b-0 max-md:above-player max-md:flex">
	<div class="flex h-11 max-md:order-2 max-md:shrink-0">
		<LibraryTabs />
		<SearchField {placeholder} />
		{#if count !== null}
			<span class="label grid place-items-center border-l border-line px-3 text-[11px] text-muted max-lg:hidden">{count.toLocaleString()}</span>
		{/if}
		{@render controls()}
	</div>
	<div class="flex h-9 items-stretch gap-3.5 border-t border-line px-3 max-md:order-1 max-md:h-11 max-md:min-w-0 max-md:flex-1 max-md:overflow-x-auto max-md:border-t-0 max-md:px-2 max-md:[scrollbar-width:none]" data-swipe>
		{@render order()}
	</div>
	{@render heads?.()}
</div>
