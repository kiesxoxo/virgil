import { toasts } from './toast.svelte.ts';
import type { Added } from './types/Added.ts';
import type { AddRequest } from './types/AddRequest.ts';
import type { Album } from './types/Album.ts';
import type { AlbumDetail } from './types/AlbumDetail.ts';
import type { ArtistCatalog } from './types/ArtistCatalog.ts';
import type { CatalogAlbum } from './types/CatalogAlbum.ts';
import type { CatalogResults } from './types/CatalogResults.ts';
import type { Download } from './types/Download.ts';
import type { DownloadRequest } from './types/DownloadRequest.ts';
import type { ModesRequest } from './types/ModesRequest.ts';
import type { SearchResults } from './types/SearchResults.ts';

/** `quiet`: no toast when it fails (background reads the page manages without). */
async function call(method: string, path: string, body?: unknown, signal?: AbortSignal, quiet = false): Promise<Response> {
	let res: Response;
	try {
		// A Blob (e.g. a picked file) goes as the raw body; anything else as JSON.
		const raw = body instanceof Blob;
		res = await fetch(path, {
			method,
			signal,
			headers: body !== undefined && !raw ? { 'content-type': 'application/json' } : undefined,
			body: body === undefined ? undefined : raw ? body : JSON.stringify(body)
		});
	} catch (e) {
		if ((e as Error).name !== 'AbortError' && !quiet) toasts.show('Virgil is not reachable');
		throw e;
	}
	if (!res.ok) {
		let message = res.statusText;
		try {
			message = (await res.json()).error ?? message;
		} catch {
			/* not JSON */
		}
		if (res.status !== 404 && !quiet) toasts.show(message);
		throw new Error(message);
	}
	return res;
}

const post = (path: string, body?: unknown) => call('POST', path, body).then(() => undefined);
const get = <T>(path: string, signal?: AbortSignal) => call('GET', path, undefined, signal).then((r) => r.json() as Promise<T>);
/** A read the page manages without: no toast when it fails (Lidarr down, say). */
const peek = <T>(path: string) => call('GET', path, undefined, undefined, true).then((r) => r.json() as Promise<T>);
const postJson = <T>(path: string, body?: unknown) => call('POST', path, body).then((r) => r.json() as Promise<T>);

export const api = {
	airplay: (action: 'previous' | 'toggle' | 'next') => post(`/api/airplay/${action}`),
	play: () => post('/api/player/play'),
	stop: () => post('/api/player/stop'),
	toggle: () => post('/api/player/toggle'),
	next: () => post('/api/player/next'),
	previous: () => post('/api/player/previous'),
	seek: (seconds: number) => post('/api/player/seek', { seconds }),
	modes: (modes: ModesRequest) => post('/api/player/modes', modes),

	add: (req: AddRequest) => postJson<Added>('/api/queue', { estimate: false, ...req }),
	clear: () => call('DELETE', '/api/queue').then(() => undefined),
	remove: (id: number) => call('DELETE', `/api/queue/${id}`).then(() => undefined),
	playItem: (id: number) => post(`/api/queue/${id}/play`),
	move: (id: number, to: number) => post(`/api/queue/${id}/move`, { to }),

	albums: () => get<Album[]>('/api/library/albums'),
	album: (id: string) => get<AlbumDetail>(`/api/library/albums/${encodeURIComponent(id)}`),
	search: (q: string, signal?: AbortSignal) =>
		get<SearchResults>(`/api/library/search?q=${encodeURIComponent(q)}`, signal),
	rescan: () => post('/api/library/rescan'),
	/** One of the library's albums as Lidarr has it, with every track (quietly: the album page manages without). */
	missing: (id: string) => peek<CatalogAlbum>(`/api/library/albums/${encodeURIComponent(id)}/missing`),

	/** Artists and albums in Lidarr's catalogue. */
	catalogSearch: (q: string, signal?: AbortSignal) =>
		get<CatalogResults>(`/api/catalog/search?q=${encodeURIComponent(q)}`, signal),
	/** Every album Lidarr has of an artist (MusicBrainz id); none while it doesn't follow them. */
	catalogArtistAlbums: (id: string) => peek<ArtistCatalog>(`/api/catalog/artists/${encodeURIComponent(id)}`),
	/** The same, having Lidarr follow the artist (wanting nothing) to read their albums. */
	followArtist: (id: string) => postJson<ArtistCatalog>(`/api/catalog/artists/${encodeURIComponent(id)}`),
	/** Albums Lidarr has of an artist that the library has none of. */
	catalogArtist: (name: string) => peek<ArtistCatalog>(`/api/catalog/artist?name=${encodeURIComponent(name)}`),
	catalogAlbum: (id: string) => peek<CatalogAlbum>(`/api/catalog/albums/${encodeURIComponent(id)}`),
	download: (req: DownloadRequest) => postJson<Download>('/api/downloads', req),
	retryDownload: (id: number) => postJson<Download>(`/api/downloads/${id}/retry`),
	dismissDownload: (id: number) => call('DELETE', `/api/downloads/${id}`).then(() => undefined),

	/** Plays an NTS station right after the current song (the queue carries on after it). */
	playStation: (id: string) => post(`/api/radio/${encodeURIComponent(id)}/play`),

	pairSpeaker: (id: string, pin?: string) =>
		call('POST', `/api/speakers/${id}/pair`, { pin }, undefined, true),
	hideSpeaker: (id: string, hidden: boolean) => post(`/api/speakers/${id}/hidden`, hidden),
	selectSpeaker: (id: string, enable: boolean) => post(`/api/speakers/${id}/${enable ? "select" : "deselect"}`),
	speakerVolume: (id: string, volume: number) => post(`/api/speakers/${id}/volume/${volume}`),
	selectOutput: (id: number) => post(`/api/outputs/${id}/select`),
	restart: () => post('/api/restart'),
	resetHomekit: () => post('/api/homekit/reset')
};
