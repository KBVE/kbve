export interface Reader<S> {
	getSession(refreshBufferSec?: number): Promise<S | null>;
}

export type Reading<S> =
	{ state: 'in'; session: S } | { state: 'out' } | { state: 'unknown' };

export const NOT_KEPT =
	'This browser does not keep the sign-in, so you are not signed in. Allow site data for supportdate.com, or leave the private window, then try again.';

export const SLOW = 'This takes longer than usual. Keep this page open.';

class NoAnswer extends Error {
	constructor() {
		super('network: no answer');
	}
}

/** For reads only: `work` runs on, and may still change something after the limit. */
export function within<T>(work: Promise<T>, ms = 15_000): Promise<T> {
	let timer: ReturnType<typeof setTimeout>;
	const late = new Promise<never>((_, reject) => {
		timer = setTimeout(() => reject(new NoAnswer()), ms);
	});
	return Promise.race([work, late]).finally(() => clearTimeout(timer));
}

/** For a request that changes something: `slow` runs once after `ms`, and the one answer still counts. */
export function patient<T>(
	work: Promise<T>,
	slow: () => void,
	ms = 15_000,
): Promise<T> {
	const timer = setTimeout(slow, ms);
	return work.finally(() => clearTimeout(timer));
}

/**
 * A refused refresh throws once and empties the store, so a second look finds nothing.
 * An unreachable server throws both times, and that is not a sign-out.
 */
export async function readSession<S>(
	reader: Reader<S>,
	ms?: number,
): Promise<Reading<S>> {
	for (let look = 0; look < 2; look++) {
		try {
			const session = await within(reader.getSession(0), ms);
			return session ? { state: 'in', session } : { state: 'out' };
		} catch (error) {
			if (error instanceof NoAnswer) break;
		}
	}
	return { state: 'unknown' };
}

/** The answer can come late, and must not break off a sign-in that `busy` says has started since. */
export async function followStored(
	reader: Reader<unknown>,
	busy: () => boolean,
	go: () => void,
): Promise<void> {
	const { state } = await readSession(reader);
	if (state === 'in' && !busy()) go();
}

/** `fresh` must be a new reader: the one that signed in may hold the session in memory only. */
export async function isKept(fresh: Reader<unknown>): Promise<boolean> {
	return (await readSession(fresh)).state !== 'out';
}

/**
 * Drops a sign-in the browser did not keep. Not by `signOut`, which ends the person's sessions
 * everywhere. A destroyed bridge cannot store again: the next try needs a new one.
 */
export async function keepOrForget(
	bridge: { destroy(): Promise<void> },
	fresh: Reader<unknown>,
): Promise<boolean> {
	const kept = await isKept(fresh);
	if (!kept) await bridge.destroy();
	return kept;
}
