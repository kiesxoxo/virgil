<script lang="ts">
	import AirplayCover from '#lib/components/AirplayCover.svelte';
	import AirplayTransport from '#lib/components/AirplayTransport.svelte';
	import { ChevronDown, Disc3, ExternalLink, ListMusic } from '@lucide/svelte';
	import Cover from '#lib/components/Cover.svelte';
	import NowCover from '#lib/components/NowCover.svelte';
	import OnAir from '#lib/components/OnAir.svelte';
	import Scrubber from '#lib/components/Scrubber.svelte';
	import SignalBadge from '#lib/components/SignalBadge.svelte';
	import SignalPathCard from '#lib/components/SignalPathCard.svelte';
	import Transport from '#lib/components/Transport.svelte';
	import { api } from '#lib/api.ts';
	import { goBack } from '#lib/back.ts';
	import { fitTitle } from '#lib/fit.ts';
	import { clock, hhmm } from '#lib/format.ts';
	import { hub } from '#lib/hub.svelte.ts';
	import { isStream, radio } from '#lib/radio.svelte.ts';

	let item = $derived(hub.external ? null : hub.current);
	let airplay = $derived(hub.source.airplay);
	let shown = $derived(item ? radio.show(item) : null);
	let station = $derived(shown?.station ?? null);
	let stream = $derived(item ? isStream(item.uri) : false);
	let upNext = $derived(!hub.external && hub.currentIndex >= 0 ? hub.queue.items.slice(hub.currentIndex + 1, hub.currentIndex + 4) : []);
	let room = $state(0);
	let titleHeight = $state(0);
	let controlsHeight = $state(0);

	const close = () => goBack('/');
</script>

<svelte:head><title>{hub.external ? airplay?.title || 'AirPlay' : shown ? `${shown.title} · ${shown.subtitle}` : 'Now playing'} · Virgil</title></svelte:head>

{#snippet head(compact = false)}
	<button type="button" class="press grid place-items-center" aria-label="Close" onclick={close}>
		<ChevronDown class="size-[22px]" />
	</button>
	<div class="grid min-w-0 place-items-center border-x border-line px-2">
		{#if compact && hub.signal.verdict !== 'idle'}
			<SignalBadge signal={hub.signal} />
		{:else}
			<span class="label text-[10px] text-muted md:text-xs">
				Now playing{#if !compact && item && !hub.external} · {hub.currentIndex + 1} / {hub.queue.items.length}{/if}
			</span>
		{/if}
	</div>
	<a href="/queue" class="press grid place-items-center" aria-label="Queue">
		<ListMusic class="size-5" />
	</a>
{/snippet}

<div class="pt-safe flex min-h-dvh flex-col">
	<!-- On phones, it goes under the keys, within the thumb's reach. -->
	<header class="grid h-12 shrink-0 md:h-14 grid-cols-[56px_minmax(0,1fr)_56px] border-b border-line {hub.external ? '' : 'max-md:hidden'}">
		{@render head()}
	</header>

	<div class="player flex flex-1 flex-col">
		<div class="artwork border-b border-line md:border-b-0">
			<div class={['mx-auto', !hub.external && 'fit']} style:--below="{titleHeight + controlsHeight}px">
				{#if hub.external}
					<AirplayCover class="aspect-square w-full" />
				{:else if item}
					<NowCover
						art={item.art}
						src={shown?.large ?? null}
						canPrevious={!stream && hub.currentIndex > 0}
						canNext={!stream && hub.currentIndex < hub.queue.items.length - 1}
						onclose={close}
					/>
				{:else}
					<div class="grid aspect-square w-full place-items-center bg-surface text-faint">
						<Disc3 class="size-1/3" strokeWidth={1} />
					</div>
				{/if}
			</div>
		</div>

		<div class="flex min-w-0 flex-1 flex-col md:flex-none">
			{#if hub.external}
				<div class="px-3 py-4 md:px-0 md:pt-0 md:pb-6">
					{#if airplay?.title}<p class="label mb-2 text-xs text-info">AirPlay</p>{/if}
					<h1 class="wide line-clamp-3 text-[clamp(1.5rem,5vw,3rem)] leading-[1.08] wrap-anywhere">{airplay?.title || 'AirPlay'}</h1>
					{#if airplay?.artist || airplay?.album}
						<p class="mt-2 line-clamp-2 text-[15px] text-muted wrap-anywhere md:text-lg">{[airplay.artist, airplay.album].filter(Boolean).join(' — ')}</p>
					{/if}
				</div>
				<AirplayTransport />
				<button type="button" class="press wide h-12 text-xs uppercase" onclick={() => api.play()}>Play from library here</button>
			{:else}
				<div class="px-3 pt-3.5 pb-3 md:p-0" bind:clientWidth={room} bind:clientHeight={titleHeight}>
					<h1 class="track-title wide md:text-balance wrap-anywhere -mb-[0.16em] line-clamp-3 pb-[0.16em] leading-[1.03]" style:--title-size="{room ? fitTitle(shown?.title ?? 'Not playing', room - 24, { scale: 1.1, max: 72, lines: 3 }) : 24}px">
						{shown?.title ?? 'Not playing'}
					</h1>
					{#if item?.albumId}
						<a href="/album/{item.albumId}" class="mt-2 block truncate text-[15px] text-muted md:mt-3 md:text-lg hover:text-fg">
							{item.artist}{item.album ? ` — ${item.album}` : ''}
						</a>
					{:else if station}
						<a href="/radio" class="mt-2 block truncate text-[15px] text-muted md:mt-3 md:text-lg hover:text-fg">{shown?.subtitle}</a>
					{:else}
						<p class="mt-2 truncate text-[15px] text-muted md:mt-3 md:text-lg">{shown?.subtitle ?? 'Pick an album or a station'}</p>
					{/if}
				</div>
			{/if}

			<!-- Below on a phone, where the scrubber and the keys stay at the bottom of the screen. -->
			<div class="md:order-3 md:mt-5 md:border-b md:border-line">
				{#if station}
					{const show = $derived(station.now)}
					<div class="flex flex-col gap-3 border-t border-line px-3 py-3.5 text-sm">
						{#if show}
							{#if show.genres.length}
								<div class="flex flex-wrap gap-1.5">
									{#each show.genres as genre (genre)}
										<span class="label border border-line px-2 py-1 text-[10px]">{genre}</span>
									{/each}
								</div>
							{/if}
							{#if show.description}<p class="line-clamp-3 text-muted">{show.description}</p>{/if}
							{#if station.next}
								<p class="truncate text-muted">
									<span class="label text-[11px] text-fg">Next on {station.name} at {hhmm(station.next.start)}</span>&ensp;{station.next.title}
								</p>
							{/if}
							{#if show.url}
								<a href={show.url} target="_blank" rel="noopener" class="inline-flex w-fit items-center gap-1.5 font-medium text-muted hover:text-fg">
									This show on nts.live <ExternalLink class="size-3.5" />
								</a>
							{/if}
						{:else if station.description ?? station.tagline}
							<p class="line-clamp-3 text-muted">{station.description ?? station.tagline}</p>
						{/if}
					</div>
				{/if}

				<div class="border-t border-line">
					<SignalPathCard signal={hub.signal} details={false} />
				</div>

				{#if upNext.length}
					<div class="border-t border-line">
						<h2 class="label flex h-9 items-center px-3 text-[11px] text-muted">Up next</h2>
						<ul>
							{#each upNext as next (next.id)}
								{const shownNext = $derived(radio.show(next))}
								<li class="border-t border-line">
									<button type="button" class="press flex w-full items-center gap-3 pr-3 text-left" onclick={() => api.playItem(next.id)}>
										<Cover art={shownNext.art} src={shownNext.src} class="size-14 shrink-0" />
										<span class="min-w-0 flex-1">
											<span class="font-semibold block truncate text-[14px] leading-[18px]">{shownNext.title}</span>
											<span class="block truncate text-xs leading-4 text-muted">{shownNext.subtitle}</span>
										</span>
										{#if next.duration > 0}<span class="label text-xs text-muted max-md:hidden">{clock(next.duration)}</span>{/if}
									</button>
								</li>
							{/each}
						</ul>
					</div>
				{/if}
			</div>

			{#if !hub.external}
				<div class="pb-safe sticky bottom-0 mt-auto border-t border-line bg-bg md:static md:order-2 md:mt-2 md:border-t-0 md:pb-0" bind:clientHeight={controlsHeight}>
					<div class="px-4 pt-1 pb-3 md:px-0 md:pb-4">
						{#if stream}
							<OnAir {station} />
						{:else}
							<Scrubber value={hub.elapsed} max={hub.player.duration} disabled={!item} onseek={(s) => hub.seek(s)} />
						{/if}
					</div>
					<div class="border-t border-line md:border"><Transport size="lg" /></div>
					<header class="hidden h-12 grid-cols-[56px_minmax(0,1fr)_56px] border-t border-line max-md:grid">
						{@render head(true)}
					</header>
				</div>
			{/if}
		</div>
	</div>
</div>

<style>
	.track-title {
		font-size: var(--title-size);
	}

	@media (width >= 48rem) {
		.track-title {
			font-size: min(var(--title-size), clamp(2rem, 6.5dvh, 4rem));
		}
		.player {
			--gap: clamp(2rem, 5vw, 6rem);
			--cover: min(45vw, max(16rem, 100dvh - var(--top) - 8rem), 46rem);
			display: grid;
			grid-template-columns: var(--cover) minmax(0, 38rem);
			place-content: center;
			align-items: center;
			gap: var(--gap);
			padding: 1rem 4vw max(1rem, env(safe-area-inset-bottom));
		}
		.artwork {
			width: 100%;
			box-shadow: 0 1px 3px #0002, 0 12px 32px #0002;
		}
	}

	@media (width >= 48rem) and (orientation: portrait) {
		.player {
			grid-template-columns: minmax(0, 40rem);
			gap: 2rem;
		}
		.artwork {
			justify-self: center;
			max-width: min(46dvh, 36rem);
		}
	}

	/*
	 * On a phone the cover gives way when the screen is short, so the title and the controls both fit.
	 * It leaves the controls over the title's bottom padding, hiding the rule of what comes next.
	 */
	@media (max-width: 767.98px) {
		.fit {
			width: min(100%, max(60vw, calc(100dvh - var(--top) - var(--now-head) - 1px - var(--below))));
		}
	}
</style>
