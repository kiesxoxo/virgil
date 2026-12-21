<script lang="ts">
	import { onMount } from 'svelte';
	import { api } from '../api.ts';
	import { toasts } from '../toast.svelte.ts';
	import type { Speaker } from '../types/Speaker.ts';

	let { speaker, close }: { speaker: Speaker; close: () => void } = $props();
	let dialog: HTMLDialogElement;
	let input: HTMLInputElement;
	let pin = $state('');
	let error = $state('');
	let busy = $state(false);

	async function pair(code?: string) {
		busy = true;
		error = '';
		pin = '';
		try {
			await api.pairSpeaker(speaker.id, code);
			if (code) {
				toasts.done(`Paired with ${speaker.name}`);
				close();
			}
		} catch (e) {
			error = code && e instanceof Error ? e.message : 'Could not request a code. Wake the speaker and try again.';
		} finally {
			busy = false;
			input?.focus();
		}
	}

	onMount(() => {
		dialog.showModal();
		void pair();
	});
</script>

<dialog bind:this={dialog} oncancel={close} aria-labelledby="pair-title"
	class="m-auto w-[min(26rem,92vw)] border border-line bg-bg text-fg backdrop:bg-black/60">
	<form onsubmit={(e) => { e.preventDefault(); if (!busy && pin.length === 4) void pair(pin); }}>
		<div class="p-5">
			<h2 id="pair-title" class="wide text-xl wrap-anywhere">Pair {speaker.name}</h2>
			<p class="mt-2 text-sm text-muted">Enter the four-digit AirPlay code shown on the device. Pairing won’t start playback.</p>
			<input bind:this={input} bind:value={pin} inputmode="numeric" autocomplete="one-time-code" maxlength="4"
				pattern={'[0-9]{4}'} required aria-label="AirPlay code" placeholder="0000"
				class="mt-5 h-16 w-full border border-line bg-surface text-center font-mono text-2xl tracking-[0.4em]" />
			{#if error}<p role="alert" class="mt-3 text-sm text-warn">{error}</p>{/if}
			<button type="button" class="press mt-2 min-h-11 text-sm underline" disabled={busy} onclick={() => pair()}>
				{busy ? 'Waiting for device…' : 'Request a new code'}
			</button>
		</div>
		<div class="label grid grid-cols-2 border-t border-line text-xs">
			<button class="press h-14" type="button" onclick={close}>Cancel</button>
			<button class="press h-14 border-l border-line bg-accent text-accent-fg disabled:bg-surface disabled:text-muted"
				type="submit" disabled={busy || !/^[0-9]{4}$/.test(pin)}>Pair</button>
		</div>
	</form>
</dialog>
