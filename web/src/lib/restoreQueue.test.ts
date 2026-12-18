import assert from 'node:assert/strict';
import { test } from 'node:test';
import { restoreQueue } from './restoreQueue.ts';

test('Undo restores the second copy of a song and leaves an idle queue stopped', () => {
	const items = ['a', 'b', 'a'].map((uri) => ({ uri }));
	assert.deepEqual(restoreQueue(items, 2), { mode: 'replace', uris: ['a', 'b', 'a'], play: true, startIndex: 2 });
	assert.equal(restoreQueue(items, -1).play, false);
	assert.equal(restoreQueue(items, -1).startIndex, undefined);
});
