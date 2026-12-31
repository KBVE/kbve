import { ease } from './craft';
import { Work } from './hide';
import { action, type Action } from './skill';

export const ROOTS = action('foraging', 'root-out-truffles');
/** Where truffles grow, how far about each stake they may lie, in metres, and how long one takes to have more, in seconds. */
export const GROVES: readonly { x: number; z: number }[] = [{ x: -40, z: 82 }, { x: -37, z: 100 }, { x: -46, z: 97 }];
export const REACH = 6;
export const REGROWS = ROOTS.regrow_seconds!;
/** How many are in the ground, how many holes a novice digs before each is a flaw, and how near a hole has to be, in metres. */
const MANY = 3;
const FREE = 4;
const EASED = 3;
export const NIGH = 0.75;
/** From how far off one is smelt, in metres. */
const SMELT = 12;

export type Dug = 'truffle' | 'close' | 'nothing';

/** Truffles under leaves: the smell of the nearest grows as it is walked toward, and is to be dug where it is strongest. */
export class Rooting extends Work {
	readonly hid: { x: number; z: number; out: boolean }[];
	readonly holes: { x: number; z: number; found: boolean }[] = [];
	private missed = 0;
	private readonly free: number;

	constructor(a: Action, level: number, roll: () => number = Math.random) {
		super();
		this.free = FREE + Math.floor(EASED * ease(a, level));
		this.hid = [];
		// Each in a third of the round of its own, so that no two lie in one place.
		for (let k = 0; k < MANY; k++) {
			const [turn, r] = [((k + 0.15 + 0.7 * roll()) / MANY) * Math.PI * 2, 1.6 + (REACH - 2) * Math.sqrt(roll())];
			this.hid.push({ x: Math.cos(turn) * r, z: Math.sin(turn) * r, out: false });
		}
	}

	get done(): number {
		return this.hid.filter((h) => h.out).length / MANY;
	}

	/** How many holes may be missed yet without a flaw. */
	get spare(): number {
		return Math.max(0, this.free - this.missed);
	}

	private far(x: number, z: number): number {
		return Math.min(...this.hid.filter((h) => !h.out).map((h) => Math.hypot(h.x - x, h.z - z)));
	}

	/** How strong the smell of the nearest is at a place, 0 to 1. */
	smell(x: number, z: number): number {
		return this.finished ? 0 : Math.max(0, 1 - this.far(x, z) / SMELT) ** 2;
	}

	digs(x: number, z: number): Dug | null {
		if (this.finished || this.spoiled || this.holes.some((h) => Math.hypot(h.x - x, h.z - z) < 0.3)) return null;
		const far = this.far(x, z);
		const found = far <= NIGH;
		this.holes.push({ x, z, found });
		if (found) {
			this.hid.find((h) => !h.out && Math.hypot(h.x - x, h.z - z) === far)!.out = true;
			return 'truffle';
		}
		if (++this.missed > this.free) this.flaws++;
		return far < NIGH * 2 ? 'close' : 'nothing';
	}
}
