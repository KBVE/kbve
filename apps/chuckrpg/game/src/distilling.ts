import { ease } from './craft';
import { Work, long } from './hide';
import { action, type Action } from './skill';

/** What is run through a still, the easiest first. */
export const RUNS = [action('alchemy', 'distil-lavender-oil'), action('alchemy', 'distil-honey-spirit')] as const;
/** The still, west of the training yard's road. */
export const STILL = { x: -13, z: 75, yaw: Math.PI / 2 };

/** How quickly a fire that is fanned heats the pot and one that is let be cools it, per second, and between what heats it runs. */
const HEATS = { fanned: 0.34, still: 0.2 };
export const RUN = { low: 0.42, high: 0.74, eased: 0.08 };
/** Where the heart of a run begins and ends, as shares of it: at the least, and by how much more; and over how much of it the one turns to the other. */
const HEART = { from: 0.16, to: 0.7, more: 0.12 };
export const TURNS = 0.05;
/** How much of a run may go in the wrong flask before that is a flaw; twice as much in the right one makes up for it. */
const SPILLS = 0.06;

export type Part = 'heads' | 'heart' | 'tails';
export type Drip = 'boils' | 'taints' | 'wastes';

/** A run of a still: the fire is fanned to keep it dripping and no more, and only what runs clear is let into the flask. */
export class Distilling extends Work {
	heat = 0.2;
	/** How much of it has come over, 0 to 1. */
	over = 0;
	/** Whether the good flask is under the spout. */
	keeps = false;
	/** How much of the heart is in the flask. */
	kept = 0;
	private wrong = 0;
	private readonly lasts: number;
	private readonly high: number;
	private readonly from: number;
	private readonly to: number;

	constructor(a: Action, level: number, roll: () => number = Math.random) {
		super();
		this.lasts = long(a, level);
		this.high = RUN.high + RUN.eased * ease(a, level);
		this.from = HEART.from + HEART.more * roll();
		this.to = HEART.to + HEART.more * roll();
	}

	get done(): number {
		return this.over;
	}

	get band(): { low: number; high: number } {
		return { low: RUN.low, high: this.high };
	}

	get part(): Part {
		return this.over < this.from ? 'heads' : this.over < this.to ? 'heart' : 'tails';
	}

	/** How clear the drip is, 0 cloudy to 1. */
	get clear(): number {
		return Math.max(0, Math.min(1, (this.over - this.from) / TURNS + 0.5, (this.to - this.over) / TURNS + 0.5));
	}

	/** How fast it drips, 0 to 1. */
	get drips(): number {
		return this.heat < RUN.low ? 0 : Math.min(1, 0.5 + (this.heat - RUN.low) / (this.high - RUN.low));
	}

	step(dt: number, { holds, strikes }: { holds: boolean; strikes: boolean }): Drip | null {
		if (this.finished || this.spoiled) return null;
		if (strikes) this.keeps = !this.keeps;
		this.heat = Math.max(0, this.heat + dt * (holds ? HEATS.fanned : -HEATS.still));
		if (this.heat >= 1) {
			this.heat = RUN.low;
			this.flaws++;
			return 'boils';
		}
		const by = Math.min(1 - this.over, (dt * this.drips) / this.lasts);
		const heart = this.part === 'heart';
		this.over += by;
		if (this.over > 1 - 1e-6) this.over = 1;
		if (heart === this.keeps) {
			if (heart) this.kept += by;
			this.wrong = Math.max(0, this.wrong - by / 2);
			return null;
		}
		this.wrong += by;
		if (this.wrong < SPILLS) return null;
		this.wrong = 0;
		this.flaws++;
		return heart ? 'wastes' : 'taints';
	}
}
