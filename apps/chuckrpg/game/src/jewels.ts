import { ease } from './craft';
import { Work, long } from './hide';
import type { Action } from './skill';

type Roll = () => number;
export type Craft = 'round' | 'set' | 'plait';
/** The ways jewellery is worked, by what is made. */
const CRAFTS: Record<string, Craft> = { 'forge-iron-band': 'round', 'beat-silver-ring': 'round', 'set-amber-pendant': 'set', 'set-sapphire-ring': 'set', 'plait-wolf-tooth-necklace': 'plait', 'set-bone-ring': 'set', 'plait-knucklebone-necklace': 'plait', 'plait-rope': 'plait' };
export const craftOf = (a: Action): Craft | null => CRAFTS[a.ref] ?? null;

/** How many high spots a band has, how high one can be, how near the hammer it has to be to be struck, as a share of a turn, and how much quicker the band goes for each blow that lands. */
const SPOTS = { least: 4, per: 6 };
export const HIGH = 3;
const NEAR = { least: 0.032, more: 0.02 };
const QUICKENS = 1.035;

export type Tap = 'rounds' | 'flat';

/** A band turning on a mandrel under the hammer: each high spot has to be struck as it comes by, and good metal not at all. */
export class Rounding extends Work {
	/** How far round the band is, in turns. */
	turn = 0;
	/** Where the high spots are, in turns, and how high each stands. */
	readonly spots: { at: number; high: number }[];
	readonly near: number;
	private readonly all: number;
	private rate: number;

	constructor(a: Action, level: number, roll: Roll = Math.random) {
		super();
		const many = SPOTS.least + Math.floor(a.required_level / SPOTS.per);
		this.spots = Array.from({ length: many }, (_, k) => ({ at: (k + 0.5 + (roll() - 0.5) * 0.5) / many, high: 1 + Math.floor(roll() * HIGH) }));
		this.all = this.left;
		this.near = NEAR.least + NEAR.more * ease(a, level);
		this.rate = 1.6 / long(a, level);
	}

	private get left(): number {
		return this.spots.reduce((n, s) => n + s.high, 0);
	}

	get done(): number {
		return 1 - this.left / this.all;
	}

	/** How far a place of the band is from the hammer, in turns, below nothing while it is still to come. */
	from(at: number): number {
		const off = (at + this.turn) % 1;
		return off > 0.5 ? off - 1 : off;
	}

	step(dt: number): void {
		if (!this.finished && !this.spoiled) this.turn = (this.turn + this.rate * dt) % 1;
	}

	strike(): Tap {
		const spot = this.spots.find((s) => s.high && Math.abs(this.from(s.at)) <= this.near);
		if (!spot) {
			this.flaws++;
			return 'flat';
		}
		spot.high--;
		this.rate *= QUICKENS;
		return 'rounds';
	}
}

/** How many presses close a claw, and how far a stone may lean before it jumps out, in presses. */
export const CLOSES = 3;
const LEANS = { least: 1.3, more: 0.35 };

export type Press = 'closes' | 'jumps' | 'scratches';

/** A stone between claws that are closed on it a little at a time: each press pushes it over to the other side, and it jumps out if it goes too far. */
export class Setting extends Work {
	/** How far each claw is closed, in presses. */
	readonly shut: number[];
	readonly most: number;

	constructor(a: Action, level: number, roll: Roll = Math.random, readonly claws = 4 + (a.required_level >= 12 ? 1 : 0) + (a.required_level >= 16 ? 1 : 0)) {
		super();
		this.shut = Array(this.claws).fill(0);
		this.most = LEANS.least + LEANS.more * ease(a, level);
		// Two claws beside each other are begun, so that it leans from the start.
		const first = Math.floor(roll() * this.claws);
		this.shut[first] = 1;
	}

	get done(): number {
		return this.shut.reduce((n, s) => n + s, 0) / (this.claws * CLOSES);
	}

	/** Which way a claw stands from the stone. */
	way(k: number): { x: number; y: number } {
		const a = ((k + 0.5) / this.claws) * Math.PI * 2;
		return { x: Math.cos(a), y: Math.sin(a) };
	}

	/** Which way the stone leans and how far, in presses: away from the claws that are closed on it most. */
	get lean(): { x: number; y: number } {
		return this.shut.reduce((n, s, k) => ({ x: n.x - s * this.way(k).x, y: n.y - s * this.way(k).y }), { x: 0, y: 0 });
	}

	press(k: number): Press {
		if (this.shut[k] >= CLOSES) {
			this.flaws++;
			return 'scratches';
		}
		this.shut[k]++;
		const { x, y } = this.lean;
		if (Math.hypot(x, y) <= this.most) return 'closes';
		this.shut[k]--;
		this.flaws++;
		return 'jumps';
	}
}

/** How many crossings a cord has, how many of those to come are shown, and how long it holds before it goes slack, as a share of the work. */
const CROSSINGS = { least: 12, per: 2 };
export const SHOWN = 3;
const HOLDS = 0.5;
/** After how many crossings a tooth goes on. */
export const TOOTH = 3;

export type Cross = 'lies' | 'tangles';

/** A cord plaited of three strands by a pattern: one from either side goes over the middle, whichever is wanted there next, before what is plaited goes slack. */
export class Plaiting extends Work {
	/** Which strand lies on the left, in the middle and on the right. */
	strands: [number, number, number] = [0, 1, 2];
	/** Which strand has to come to the middle, each in turn, and which have. */
	readonly wants: number[] = [];
	laid = 0;
	/** How tight it still is, 1 to 0. */
	tight = 1;
	private readonly slack: number;

	constructor(a: Action, level: number, roll: Roll = Math.random) {
		super();
		const many = CROSSINGS.least + CROSSINGS.per * Math.floor(a.required_level / 4);
		let all: [number, number, number] = [...this.strands];
		let last = roll() < 0.5;
		for (let k = 0; k < many; k++) {
			// Mostly from one side and then the other, or it could be done without a look at the pattern.
			last = roll() < 0.7 ? !last : last;
			all = over(all, last);
			this.wants.push(all[1]);
		}
		this.slack = long(a, level) * HOLDS * (1 + 0.6 * ease(a, level));
	}

	get done(): number {
		return this.laid / this.wants.length;
	}

	/** Says so if it has gone slack. */
	step(dt: number): 'slack' | null {
		if (this.finished || this.spoiled) return null;
		this.tight -= dt / this.slack;
		if (this.tight > 0) return null;
		this.tight = 1;
		this.flaws++;
		return 'slack';
	}

	cross(left: boolean): Cross {
		const all = over(this.strands, left);
		if (all[1] !== this.wants[this.laid]) {
			this.flaws++;
			return 'tangles';
		}
		this.strands = all;
		this.laid++;
		this.tight = 1;
		return 'lies';
	}
}
const over = ([l, m, r]: readonly [number, number, number], left: boolean): [number, number, number] => (left ? [m, l, r] : [l, r, m]);
