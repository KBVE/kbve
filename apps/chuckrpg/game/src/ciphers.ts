import { ease } from './craft';
import { Work } from './hide';
import { action, type Action } from './skill';

export const READS = action('shadowcraft', 'break-cipher');
export const LETTER = 'ciphered-letter';
/** The desk letters are read at, by the bounty board. */
export const DESK = { x: 5.63, z: 92.65, yaw: 1.364 };
/** How many signs stand for a letter's key, and how many there are to choose of. */
export const WHEELS = 4;
export const SIGNS = 6;
/** How many keys are tried before each further one is a flaw, and how many more a practised eye has. */
const FREE = 6;
const EASED = 2;

export interface Tried {
	key: readonly number[];
	/** How many signs are where they belong, and how many belong elsewhere. */
	right: number;
	near: number;
}

/** How a key compares with the one that opens a letter. */
export function compare(key: readonly number[], to: readonly number[]): { right: number; near: number } {
	const right = key.filter((s, k) => s === to[k]).length;
	const shared = Array.from({ length: SIGNS }, (_, s) => Math.min(key.filter((x) => x === s).length, to.filter((x) => x === s).length)).reduce((a, b) => a + b, 0);
	return { right, near: shared - right };
}

/** A letter in cipher: a key is set on four wheels and tried, and what comes of it says how much of it was right. */
export class Cipher extends Work {
	readonly wheels: number[] = Array.from({ length: WHEELS }, (_, k) => k);
	readonly tried: Tried[] = [];
	private readonly key: readonly number[];
	private readonly free: number;

	constructor(a: Action, level: number, roll: () => number = Math.random) {
		super();
		this.key = Array.from({ length: WHEELS }, () => Math.floor(roll() * SIGNS));
		this.free = FREE + Math.floor(EASED * ease(a, level));
	}

	get done(): number {
		return Math.max(0, ...this.tried.map((t) => t.right)) / WHEELS;
	}

	/** How many keys may be tried yet without a flaw. */
	get spare(): number {
		return Math.max(0, this.free - this.tried.length);
	}

	turn(wheel: number): void {
		if (wheel in this.wheels && !this.finished) this.wheels[wheel] = (this.wheels[wheel] + 1) % SIGNS;
	}

	/** Tries the key that is set, unless it has been. */
	tries(): Tried | null {
		if (this.finished || this.spoiled || this.tried.some((t) => t.key.every((s, k) => s === this.wheels[k]))) return null;
		const one = { key: [...this.wheels], ...compare(this.wheels, this.key) };
		this.tried.push(one);
		if (one.right < WHEELS && this.tried.length > this.free) this.flaws++;
		return one;
	}
}
