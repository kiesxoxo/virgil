<script lang="ts">
	import '../app.css';
	import { Disc3, ListMusic, Radio, Settings2, Shapes, UsersRound, WifiOff } from '@lucide/svelte';
	import { onMount, type Snippet } from 'svelte';
	import { page } from '$app/state';
	import ArtistSheet from '#lib/components/ArtistSheet.svelte';
	import CatalogSheet from '#lib/components/CatalogSheet.svelte';
	import ContextMenu from '#lib/components/ContextMenu.svelte';
	import Logotype from '#lib/components/Logotype.svelte';
	import PlayerBar from '#lib/components/PlayerBar.svelte';
	import Shortcuts from '#lib/components/Shortcuts.svelte';
	import Toaster from '#lib/components/Toaster.svelte';
	import { trackOpeners } from '#lib/back.ts';
	import { hub } from '#lib/hub.svelte.ts';
	import { keyboard } from '#lib/keyboard.svelte.ts';
	import { library } from '#lib/library.svelte.ts';
	import { swipeBack } from '#lib/swipeback.ts';
	import { isStream, radio } from '#lib/radio.svelte.ts';
	import '#lib/theme.svelte.ts';

	let { children }: { children: Snippet } = $props();

	trackOpeners();

	const nav = [
		{ href: '/', label: 'Albums', icon: Disc3, active: (id: string) => id === '/' || id.startsWith('/album/') },
		{ href: '/artists', label: 'Artists', icon: UsersRound, active: (id: string) => id === '/artists' || id.startsWith('/artist/') },
		{ href: '/genres', label: 'Genres', icon: Shapes, active: (id: string) => id === '/genres' || id.startsWith('/genre/') },
		{ href: '/radio', label: 'Radio', icon: Radio, active: (id: string) => id === '/radio' },
		{ href: '/queue', label: 'Queue', icon: ListMusic, active: (id: string) => id === '/queue' },
		{ href: '/settings', label: 'Settings', icon: Settings2, active: (id: string) => id === '/settings' }
	];

	let routeId = $derived(page.route.id ?? '');
	// Now Playing takes the whole screen.
	let fullscreen = $derived(routeId === '/now');

	// Give the first connection a moment before complaining.
	let patient = $state(true);

	onMount(() => {
		hub.connect();
		const wake = () => document.visibilityState === 'visible' && hub.wake();
		document.addEventListener('visibilitychange', wake);
		const timer = setTimeout(() => (patient = false), 1500);
		const unwatch = keyboard.watch();
		const unswipe = swipeBack();
		// Measuring on a phone: ?fps shows dropped frames (lib/fps.ts).
		let stopProbe: (() => void) | undefined;
		if (new URLSearchParams(location.search).has('fps')) import('#lib/fps.ts').then((m) => (stopProbe = m.probe()));
		return () => {
			stopProbe?.();
			document.removeEventListener('visibilitychange', wake);
			clearTimeout(timer);
			unwatch();
			unswipe();
		};
	});

	$effect(() => {
		if (hub.ready) library.sync(hub.library.revision);
	});

	// A station in the queue is shown as what's on it, so fetch the stations then.
	$effect(() => {
		if (hub.queue.items.some((item) => isStream(item.uri))) radio.load();
	});
</script>

{#if !fullscreen}
	<aside class="pt-safe fixed inset-y-0 left-0 z-20 hidden w-(--sidebar) flex-col overflow-y-auto border-r border-line bg-surface px-4 pb-(--desktop-player) lg:flex">
		<a href="/" class="flex h-(--masthead) shrink-0 items-center gap-2.5 px-2">
			<svg viewBox="0 0 36 36" class="size-9 shrink-0" aria-hidden="true">
				<circle cx="18" cy="18" r="18" class="fill-accent" />
				<g fill="none" class="stroke-black" stroke-width="1.5">
					<circle cx="18" cy="18" r="13" />
					<circle cx="18" cy="18" r="9" />
					<circle cx="18" cy="18" r="5" />
				</g>
				<circle cx="18" cy="18" r="1.5" />
			</svg>
			<Logotype class="w-32" />
		</a>
		<nav aria-label="Main" class="flex flex-1 flex-col gap-0 pb-4">
			{#each nav as item (item.href)}
				{const active = $derived(item.active(routeId))}
				{#if item.href === '/' || item.href === '/radio'}
					<div class="label mb-2 px-3 text-[10px] tracking-[0.12em] text-muted {item.href === '/' ? 'mt-4' : 'mt-6'}">
						{item.href === '/' ? 'Library' : 'Playback'}
					</div>
				{:else if item.href === '/settings'}
					<div class="mt-auto pt-6"></div>
				{/if}
				<a
					href={item.href}
					class="flex h-11 shrink-0 items-center wide gap-3 border border-line [&+a]:border-t-0 px-3 text-[12px] uppercase {active ? 'bg-fg text-bg' : 'press hover:bg-surface-2'}"
					aria-current={active ? 'page' : undefined}
				>
					<item.icon class="size-5 {active ? 'text-(--accent)' : 'text-muted'}" strokeWidth={1.8} />
					{item.label}
					{#if item.href === '/queue' && hub.queue.items.length}
						<span class="label ml-auto text-[11px]">{hub.queue.items.length}</span>
					{/if}
				</a>
			{/each}
		</nav>
		<div class="label border-t border-line px-3 py-5 text-[10px] leading-5 text-muted">
			{#if hub.library.scanning}
				Scanning library…
			{:else if library.loaded && hub.library.albums}
				{library.entries.length.toLocaleString()} albums · {hub.library.tracks.toLocaleString()} songs
			{/if}
		</div>
	</aside>
{/if}

<!-- Nothing shows through under the status bar. -->
<div class="pt-safe fixed inset-x-0 top-0 z-40 bg-bg">
	{#if !patient && (!hub.connected || (hub.ready && !hub.player.online))}
		<div class="label flex h-8 items-center justify-center gap-2 border-b border-warn text-[11px] text-warn">
			<WifiOff class="size-3.5" />
			{hub.connected ? 'MPD is not reachable' : 'Reconnecting to Virgil…'}
		</div>
	{/if}
</div>

<main class={fullscreen ? '' : 'pb-[calc(var(--nav-h)+4rem+var(--controls-h)+env(safe-area-inset-bottom))] lg:pb-(--desktop-player) lg:pl-(--sidebar)'}>
	{@render children()}
</main>

{#if !fullscreen}
	<PlayerBar />

	<!-- Stays beneath the on-screen keyboard rather than riding up with it. -->
	<nav aria-label="Main" class={['pb-safe fixed inset-x-0 bottom-0 z-30 border-t border-line bg-bg lg:hidden', keyboard.height > 0 && 'hidden']}>
		<div class="grid h-(--nav-h) grid-cols-6">
			{#each nav as item (item.label)}
				{const active = $derived(item.active(routeId))}
				<a
					href={item.href}
					class="wide grid place-items-center border-l border-line text-[11px] uppercase first:border-l-0 max-md:font-mono max-md:text-[clamp(8px,2.55vw,10px)] max-md:font-medium max-md:tracking-[0.02em] {active ? 'bg-fg text-bg' : 'press text-muted hover:bg-surface hover:text-fg'}"
					aria-current={active ? 'page' : undefined}
				>
					{item.label}
				</a>
			{/each}
		</div>
	</nav>
{/if}

<Shortcuts />
<ContextMenu />
<ArtistSheet />
<CatalogSheet />
<Toaster />
