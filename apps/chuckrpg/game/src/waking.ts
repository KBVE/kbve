import { ease } from './craft';
import { Work } from './hide';
import type { Action } from './skill';

/** How many rings of light have to be caught, how wide the socket is that each closes on, as a share of half the page, and how far beside it a knock still catches one. */
const RINGS = { least: 4, per: 12 };
export const SOCKET = 0.4;
const NEAR = { least: 0.075, more: 0.05 };
/** How wide a ring opens and how small it is gone, as shares of half the page, how long the first takes from one to the other, in seconds, and how much quicker each after it is. */
const OPENS = 1.05;
const GONE = 0.12;
const QUICKENS = 0.93;

export type Knock = 'catches' | 'early' | 'late';

/** A crystal woken in its socket: rings of light close on it one after another, and each has to be struck as it meets the metal. */
export class Waking extends Work {
	caught = 0;
	/** How wide the ring is now. */
	ring = OPENS;
	readonly wants: number;
	readonly near: number;
	private readonly long: number;

	constructor(a: Action, level: number) {
		super();
		this.wants = RINGS.least + Math.floor(a.required_level / RINGS.per);
		this.near = NEAR.least + NEAR.more * ease(a, level);
		this.long = (a.duration_ms ?? 7000) / 1000 / RINGS.least;
	}

	get done(): number {
		return this.caught / this.wants;
	}

	/** Says so if a ring closed that nobody struck. */
	step(dt: number): 'late' | null {
		if (this.finished || this.spoiled) return null;
		this.ring -= (dt * (OPENS - GONE)) / (this.long * QUICKENS ** this.caught);
		if (this.ring > GONE) return null;
		this.flaws++;
		this.ring = OPENS;
		return 'late';
	}

	strike(): Knock {
		const by = this.ring - SOCKET;
		this.ring = OPENS;
		if (Math.abs(by) <= this.near) {
			this.caught++;
			return 'catches';
		}
		this.flaws++;
		return by > 0 ? 'early' : 'late';
	}
}
