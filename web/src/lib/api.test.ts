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
