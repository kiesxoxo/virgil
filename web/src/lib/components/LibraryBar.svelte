<script lang="ts" generics="K extends string">
	import { ArrowDown, ArrowUp, ChevronDown } from '@lucide/svelte';
	import type { Snippet } from 'svelte';
	import { search } from '../search.svelte.ts';

	let { controls, options, sort, onsort, heads }: {
		controls: Snippet;
		options: { key: K; label: string }[];
		sort: { key: K; desc: boolean };
		onsort: (key: K) => void;
		heads?: Snippet;
	} = $props();

	let selected = $derived(options.find((o) => o.key === sort.key));
	let Direction = $derived(sort.desc ? ArrowDown : ArrowUp);

	// A new search starts at the top of its results, not wherever the old list was scrolled to.
	let seen = search.query;
	$effect(() => {
		const query = search.query;
		if (query === seen) return;
		seen = query;
		scrollTo({ top: 0, behavior: 'instant' });
	});
</script>

<div class="library-bar top-safe sticky z-20 border-line bg-bg md:border-y max-md:fixed max-md:top-auto max-md:inset-x-0 max-md:above-player max-md:border-t">
	<div class="flex h-[calc(var(--libbar)-2px)] max-md:h-[calc(var(--libbar)-1px)] items-center justify-between gap-2 pl-(--gutter) max-md:pl-2 max-md:gap-0">
		<div class="flex min-w-0 items-center self-stretch max-md:flex-1">
			<span class="label mr-4 text-[10px] text-muted max-md:hidden">Sort by</span>
			<label class="label relative flex h-full min-w-0 items-center gap-1 px-2 text-[11px] max-md:flex-1 max-md:justify-between max-[370px]:px-0 max-[370px]:text-[10px]">
				<span class="truncate">{selected?.label}</span>
				<ChevronDown class="size-4 shrink-0 text-muted max-[350px]:hidden" />
				<select
					class="absolute inset-0 w-full cursor-pointer opacity-0"
					aria-label="Sort by"
					value={sort.key}
					onchange={(e) => onsort(e.currentTarget.value as K)}
				>
					{#each options as option (option.key)}
						<option value={option.key}>{option.label}</option>
					{/each}
				</select>
			</label>
			<button
				type="button"
				class="press grid h-full w-11 shrink-0 place-items-center border-l border-line md:border-r hover:bg-surface"
				aria-label={sort.desc ? 'Sort ascending' : 'Sort descending'}
				title={sort.desc ? 'Sort ascending' : 'Sort descending'}
				onclick={() => onsort(sort.key)}
			>
				<Direction class="size-[18px]" />
			</button>
		</div>
		{@render controls()}
	</div>
	{@render heads?.()}
</div>

<style>
	label:has(select:focus-visible) {
		outline: 2px solid var(--accent);
	}
</style>
