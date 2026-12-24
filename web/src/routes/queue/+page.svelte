<script lang="ts">
	import { GripVertical, Radio as RadioIcon } from '@lucide/svelte';
	import { untrack } from 'svelte';
	import Cover from '#lib/components/Cover.svelte';
	import Equalizer from '#lib/components/Equalizer.svelte';
	import Masthead from '#lib/components/Masthead.svelte';
	import Menu from '#lib/components/Menu.svelte';
	import { queueHeader, queueItems } from '#lib/actions.ts';
	import { api } from '#lib/api.ts';
	import { Confirm } from '#lib/confirm.svelte.ts';
	import { clock, plural, span } from '#lib/format.ts';
	import { hub } from '#lib/hub.svelte.ts';
	import { contextMenu } from '#lib/menu.svelte.ts';
	import { isStream, radio } from '#lib/radio.svelte.ts';
	import { toasts } from '#lib/toast.svelte.ts';
	import type { QueueItem } from '#lib/types/QueueItem.ts';

	let items = $derived(hub.queue.items);
	let cur = $derived(hub.currentIndex);
	let upNext = $derived(cur >= 0 ? items.slice(cur + 1) : items);
	let played = $derived(cur > 0 ? items.slice(0, cur) : []);
	let remaining = $derived(upNext.reduce((sum, i) => sum + i.duration, 0));

	// Dragging a song of Up next to another place: the row follows the finger and the ones it passes
	// make room, no easing. Every row is ROW px tall.
	const ROW = 56;
	let drag = $state<{ id: number; from: number; offset: number; y: number; settled: boolean } | null>(null);
	/** Where Up next starts in the queue. */
	let base = $derived(cur >= 0 ? cur + 1 : 0);
	let target = $derived(drag ? Math.min(upNext.length - 1, Math.max(0, drag.from + Math.round(drag.offset / ROW))) : 0);
	let order = $derived(items.map((i) => i.id).join());
	// The new order has come in: the rows are where they belong.
	$effect(() => {
		void order;
		if (untrack(() => drag?.settled)) drag = null;
	});

	function shift(k: number): number {
		if (!drag) return 0;
		if (k === drag.from) return drag.offset;
		if (drag.from < target && k > drag.from && k <= target) return -ROW;
		if (drag.from > target && k >= target && k < drag.from) return ROW;
		return 0;
	}

	function grab(e: PointerEvent, k: number, item: QueueItem) {
		if (drag || e.button > 0) return;
		(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
		drag = { id: item.id, from: k, offset: 0, y: e.clientY, settled: false };
	}

	function pull(e: PointerEvent) {
		if (!drag || drag.settled) return;
		const offset = e.clientY - drag.y;
		drag = { ...drag, offset: Math.min((upNext.length - 1 - drag.from) * ROW, Math.max(-drag.from * ROW, offset)) };
	}

	function drop() {
		if (!drag || drag.settled) return;
		const { id, from } = drag;
		if (target === from) {
			drag = null;
			return;
		}
		// Stays where it was dropped until the queue says so.
		const to = target;
		drag = { ...drag, offset: (to - from) * ROW, settled: true };
		api.move(id, base + to).catch(() => (drag = null));
		setTimeout(() => drag?.id === id && drag.settled && (drag = null), 2000);
	}

	/** Without a finger: the arrow keys on a focused grip move a song one place. */
	function nudge(e: KeyboardEvent, k: number, item: QueueItem) {
		const by = e.key === 'ArrowUp' ? -1 : e.key === 'ArrowDown' ? 1 : 0;
		if (!by || k + by < 0 || k + by >= upNext.length) return;
		e.preventDefault();
		api.move(item.id, base + k + by);
	}

	const clearing = new Confirm();
	const clear = () => api.clear().then(() => toasts.done(hub.current ? 'Queue cleared; this song keeps playing' : 'Queue cleared'));

	const actions = (item: QueueItem) => queueItems(item, items.indexOf(item), cur);
	/** A song's artist and album; a station's show and channel. */
	const subtitle = (item: QueueItem) => (isStream(item.uri) ? radio.show(item).subtitle : [item.artist, item.album].filter(Boolean).join(' · '));
</script>

<svelte:head><title>Queue · Virgil</title></svelte:head>

{#snippet row(item: QueueItem, dim: boolean, k?: number)}
	{const shown = $derived(radio.show(item))}
	<li
		class="flex items-stretch border-b border-line hover:bg-surface [contain-intrinsic-size:auto_56px] [content-visibility:auto] {dim ? 'opacity-55 hover:opacity-100' : ''} {k !== undefined && drag?.from === k ? 'relative z-10 bg-surface-2' : ''}"
		style:transform={k !== undefined && drag && shift(k) ? `translateY(${shift(k)}px)` : undefined}
		{@attach contextMenu(
			() => actions(item),
			() => queueHeader(item)
		)}
	>
		<button type="button" class="flex min-w-0 flex-1 items-center gap-3 py-1.5 text-left press" onclick={() => api.playItem(item.id)}>
			<Cover art={shown.art} src={shown.src} class="ml-3 size-11 shrink-0" />
			<span class="min-w-0 flex-1">
				<span class="font-semibold block truncate text-[14px] leading-[18px]">{shown.title}</span>
				<span class="block truncate text-xs leading-4 text-muted">{subtitle(item)}</span>
			</span>
			{#if isStream(item.uri)}
				<RadioIcon class="size-4 text-muted" aria-label="Radio" />
			{:else}
				<span class="label text-[11px] text-muted">{clock(item.duration)}</span>
			{/if}
		</button>
		{#if k !== undefined && upNext.length > 1}
			<button
				type="button"
				class="grid w-9 shrink-0 cursor-grab touch-none place-items-center self-stretch text-muted hover:text-fg"
				aria-label="Move {shown.title}"
				onpointerdown={(e) => grab(e, k, item)}
				onpointermove={pull}
				onpointerup={drop}
				onpointercancel={() => !drag?.settled && (drag = null)}
				onkeydown={(e) => nudge(e, k, item)}
			>
				<GripVertical class="size-[18px]" />
			</button>
		{/if}
		<Menu items={() => actions(item)} header={queueHeader(item)} />
	</li>
{/snippet}

<div class="pt-safe">
	<Masthead word="QUEUE" count={items.length} />

	<div class="md:mx-(--gutter)">

		{#if items.length === 0}
			<div class="border-t border-line px-3 pt-8">
				<h2 class="wide text-2xl">Nothing queued</h2>
				<p class="mt-2 text-sm text-muted">Play an album, or add songs with “Play next”.</p>
				<a href="/" class="press wide mt-5 flex h-14 items-center justify-center bg-accent text-[15px] text-accent-fg uppercase">Browse albums</a>
			</div>
		{:else}
			<div class="flex h-11 items-stretch border-y border-line bg-bg max-md:fixed max-md:inset-x-0 max-md:z-20 max-md:above-player max-md:border-b-0">
				<p class="label flex min-w-0 flex-1 items-center px-3 text-[10.5px] whitespace-nowrap text-muted">
					{cur >= 0 ? `${upNext.length} up next` : plural(items.length, 'song')}{#if remaining > 0}&nbsp;/ {span(remaining)}{/if}
				</p>
				<button
					type="button"
					class="label border-l border-line px-3 text-[10.5px] whitespace-nowrap {hub.player.consume ? 'press-lit bg-fg text-bg' : 'press text-muted'}"
					aria-pressed={hub.player.consume}
					title="Remove songs from the queue once played"
					onclick={() => api.modes({ consume: !hub.player.consume })}
				>
					Auto-remove
				</button>
				<button
					type="button"
					class="label border-l border-line px-3 text-[10.5px] whitespace-nowrap {clearing.armed ? 'press bg-accent text-accent-fg' : 'press text-muted'}"
					title={hub.current ? 'Remove everything except the song that is playing' : 'Remove everything'}
					onclick={() => clearing.press(clear)}
				>
					{clearing.armed ? 'Confirm' : 'Clear'}
				</button>
			</div>

			{#if hub.current}
				{const item = $derived(hub.current)}
				{const shown = $derived(radio.show(item))}
				<h2 class="label flex h-9 items-center border-b border-line bg-surface px-3 text-[11px] text-accent">Now playing</h2>
				<a href="/now" class="flex items-center gap-3 border-b border-line bg-surface px-3 py-2 hover:bg-surface-2">
					<Cover art={shown.art} src={shown.src} class="size-16 shrink-0" />
					<span class="min-w-0 flex-1">
						<span class="font-bold line-clamp-2 text-[16px] leading-[18px]">{shown.title}</span>
						<span class="mt-0.5 block truncate text-xs leading-4 text-muted">{subtitle(item)}</span>
					</span>
					<Equalizer playing={hub.playing} class="text-accent" />
				</a>
			{/if}

			{#if upNext.length}
				<h2 class="label flex h-9 items-center border-b border-line px-3 text-[11px] text-muted">{cur >= 0 ? 'Up next' : 'Queue'}</h2>
				<ul>
					{#each upNext as item, k (item.id)}
						{@render row(item, false, k)}
					{/each}
				</ul>
			{/if}

			{#if played.length}
				<h2 class="label flex h-9 items-center border-b border-line px-3 text-[11px] text-muted">Played</h2>
				<ul>
					{#each played as item (item.id)}
						{@render row(item, true)}
					{/each}
				</ul>
			{/if}
		{/if}
	</div>
</div>
