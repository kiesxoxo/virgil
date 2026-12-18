import type { AddRequest } from './types/AddRequest.ts';
import type { QueueItem } from './types/QueueItem.ts';

/** Preserve the exact occurrence of the current song, even if its URI repeats. */
export function restoreQueue(items: readonly Pick<QueueItem, 'uri'>[], current: number): AddRequest {
	return {
		uris: items.map((item) => item.uri),
		mode: 'replace',
		play: current >= 0,
		startIndex: current >= 0 ? current : undefined
	};
}
