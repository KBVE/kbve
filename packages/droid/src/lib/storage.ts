import type { Remote } from 'comlink';
import type { LocalStorageAPI } from './workers/db-worker';

export type DroidStorage = Remote<LocalStorageAPI>;

function current(): DroidStorage | null {
	if (typeof window === 'undefined') return null;
	const kbve = (window as { kbve?: { api?: unknown } }).kbve;
	return (kbve?.api as DroidStorage | undefined) ?? null;
}

/** The db-worker remote once droid() has booted, or null if it has not within `timeoutMs`. */
export function droidStorage(timeoutMs = 10_000): Promise<DroidStorage | null> {
	const ready = current();
	if (ready || typeof window === 'undefined') return Promise.resolve(ready);
	return new Promise((resolve) => {
		const done = () => {
			window.removeEventListener('droid-ready', done);
			clearTimeout(timer);
			resolve(current());
		};
		const timer = setTimeout(done, timeoutMs);
		window.addEventListener('droid-ready', done);
	});
}
