<script lang="ts">
	import { untrack } from 'svelte';
	import { albumHeader, albumItems } from '../actions.ts';
	import { queue } from '../queue.ts';
	import { TILE } from '../format.ts';
	import { coverGrid } from '../virtual.ts';
	import { hub } from '../hub.svelte.ts';
	import { library } from '../library.svelte.ts';
	import { contextMenu } from '../menu.svelte.ts';
	import type { Album } from '../types/Album.ts';
	import { Rows } from '../virtual.svelte.ts';
	import Cover from './Cover.svelte';
	import Equalizer from './Equalizer.svelte';
	import Glyph from './Glyph.svelte';

	/** `reveal`: the album to open on (in the middle of the screen in the view before). */
	let { albums, reveal = null }: { albums: Album[]; reveal?: string | null } = $props();

	// Up to two lines of title, artist and year, then space before the next row.
	const META = 80;
	const OVERSCAN = 3;

	const grid: Rows = new Rows(() => ({
		count: albums.length,
		columns: cols,
		rowHeight,
		overscan: OVERSCAN,
		// Its row in the middle of the screen.
		reveal: reveal ? { index: untrack(() => albums.findIndex((a) => a.id === reveal)), height: tile } : null
	}));

	let layout = $derived(coverGrid(grid.width, 'album'));
	let cols: number = $derived(layout.columns);
	let tile = $derived(layout.tile);
	let rowHeight = $derived(tile + META);
	let rows = $derived(Math.ceil(albums.length / cols));
	let visible = $derived(grid.ready ? albums.slice(grid.first * cols, grid.last * cols) : []);
</script>

<div {@attach grid.attach} class="gallery relative" style:height="{Math.max(0, rows * rowHeight)}px">
	{#each visible as album, i (album.id)}
		{const index = $derived(grid.first * cols + i)}
		{const versions = $derived(library.versions(album.id))}
		<div
			class="group absolute top-0 left-0"
			data-album={album.id}
			style:width="{tile}px"
			style:height="{rowHeight}px"
			style:transform="translate({layout.x(index)}px, {Math.floor(index / cols) * rowHeight}px)"
			{@attach contextMenu(
				() => albumItems(album),
				() => albumHeader(album)
			)}
		>
			<a href="/album/{album.id}" class="block" title="{album.title} — {album.artist}">
				<div class="sleeve relative">
					<Cover art={album.art} size={TILE} />
					{#if !hub.external && versions.some((a) => a.id === hub.current?.albumId)}
						<span class="absolute bottom-0 left-0 grid size-8 place-items-center bg-black [&>span]:text-(--accent)">
							<Equalizer playing={hub.playing} />
						</span>
					{/if}
					{#if versions.length > 1}
						<span class="label absolute top-0 left-0 bg-black px-1.5 py-1 text-[10px] text-white" title="{versions.length} versions">×{versions.length}</span>
					{/if}
				</div>
				<div class="mt-2.5 max-md:px-2.5">
					<div class="record-title">{album.title}</div>
					<div class="mt-0.5 flex items-baseline justify-between gap-2 text-[13px] leading-[18px] text-muted">
						<span class="truncate">{album.artist}</span>
						{#if album.year}<span class="label text-[10px]">{album.year}</span>{/if}
					</div>
				</div>
			</a>
			<button
				type="button"
				class="press pointer-events-none absolute right-0 grid size-11 place-items-center bg-accent text-accent-fg opacity-0 group-hover:pointer-events-auto group-hover:opacity-100 focus-visible:opacity-100 max-lg:hidden motion-safe:transition-opacity"
				style:top="{tile - 44}px"
				aria-label="Play {album.title}"
				onclick={() => queue.playAlbum(album.id)}
			>
				<Glyph name="play" class="size-5" />
			</button>
		</div>
	{/each}
</div>
