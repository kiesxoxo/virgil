<script lang="ts">
	import '../app.css';
	import { WifiOff } from '@lucide/svelte';
	import { onMount, type Snippet } from 'svelte';
	import { MediaQuery } from 'svelte/reactivity';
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

	const shelves = [
		{ href: '/', label: 'Albums', active: (id: string) => id === '/' || id.startsWith('/album/') },
		{ href: '/artists', label: 'Artists', active: (id: string) => id === '/artists' || id.startsWith('/artist/') },
		{ href: '/genres', label: 'Genres', active: (id: string) => id === '/genres' || id.startsWith('/genre/') }
	];
	const pages = [
		{ href: '/radio', label: 'Radio', active: (id: string) => id === '/radio' },
		{ href: '/queue', label: 'Queue', active: (id: string) => id === '/queue' },
		{ href: '/settings', label: 'Settings', active: (id: string) => id === '/settings' }
	];
	// Desktop: every view in the sidebar.
	const nav = [...shelves, ...pages];

	let routeId = $derived(page.route.id ?? '');
	const phone = new MediaQuery('(width < 48rem)');
	// Now Playing takes the whole screen.
	let fullscreen = $derived(routeId === '/now');

	/** Which of the library's pages was seen last. */
	let shelf = $state('/');
	$effect(() => {
		shelf = shelves.find((item) => item.active(routeId))?.href ?? shelf;
	});
	// Tablets: one Library tab, which goes back to that page; the page switches between albums, artists and genres.
	let tabs = $derived([
		{ href: shelf, label: 'Library', active: (id: string) => shelves.some((item) => item.active(id)) },
		...pages
	]);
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
	<aside class="pt-safe fixed inset-y-0 left-0 z-20 hidden w-60 flex-col overflow-y-auto border-r border-line pb-[72px] lg:flex">
		<a href="/" class="block border-b border-line p-3"><Logotype class="w-full" /></a>
		<nav class="flex flex-col">
			{#each nav as item (item.href)}
				{@const active = item.active(routeId)}
				<a
					href={item.href}
					class="wide flex h-11 items-center border-b border-line px-3 text-[13px] uppercase {active ? 'bg-fg text-bg' : 'press text-muted hover:bg-surface hover:text-fg'}"
					aria-current={active ? 'page' : undefined}
				>
					{item.label}
					{#if active}<span class="ml-auto size-2 bg-accent" aria-hidden="true"></span>{/if}
				</a>
			{/each}
		</nav>
		<div class="label mt-auto p-3 text-[10px] text-muted">
			{#if hub.library.scanning}
				Scanning library…
			{:else if hub.library.albums}
				{hub.library.albums.toLocaleString()} albums<br />{hub.library.tracks.toLocaleString()} songs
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

<main class={fullscreen ? '' : 'pb-[calc(var(--nav-h)+4rem+var(--controls-h)+env(safe-area-inset-bottom))] lg:pb-[72px] lg:pl-60'}>
	{@render children()}
</main>

{#if !fullscreen}
	<PlayerBar />

	<!-- Stays beneath the on-screen keyboard rather than riding up with it. -->
	<nav class="pb-safe fixed inset-x-0 bottom-0 z-30 border-t border-line bg-bg lg:hidden" class:hidden={keyboard.height > 0}>
		<div class="grid h-14 {phone.current ? 'grid-cols-6' : 'grid-cols-4'}">
			{#each phone.current ? nav : tabs as item (item.label)}
				{@const active = item.active(routeId)}
				<a
					href={item.href}
					class="wide grid place-items-center border-l border-line text-[clamp(9px,2.8vw,11px)] uppercase first:border-l-0 max-md:font-mono max-md:text-[10px] max-md:font-medium max-md:tracking-[0.02em] {active
						? 'bg-fg text-bg'
						: 'press text-muted hover:bg-surface hover:text-fg'}"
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
