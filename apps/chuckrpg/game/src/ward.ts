import { LOCKS, type Lock } from './lock';
import type { Word } from './words';

/** How likely a ward answers the first blow on it, how much more so each one after, and at most; a better lock's is quicker to. */
const FIRST = 0.08;
const EACH = 0.07;
const MOST = 0.6;
const KEEN = 0.04;
/** How long it stays roused after a blow, in seconds. */
const CALMS = 20;

/** What wards do to whoever strikes them: how often each is what comes of it, what it does by the lock, and how fast it throws them back, in metres a second, and how it is told. */
export const TRAPS = {
	/** Lightning, for so much health. */
	jolt: { lot: 3, worth: [5, 8, 12], throws: 6, says: 'lock.trap_jolt' },
	/** Drinks so much mana. */
	drain: { lot: 2, worth: [15, 25, 40], throws: 3, says: 'lock.trap_drain' },
} as const satisfies Record<string, { lot: number; worth: readonly number[]; throws: number; says: Word }>;
export type Trap = keyof typeof TRAPS;
const NAMES = Object.keys(TRAPS) as Trap[];

/** How likely a ward is to answer the `n`th blow since it was calm. */
export const chance = (lock: Lock, n: number): number => Math.min(MOST, FIRST + KEEN * LOCKS.indexOf(lock) + EACH * (n - 1));

function drawn(roll: number): Trap {
	let left = roll * NAMES.reduce((n, t) => n + TRAPS[t].lot, 0);
	return NAMES.find((t) => (left -= TRAPS[t].lot) < 0) ?? NAMES[0];
}

/** The temper of the ward on one chest. */
export class Temper {
	private blows = 0;
	private last = -Infinity;

	constructor(private readonly lock: Lock) {}

	/** Takes a blow, and says what it answers it with, if at all. Having done so it is calm again. */
	struck(now: number, random: () => number = Math.random): Trap | null {
		if (now - this.last > CALMS) this.blows = 0;
		this.last = now;
		if (random() >= chance(this.lock, ++this.blows)) return null;
		this.blows = 0;
		return drawn(random());
	}
}
