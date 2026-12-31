import { ease } from './craft';
import { Work } from './hide';
import { action, type Action } from './skill';

export const CHARS = action('woodcutting', 'tend-charcoal-clamp');
/** Where the clamp stands, and how high and wide it is, in metres. */
export const CLAMP = { x: -15, z: 70, yaw: Math.PI / 2, high: 0.95, r: 0.95 };
/** The places on the side toward the player where the turf may give, as turns round it, 0 straight ahead, and how far up, 0 to 1. */
export const VENTS: readonly { turn: number; up: number }[] = [{ turn: -0.62, up: 0.34 }, { turn: -0.3, up: 0.62 }, { turn: 0, up: 0.3 }, { turn: 0.3, up: 0.62 }, { turn: 0.62, up: 0.34 }, { turn: 0, up: 0.86 }];

/** How long there is between one hole and the next at first, in seconds, how much shorter that comes to be, and how many in ten only steam. */
const OPENS = { first: 1.75, last: 0.95 };
const STEAMS = 0.35;
/** How long a hole burns before the wood catches, and how long one steams, in seconds. */
const CATCHES = 2.9;
const DRIES = 2.4;

export type Hole = { how: 'burns' | 'steams'; t: number };
export type Ember = 'catches' | 'closes' | 'chokes' | 'nothing';

/** A clamp of wood under turf: where it smokes blue it burns and is closed with a sod, and where it only steams white it is let be, or it goes out. */
export class Charring extends Work {
	readonly holes: (Hole | null)[] = VENTS.map(() => null);
	private burnt = 0;
	private next = 0.7;
	private last = -1;
	private readonly lasts: number;
	private readonly slow: number;
	private readonly roll: () => number;

	constructor(a: Action, level: number, roll: () => number = Math.random) {
		super();
		this.roll = roll;
		this.lasts = (a.duration_ms ?? 20000) / 1000;
		this.slow = 1 + 0.35 * ease(a, level);
	}

	get done(): number {
		return this.burnt;
	}

	/** How near the worst hole is to catching, 0 to 1. */
	get worst(): number {
		return Math.max(0, ...this.holes.map((h) => (h?.how === 'burns' ? h.t / (CATCHES * this.slow) : 0)));
	}

	step(dt: number): Ember | null {
		if (this.finished || this.spoiled) return null;
		this.burnt = Math.min(1, this.burnt + dt / this.lasts);
		this.next -= dt;
		const shut = this.holes.flatMap((h, k) => (h || k === this.last ? [] : [k]));
		if (this.next <= 0 && shut.length) {
			this.last = shut[Math.floor(this.roll() * shut.length)];
			this.holes[this.last] = { how: this.roll() < STEAMS ? 'steams' : 'burns', t: 0 };
			this.next = (OPENS.first + (OPENS.last - OPENS.first) * this.burnt) * this.slow;
		}
		let beat: Ember | null = null;
		this.holes.forEach((h, k) => {
			if (!h) return;
			h.t += dt;
			if (h.how === 'steams' && h.t >= DRIES) this.holes[k] = null;
			if (h.how !== 'burns' || h.t < CATCHES * this.slow) return;
			this.holes[k] = null;
			this.flaws++;
			beat = 'catches';
		});
		return beat;
	}

	/** Lays a sod on one of the places. */
	lays(k: number): Ember {
		const h = this.holes[k];
		if (!h || this.finished || this.spoiled) return 'nothing';
		this.holes[k] = null;
		if (h.how === 'burns') return 'closes';
		this.flaws++;
		return 'chokes';
	}
}
