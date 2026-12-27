import assert from 'node:assert/strict';
import test from 'node:test';

test('album appends skip the MPD wait-time estimate', async (t) => {
	// The toast store initializes a Svelte rune when the API module loads.
	Object.assign(globalThis, { $state: (value: unknown) => value });
	t.after(() => { Reflect.deleteProperty(globalThis, '$state'); });
	const { api } = await import('./api.ts');
	const request = { uris: [], album: 'album-id', mode: 'append' as const, play: false };
	const send = t.mock.method(globalThis, 'fetch', async (_url: string, init: RequestInit) => {
		assert.deepEqual(JSON.parse(String(init.body)), { ...request, estimate: false });
		return Response.json({ ids: [1], position: 1, ahead: 0 });
	});
	await api.add(request);
	assert.equal(send.mock.callCount(), 1);
});

test('AirPlay codes keep leading zeros and stay out of URLs', async (t) => {
	Object.assign(globalThis, { $state: (value: unknown) => value });
	t.after(() => { Reflect.deleteProperty(globalThis, '$state'); });
	const { api } = await import('./api.ts');
	const id = '18446744073709551615';
	const requests: unknown[] = [];
	t.mock.method(globalThis, 'fetch', async (url: string, init: RequestInit) => {
		requests.push([url, init.method, JSON.parse(String(init.body))]);
		return new Response(null, { status: 204 });
	});
	await api.pairSpeaker(id);
	await api.pairSpeaker(id, '0037');
	await api.hideSpeaker(id, true);
	await api.hideSpeaker(id, false);
	assert.deepEqual(requests, [
		[`/api/speakers/${id}/pair`, 'POST', {}],
		[`/api/speakers/${id}/pair`, 'POST', { pin: '0037' }],
		[`/api/speakers/${id}/hidden`, 'POST', true],
		[`/api/speakers/${id}/hidden`, 'POST', false]
	]);
});

test('remote transport never requests local playback', async (t) => {
	Object.assign(globalThis, { $state: (value: unknown) => value });
	t.after(() => { Reflect.deleteProperty(globalThis, '$state'); });
	const { api } = await import('./api.ts');
	const requests: string[] = [];
	t.mock.method(globalThis, 'fetch', async (url: string, init: RequestInit) => {
		requests.push(`${init.method} ${url}`);
		return new Response(null, { status: 204 });
	});
	for (const action of ['previous', 'toggle', 'next'] as const) await api.airplay(action);
	assert.deepEqual(requests, ['POST /api/airplay/previous', 'POST /api/airplay/toggle', 'POST /api/airplay/next']);
});
