import { ease } from './craft';
import { Work, long } from './hide';
import { action, type Action } from './skill';

type Roll = () => number;
export const KEEPS = action('farming', 'draw-honeycomb');
/** The hives by the garden, and how long the bees of one take to fill it again, in seconds. */
export const HIVES: readonly { x: number; z: number; yaw: number }[] = [{ x: 26, z: 100.1, yaw: -1.35 }, { x: 26.5, z: 101.9, yaw: -1.55 }, { x: 26, z: 104.6, yaw: -1.8 }];
export const FILLS = KEEPS.regrow_seconds!;
/** How many combs are drawn from a hive. */
export const COMBS = 3;

/** How quickly bees are angered by a comb that is drawn, by one that is let be, and while they are roused, per second. */
const ANGERS = { drawn: 0.2, still: -0.05, roused: 3.2 };
/** What a puff of smoke takes off that and leaves in the hive, and how quickly that clears, per second. */
const PUFF = { calms: 0.34, stays: 0.42, clears: 0.16 };
/** How long they are quiet and how long roused, in seconds: at the least, and by how much more. */
const QUIET = { least: 1.6, more: 1.8 };
const ROUSED = 0.9;

export type Hum = 'comb' | 'stings' | 'chokes';

/** Honeycomb drawn from a hive: slowly, with a hand kept still while the bees are roused, and with smoke but not too much of it. */
export class Drawing extends Work {
	anger = 0.1;
	smoke = 0;
	roused = false;
	/** How many combs are out, and how far out the next is, 0 to 1. */
	drawn = 0;
	out = 0;
	private turns: number;
	private readonly each: number;
	private readonly meek: number;
	private readonly roll: Roll;

	constructor(a: Action, level: number, roll: Roll = Math.random) {
		super();
		this.roll = roll;
		this.each = long(a, level) / COMBS;
		this.meek = 1 - 0.35 * ease(a, level);
		this.turns = QUIET.least + QUIET.more * roll();
	}

	get done(): number {
		return (this.drawn + this.out) / COMBS;
	}

	step(dt: number, { holds, strikes }: { holds: boolean; strikes: boolean }): Hum | null {
		if (this.finished || this.spoiled) return null;
		this.turns -= dt;
		if (this.turns <= 0) {
			this.roused = !this.roused;
			this.turns = this.roused ? ROUSED : QUIET.least + QUIET.more * this.roll();
		}
		this.smoke = Math.max(0, this.smoke - dt * PUFF.clears);
		if (strikes) {
			this.anger = Math.max(0, this.anger - PUFF.calms);
			this.smoke += PUFF.stays;
			if (this.smoke > 1) {
				this.smoke = 0.5;
				this.flaws++;
				return 'chokes';
			}
		}
		this.anger = Math.max(0, this.anger + dt * (holds ? ANGERS.drawn * this.meek * (this.roused ? ANGERS.roused : 1) : ANGERS.still));
		if (this.anger >= 1) {
			this.anger = 0.45;
			this.flaws++;
			return 'stings';
		}
		if (!holds) return null;
		this.out += dt / this.each;
		if (this.out < 1) return null;
		this.drawn++;
		this.out = 0;
		return 'comb';
	}
}
