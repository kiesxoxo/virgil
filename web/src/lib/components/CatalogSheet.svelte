<script lang="ts">
	// An album from Lidarr's catalogue: download the whole album.
	import { ArrowDownToLine } from '@lucide/svelte';
	import { api } from '../api.ts';
	import { downloads } from '../downloads.svelte.ts';
	import { badge, describe, finished, retryable } from '../fetching.ts';
	import type { CatalogAlbum } from '../types/CatalogAlbum.ts';
	import Cover from './Cover.svelte';
	import Sheet from './Sheet.svelte';

	let album = $derived(downloads.sheet);
	let job = $derived(album ? downloads.of(album.id) : undefined);
	let active = $derived(job && !finished(job) ? job : null);
	let complete = $derived(!!album && album.total > 0 && album.have >= album.total);
	let starting = $state(false);

	// Refresh the sheet after an album download finishes.
	let completed = $derived(job?.state === 'done' ? job.id : '');
	let fetched = '';
	$effect(() => {
		const id = album?.id;
		// Closed: next time it opens, ask again (a download may have come in meanwhile).
		if (!id) {
			fetched = '';
			return;
		}
		const key = `${id}/${completed}`;
		if (key === fetched) return;
		fetched = key;
		api.catalogAlbum(id).then(
			(a) => {
				if (downloads.sheet?.id === id && fetched === key) downloads.sheet = a;
			},
			() => {}
		);
	});

	async function getAlbum() {
		if (!album) return;
		starting = true;
		try {
			await downloads.album(album.id);
		} finally {
			starting = false;
		}
	}
</script>

{#if album}
	<Sheet onclose={() => downloads.close()} label="Download {album.title}">
		<div class="flex gap-3 border-b border-line p-3">
			<Cover art={null} src={album.cover} class="size-20 shrink-0" />
			<div class="min-w-0 flex-1">
				<p class="label text-[10.5px] text-muted">{[album.kind, album.year].filter(Boolean).join(' · ')}</p>
				<h2 class="wide mt-1 text-[20px] leading-tight text-balance">{album.title}</h2>
				<p class="truncate text-sm text-muted">{album.artist}</p>
				{#if album.total}
					<p class="label mt-1 text-[10.5px] text-muted">
						{complete ? (album.albumId ? 'In the library' : 'Imported by Lidarr') : album.have ? `${album.have} of ${album.total} songs in the library` : `${album.total} songs`}
					</p>
				{/if}
			</div>
		</div>

		{#if complete && album.albumId}
			<a href="/album/{album.albumId}" onclick={() => downloads.close()} class="press wide flex h-14 items-center justify-center bg-accent text-[15px] text-accent-fg uppercase">
				Open in library
			</a>
		{:else if active}
			<div class="border-b border-line px-3 py-2.5">
				<div class="label text-[11px] text-accent">{badge(active)}</div>
				<div class="mt-0.5 text-[13px] text-muted">{describe(active)}</div>
				{#if active.progress != null}
					<div class="mt-2 h-[3px] bg-surface-2"><div class="h-full bg-accent" style:width="{active.progress * 100}%"></div></div>
				{/if}
			</div>
		{:else}
			{#if job && retryable(job)}
				<p class="border-b border-line px-3 py-2 text-[13px] text-muted">{describe(job)}</p>
			{/if}
			<button
				type="button"
				class="press wide flex h-14 w-full items-center justify-center gap-2.5 bg-accent text-[15px] text-accent-fg uppercase disabled:bg-surface-2 disabled:text-faint"
				disabled={starting}
				onclick={getAlbum}
			>
				<ArrowDownToLine class="size-4" strokeWidth={2.5} />
				{job && retryable(job) ? 'Try again' : complete ? 'Rescan album' : 'Download album'}
			</button>
		{/if}

		<button type="button" class="press label h-11 w-full text-[11px] text-muted" onclick={() => downloads.close()}>Close</button>
	</Sheet>
{/if}
