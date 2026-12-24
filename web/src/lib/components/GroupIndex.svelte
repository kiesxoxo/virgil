<script lang="ts">
	import { ListEnd, Play } from '@lucide/svelte';
	import { queue } from '../queue.ts';
	import { NO_GENRE, totals as sum, type Group } from '../browse.ts';
	import { TILE, fold, plural, span } from '../format.ts';
	import { library } from '../library.svelte.ts';
	import { contextMenu, type MenuItem } from '../menu.svelte.ts';
	import { search } from '../search.svelte.ts';
	import { isBoolean, isView, store, stored, type View } from '../stored.ts';
	import { coverGrid } from '../virtual.ts';
	import { Rows } from '../virtual.svelte.ts';
	import CatalogSearch from './CatalogSearch.svelte';
	import ColumnHeads from './ColumnHeads.svelte';
	import GroupArt from './GroupArt.svelte';
	import LibraryBar from './LibraryBar.svelte';
	import LibraryPlaceholder from './LibraryPlaceholder.svelte';
	import Masthead from './Masthead.svelte';
	import Menu from './Menu.svelte';
	import ViewToggle from './ViewToggle.svelte';

	// The Artists and Genres pages: search, sort, and a grid of cards or a list.
	let { kind, groups, title }: { kind: 'artist' | 'genre'; groups: Group[]; title: string } = $props();

	type SortKey = 'name' | 'albums' | 'tracks' | 'length';
	const sortKeys: SortKey[] = ['name', 'albums', 'tracks', 'length'];
	const columns: { key: SortKey; label: string; numeric?: boolean }[] = [
		{ key: 'name', label: 'Name' },
		{ key: 'albums', label: 'Albums', numeric: true },
		{ key: 'tracks', label: 'Songs', numeric: true },
		{ key: 'length', label: 'Length', numeric: true }
	];
	/** Width at which the list switches from stacked rows to columns. */
	const COLUMNS_MIN_WIDTH = 560;
	const listColumns = (art: boolean) => `${art ? '3.5rem ' : ''}minmax(0,1fr) 4.5rem 4.5rem 6.5rem`;

	// The component is made afresh for each page, so reading `kind` once is fine.
	// svelte-ignore state_referenced_locally
	const prefix = kind;
	let sort = $state(
		stored<{ key: SortKey; desc: boolean }>(
			`${prefix}Sort`,
			(v): v is { key: SortKey; desc: boolean } =>
				sortKeys.includes((v as { key: SortKey })?.key) && typeof (v as { desc: boolean }).desc === 'boolean',
			{ key: 'name', desc: false }
		)
	);
	let view = $state<View>(stored(`${prefix}View`, isView, 'grid'));
	let listArt = $state(stored(`${prefix}ListArt`, isBoolean, true));
	let contentWidth = $state(0);
	let wide = $derived(contentWidth >= COLUMNS_MIN_WIDTH);

	$effect(() => store({ [`${prefix}Sort`]: sort, [`${prefix}View`]: view, [`${prefix}ListArt`]: listArt }));

	function sortBy(key: SortKey) {
		sort = sort.key === key ? { key, desc: !sort.desc } : { key, desc: key !== 'name' };
	}

	// Songs and running time per group.
	let totals = $derived(new Map(groups.map((g) => [g.key, sum(g.albums)])));
	const stat = (g: Group, key: 'tracks' | 'seconds') => totals.get(g.key)?.[key] ?? 0;

	let shown = $derived.by(() => {
		const terms = fold(search.query).split(/\s+/).filter(Boolean);
		let list = terms.length ? groups.filter((g) => terms.every((t) => g.key.includes(t))) : groups;
		// Groups arrive A–Z; "No genre" stays last whatever the order.
		const last = list.filter((g) => g.key === NO_GENRE);
		list = list.filter((g) => g.key !== NO_GENRE);
		if (sort.key === 'albums') list = list.toSorted((a, b) => a.albums.length - b.albums.length);
		else if (sort.key === 'tracks') list = list.toSorted((a, b) => stat(a, 'tracks') - stat(b, 'tracks'));
		else if (sort.key === 'length') list = list.toSorted((a, b) => stat(a, 'seconds') - stat(b, 'seconds'));
		if (sort.desc) list = list.toReversed();
		return [...list, ...last];
	});

	// Window-scrolled and virtual, as the albums are: only rows near the viewport exist in the DOM.
	const rows: Rows = new Rows(() => ({ count: shown.length, columns: perRow, rowHeight, overscan: view === 'list' ? 4 : 3 }));
	let layout = $derived(coverGrid(rows.width, kind));
	let cols: number = $derived(layout.columns);
	let tile = $derived(layout.tile);
	let rowHeight = $derived(view === 'list' ? (listArt ? 56 : wide ? 44 : 52) : tile + 80);
	let perRow = $derived(view === 'list' ? 1 : cols);
	let visible = $derived(rows.ready ? shown.slice(rows.first * perRow, rows.last * perRow) : []);

	const href = (g: Group) => `/${kind}/${encodeURIComponent(g.name)}`;
	const ids = (g: Group) => g.albums.map((a) => a.id);
	const items = (g: Group): MenuItem[] => [
		{ label: 'Play', icon: Play, run: () => queue.playAlbums(ids(g)) },
		{ label: 'Add to end of queue', icon: ListEnd, run: () => queue.albumsLast(ids(g)) }
	];
	const header = (g: Group) => ({ title: g.name, subtitle: plural(g.albums.length, 'album') });
</script>

<svelte:head><title>{title} · Virgil</title></svelte:head>

<div class="library-heading pt-safe">
	<Masthead word={kind === 'artist' ? 'ARTISTS' : 'GENRES'} placeholder="Search {title.toLowerCase()}" count={library.loaded ? shown.length : null} />
</div>

<LibraryBar options={columns} {sort} onsort={sortBy}>
	{#snippet controls()}
		<ViewToggle bind:view bind:art={listArt} />
	{/snippet}
	{#snippet heads()}
		{#if view === 'list' && wide && shown.length}
			<ColumnHeads {columns} template={listColumns(listArt)} art={listArt} {sort} onsort={sortBy} />
		{/if}
	{/snippet}
</LibraryBar>

<div bind:clientWidth={contentWidth}>
	{#if !library.loaded}
		<LibraryPlaceholder {kind} />
	{:else if shown.length === 0}
		<p class="label mt-12 px-3 text-center text-[11px] text-muted">
			{search.query ? `No ${title.toLowerCase()} match “${search.query}”` : `No ${title.toLowerCase()} yet`}
		</p>
	{:else if view === 'list'}
		<div role="table" aria-label={title} aria-rowcount={shown.length} class="relative" style:height="{shown.length * rowHeight}px" {@attach rows.attach}>
			{#each visible as group, i (group.key)}
				{const none = $derived(group.key === NO_GENRE)}
				<div
					role="row"
					aria-rowindex={rows.first + i + 1}
					class="absolute inset-x-0 top-0 flex items-stretch border-b border-line hover:bg-surface"
					style:height="{rowHeight}px"
					style:transform="translateY({(rows.first + i) * rowHeight}px)"
					{@attach contextMenu(() => items(group), () => header(group))}
				>
					<a
						href={href(group)}
						class="min-w-0 flex-1 {listArt ? '' : 'pl-3'} {wide ? 'grid items-center gap-x-4' : 'flex items-center gap-3'}"
						style:grid-template-columns={wide ? listColumns(listArt) : undefined}
					>
						{#if listArt}
							<GroupArt {group} {kind} class="h-full shrink-0" />
						{/if}
						{#if wide}
							<span role="cell" class="font-semibold truncate text-[14px] {none ? 'text-muted' : ''}">{group.name}</span>
							<span role="cell" class="label text-right text-[11px] text-muted">{group.albums.length.toLocaleString()}</span>
							<span role="cell" class="label text-right text-[11px] text-muted">{stat(group, 'tracks').toLocaleString()}</span>
							<span role="cell" class="label text-right text-[11px] text-muted">{span(stat(group, 'seconds'))}</span>
						{:else}
							<span role="cell" class="min-w-0 flex-1">
								<span class="font-semibold block truncate text-[14px] leading-[18px] {none ? 'text-muted' : ''}">{group.name}</span>
								<span class="block truncate text-xs leading-4 text-muted">
									{plural(group.albums.length, 'album')} · {plural(stat(group, 'tracks'), 'song')}
								</span>
							</span>
							<span role="cell" class="label shrink-0 text-[11px] text-muted">{span(stat(group, 'seconds'))}</span>
						{/if}
					</a>
					<div role="cell" class="flex shrink-0">
						<Menu items={() => items(group)} header={header(group)} />
					</div>
				</div>
			{/each}
		</div>
	{:else}
		<ul class="gallery relative" style:height="{Math.max(0, Math.ceil(shown.length / cols) * rowHeight)}px" {@attach rows.attach}>
			{#each visible as group, i (group.key)}
				{const index = $derived(rows.first * cols + i)}
				<li
					class="absolute top-0 left-0"
					style:width="{tile}px"
					style:height="{rowHeight}px"
					style:transform="translate({layout.x(index)}px, {Math.floor(index / cols) * rowHeight}px)"
					{@attach contextMenu(() => items(group), () => header(group))}
				>
					<a href={href(group)} class="block">
						<div class="sleeve"><GroupArt {group} {kind} size={TILE} /></div>
						<div class="mt-2.5 max-md:px-2.5">
							<div class="record-title {group.key === NO_GENRE ? 'text-muted' : ''}">{group.name}</div>
							<div class="mt-0.5 truncate text-[13px] leading-[18px] text-muted">{plural(group.albums.length, 'album')}</div>
						</div>
					</a>
				</li>
			{/each}
		</ul>
	{/if}

	<!-- After the library's own results: what isn't here comes second. -->
	{#if kind === 'artist'}
		<CatalogSearch query={search.query} />
	{/if}
</div>
