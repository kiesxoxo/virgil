<script lang="ts">
	import { Airplay, AudioLines, Check, Contrast, Download, House, Library, LoaderCircle, Monitor, Moon, RefreshCw, RotateCw, Sun, TriangleAlert, Usb } from '@lucide/svelte';
	import DownloadsPanel from '#lib/components/DownloadsPanel.svelte';
	import Masthead from '#lib/components/Masthead.svelte';
	import SignalPathCard from '#lib/components/SignalPathCard.svelte';
	import { api } from '#lib/api.ts';
	import { Confirm } from '#lib/confirm.svelte.ts';
	import { hub } from '#lib/hub.svelte.ts';
	import { theme, type ThemeMode } from '#lib/theme.svelte.ts';
	import { toasts } from '#lib/toast.svelte.ts';

	const modes: { id: ThemeMode; label: string; icon: typeof Monitor }[] = [
		{ id: 'system', label: 'System', icon: Monitor },
		{ id: 'light', label: 'Light', icon: Sun },
		{ id: 'dark', label: 'Dark', icon: Moon }
	];

	let rescanning = $state(false);

	async function rescan() {
		rescanning = true;
		try {
			await api.rescan();
		} finally {
			setTimeout(() => (rescanning = false), 1200);
		}
	}

	let outputs = $derived(hub.outputs.outputs);
	let newCards = $derived(hub.outputs.newCards);
	let switching = $state<number | null>(null);
	let restarting = $state(false);

	async function selectOutput(id: number) {
		switching = id;
		try {
			await api.selectOutput(id);
		} finally {
			switching = null;
		}
	}

	async function restart() {
		restarting = true;
		try {
			await api.restart();
		} catch {
			restarting = false;
		}
	}

	// The restart is over once the connection has dropped and come back.
	let dropped = false;
	$effect(() => {
		if (!restarting) return;
		if (!hub.connected) dropped = true;
		else if (dropped) {
			dropped = false;
			restarting = false;
		}
	});

	let airplay = $derived(hub.source.available.includes('airplay'));

	let homekit = $derived(hub.homekit);
	const resetting = new Confirm();
	const resetHomekit = () => api.resetHomekit().then(() => toasts.done('Virgil can be added to a home again'));
</script>

<svelte:head><title>Settings · Virgil</title></svelte:head>

{#snippet heading(title: string, Icon: typeof Monitor)}
	<h2 class="label flex h-9 items-center gap-2 border-b border-line bg-surface px-3 text-[11px] md:h-10 max-md:border-t">
		<Icon class="size-4" aria-hidden="true" />
		{title}
	</h2>
{/snippet}

<div class="pt-safe mx-auto max-w-7xl">
	<Masthead word="SETTINGS" />

	<div class="grid grid-cols-1 items-start md:grid-cols-2 md:gap-4 md:px-(--gutter) md:pb-6 xl:gap-6">
		<div class="grid min-w-0 grid-cols-1 md:gap-4 xl:gap-6">
			<section class="border-line md:overflow-hidden md:border">
				{@render heading('Appearance', Contrast)}
				<div class="grid h-14 grid-cols-3 md:h-16">
					{#each modes as mode (mode.id)}
						<button
							type="button"
							class="flex items-center justify-center gap-2 border-l border-line text-sm font-semibold first:border-l-0 {theme.mode === mode.id ? 'press-lit bg-fg text-bg' : 'press text-muted hover:bg-surface hover:text-fg'}"
							aria-pressed={theme.mode === mode.id}
							onclick={() => theme.set(mode.id)}
						>
							<mode.icon class="size-4" aria-hidden="true" />
							{mode.label}
						</button>
					{/each}
				</div>
			</section>

			<section class="border-line md:overflow-hidden md:border">
				{@render heading('Output', AudioLines)}
				{#if outputs.length > 1 || newCards.length}
					<div class="divide-y divide-line border-b border-line" role="radiogroup" aria-label="Output device">
						{#each outputs as output (output.id)}
							<button
								type="button"
								role="radio"
								aria-checked={output.enabled}
								class="press flex hover:bg-surface aria-checked:bg-surface/50 min-h-14 w-full items-center justify-between gap-4 px-3 text-left"
								disabled={switching !== null}
								onclick={() => !output.enabled && selectOutput(output.id)}
							>
								<span class="min-w-0">
									<span class="block truncate text-[15px] font-semibold leading-[18px]">{output.label}</span>
									{#if output.label !== output.name}
										<span class="block truncate text-xs leading-4 text-muted">{output.name}</span>
									{/if}
								</span>
								{#if switching === output.id}
									<LoaderCircle class="motion-safe:animate-spin size-4 shrink-0 text-muted" />
								{:else if output.enabled}
									<Check class="size-5 shrink-0 text-accent" />
								{/if}
							</button>
						{/each}
						{#if newCards.length}
							<div class="flex items-stretch">
								<div class="flex min-w-0 flex-1 items-center gap-3 px-3 py-2.5">
									<Usb class="size-4 shrink-0 text-info" />
									<div class="min-w-0">
										<div class="truncate text-sm font-medium">{newCards.join(', ')}</div>
										<div class="text-xs text-muted">Connected since Virgil started. Restart Virgil to use it.</div>
									</div>
								</div>
								<button type="button" class="press label flex enabled:hover:bg-surface shrink-0 items-center gap-2 border-l border-line px-3 text-[10.5px] disabled:text-faint" disabled={restarting} onclick={restart}>
									<RotateCw class="size-3.5" />
									{restarting ? 'Restarting…' : 'Restart'}
								</button>
							</div>
						{/if}
					</div>
				{/if}
				<SignalPathCard signal={hub.signal} />
				<div class="flex min-h-11 flex-wrap items-center justify-between gap-2 border-t border-line px-3 py-2">
					<span class="label text-[11px] text-muted">Playback engine</span>
					<span class="label flex items-center gap-1.5 text-[10px] {hub.player.online ? 'text-good' : 'text-warn'}">
						<span class="size-1.5 bg-current"></span>
						{hub.player.online ? 'MPD connected' : 'MPD unreachable'}
					</span>
				</div>
			</section>

			{#if airplay}
				<section class="border-line md:overflow-hidden md:border">
					{@render heading('AirPlay', Airplay)}
					<div class="px-3 py-2.5">
						<div class="text-sm font-medium">{hub.external ? 'Streaming now' : 'Ready'}</div>
						<p class="mt-0.5 text-[13px] text-muted">
							This player is an AirPlay 2 speaker. Group it with other rooms from Control Center on an iPhone or Mac.
							Starting playback here takes the DAC back from AirPlay.
						</p>
					</div>
				</section>
			{/if}
		</div>
		<div class="grid min-w-0 grid-cols-1 md:gap-4 xl:gap-6">
			<section class="border-line md:overflow-hidden md:border">
				{@render heading('Library', Library)}
				<div class="flex items-stretch border-b border-line">
					<div class="min-w-0 flex-1 px-3 py-2.5">
						<div class="text-sm font-medium">
							{hub.library.albums.toLocaleString()} albums · {hub.library.tracks.toLocaleString()} songs
						</div>
						<div class="mt-0.5 flex items-center gap-1.5 text-xs text-muted">
							{#if hub.library.scanning}
								<LoaderCircle class="motion-safe:animate-spin size-3" /> Scanning and fetching artwork…
							{:else}
								Up to date with MPD's database
							{/if}
						</div>
					</div>
					<button
						type="button"
						class="press label flex enabled:hover:bg-surface shrink-0 items-center gap-2 border-l border-line px-3 text-[10.5px] disabled:text-faint"
						disabled={rescanning || !hub.player.online}
						onclick={rescan}
					>
						<RefreshCw class="size-3.5 {rescanning && !hub.library.scanning ? 'motion-safe:animate-spin' : ''}" /> Rescan
					</button>
				</div>
				<div class="flex items-stretch">
					<div class="min-w-0 flex-1 px-3 py-2.5">
						<div class="text-sm font-medium">Album artwork</div>
						<div class="mt-0.5 text-xs text-muted">
							{#if hub.library.missingArt}
								{hub.library.missingArt.toLocaleString()}
								{hub.library.missingArt === 1 ? 'album has' : 'albums have'} no artwork
							{:else}
								Every album has artwork
							{/if}
						</div>
					</div>
				</div>
			</section>

			{#if homekit}
				<section class="border-line md:overflow-hidden md:border">
					{@render heading('Apple Home', House)}
					<div class="px-3 py-2.5">
						{#if homekit.paired}
							<div class="text-sm font-medium">In your home</div>
							<p class="mt-0.5 text-[13px] text-muted">
								Say “Hey Siri, turn off Virgil” to stop playback, and “turn on Virgil” to resume. Rename it or give it
								a room in the Home app.
							</p>
						{:else}
							<div class="text-sm font-medium">Not in a home yet</div>
							<p class="mt-0.5 text-[13px] text-muted">
								Add Virgil to the Home app, then say “Hey Siri, turn off Virgil” to stop playback. The Home app calls it
								uncertified; add it anyway.
							</p>
							<div class="mt-3 font-mono text-2xl select-all">{homekit.setupCode}</div>
							<a href={homekit.setupUri} class="press wide mt-3 flex h-12 items-center justify-center gap-2 bg-accent text-[13px] text-accent-fg uppercase">
								<House class="size-4" /> Add to Home
							</a>
							<p class="mt-2 text-xs text-muted">Or in the Home app: Add Accessory › More options…, then enter the code.</p>
						{/if}
						{#if !homekit.advertised}
							<p class="mt-2 flex items-start gap-1.5 text-xs text-warn">
								<TriangleAlert class="mt-px size-3.5 shrink-0" />
								Not visible on the network yet. Is avahi-daemon running on the Pi?
							</p>
						{/if}
					</div>
					{#if homekit.paired}
						<div class="flex items-stretch border-t border-line">
							<div class="min-w-0 flex-1 px-3 py-2.5 text-xs text-muted">
								Removed it in the Home app while Virgil was off? Reset so it can be added again.
							</div>
							<button
								type="button"
								class="label shrink-0 border-l border-line px-3 text-[10.5px] whitespace-nowrap {resetting.armed ? 'press bg-accent text-accent-fg' : 'press'}"
								onclick={() => resetting.press(resetHomekit)}
							>
								{resetting.armed ? 'Confirm' : 'Reset'}
							</button>
						</div>
					{/if}
				</section>
			{/if}

			{#if hub.downloads}
				<section class="border-line md:overflow-hidden md:border">
					{@render heading('Downloads', Download)}
					<DownloadsPanel />
				</section>
			{/if}
		</div>
	</div>
</div>
