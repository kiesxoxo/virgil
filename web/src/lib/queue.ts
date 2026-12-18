import { api } from './api.ts';
import { hub } from './hub.svelte.ts';
import { restoreQueue } from './restoreQueue.ts';
import { isStream } from './radio.svelte.ts';
import { toasts } from './toast.svelte.ts';
import type { AddRequest } from './types/AddRequest.ts';

/**
 * Replaces the queue with `req`'s songs, and offers to put the old queue back: its songs, the one
 * that was playing, and how far into it. (A tap on a song of a long list is easy to get wrong.)
 */
async function replace(req: AddRequest) {
	const before = restoreQueue(hub.queue.items, hub.currentIndex);
	const playing = hub.current;
	const elapsed = hub.elapsed;
	const wasPlaying = hub.playing;
	const added = await api.add(req);
	if (before.uris.length) {
		toasts.undoable('Queue replaced', async () => {
			await api.add(before);
			if (playing && !isStream(playing.uri) && elapsed > 1) await api.seek(elapsed);
			if (playing && !wasPlaying) await api.toggle();
		});
	}
	return added;
}

type Selection = { album: string } | { uris: string[] };

async function enqueue(selection: Selection, mode: 'next' | 'append') {
	const added = await api.add({ uris: [], ...selection, mode, play: false });
	toasts.done(mode === 'next' ? 'Playing next' : 'Added to the end of the queue');
	return added;
}

export const queue = {
	playAlbum: (album: string, start?: string) => replace({ uris: [], album, start, mode: 'replace', play: true }),
	albumNext: (album: string) => enqueue({ album }, 'next'),
	albumLast: (album: string) => enqueue({ album }, 'append'),
	tracksNext: (uris: string[]) => enqueue({ uris }, 'next'),
	tracksLast: (uris: string[]) => enqueue({ uris }, 'append'),
	playAlbums: async (albums: string[]) => {
		for (const [i, album] of albums.entries()) {
			await api.add({ uris: [], album, mode: i === 0 ? 'replace' : 'append', play: i === 0 });
		}
	},
	albumsLast: async (albums: string[]) => {
		for (const album of albums) await api.add({ uris: [], album, mode: 'append', play: false });
		toasts.done('Added to the end of the queue');
	}
};
