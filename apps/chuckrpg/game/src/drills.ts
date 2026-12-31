import { ease } from './craft';
import { Work, long } from './hide';
import { action, type Action, type Done, type Skill } from './skill';

type Roll = () => number;
/** What is practiced in the yard, whose skill it is and by which row. */
export const DRILLS = { pell: ['swordsmanship', 'drill-at-the-pell'], wisp: ['wandcraft', 'hold-a-wisp'], bones: ['necromancy', 'bind-the-restless'] } as const satisfies Record<string, readonly [Skill, string]>;
export type Drill = keyof typeof DRILLS;
export const drill = (of: Drill): Action => action(DRILLS[of][0], DRILLS[of][1] as Done);

/** The places on a pell that are called, across and up from its middle, in metres. */
export const MARKS: readonly { x: number; y: number }[] = [{ x: -0.13, y: 0.42 }, { x: 0.13, y: 0.42 }, { x: -0.15, y: 0.08 }, { x: 0.15, y: 0.08 }, { x: 0, y: -0.28 }];
/** How many blows a bout has, how long each is called for at first and how much shorter with every one, how many calls in ten are feints, and how near a mark a blow has to land, in metres. */
const BOUT = { blows: 12, calls: 1.25, quickens: 0.965, feints: 0.25 };
const LANDS = 0.13;

export type Hit = 'lands' | 'wide' | 'feint';

/** A bout at the pell: the place that lights up is struck before it goes dark, and one that lights red is left alone. */
export class Pell extends Work {
	landed = 0;
	at = 0;
	feint = false;
	/** How much of the call is left, 1 to 0. */
	left = 1;
	private readonly calls: number;
	private readonly roll: Roll;

	constructor(a: Action, level: number, roll: Roll = Math.random) {
		super();
		this.roll = roll;
		this.calls = BOUT.calls * (1 + 0.35 * ease(a, level));
		this.at = Math.floor(roll() * MARKS.length);
	}

	get done(): number {
		return this.landed / BOUT.blows;
	}

	private next(): void {
		this.at = (this.at + 1 + Math.floor(this.roll() * (MARKS.length - 1))) % MARKS.length;
		// Never two feints together.
		this.feint = !this.feint && this.roll() < BOUT.feints;
		this.left = 1;
	}

	/** Says so if a place went dark that should have been struck. */
	step(dt: number): 'late' | null {
		if (this.finished || this.spoiled) return null;
		this.left -= dt / (this.calls * BOUT.quickens ** this.landed);
		if (this.left > 0) return null;
		const late = !this.feint;
		if (late) this.flaws++;
		this.next();
		return late ? 'late' : null;
	}

	strike(p: { x: number; y: number }): Hit {
		const mark = MARKS[this.at];
		const lands = Math.hypot(p.x - mark.x, p.y - mark.y) <= LANDS;
		if (lands && !this.feint) {
			this.landed++;
			this.next();
			return 'lands';
		}
		this.flaws++;
		if (!lands) return 'wide';
		this.next();
		return 'feint';
	}
}

/** How far a wisp goes from the middle of its ring, in metres, how near it the mind has to be to hold it, and how fast it frays when that is elsewhere. */
export const ROAMS = 0.42;
const HOLDS = { least: 0.085, more: 0.035 };
const FRAYS = 0.55;

/** A wisp held by the mind alone: it wanders and darts, and is kept in view with the will on it until it is spent. */
export class Wisp extends Work {
	/** How far it is worn down, and how much hold there still is on it, 0 to 1. */
	private spent = 0;
	hold = 0.6;
	at = { x: 0, y: 0 };
	readonly near: number;
	private t: number;
	private readonly lasts: number;

	constructor(a: Action, level: number, roll: Roll = Math.random) {
		super();
		this.t = roll() * 60;
		this.near = HOLDS.least + HOLDS.more * ease(a, level);
		this.lasts = long(a, level);
		this.roams();
	}

	get done(): number {
		return this.spent;
	}

	/** The way it goes: a slow round with a dart in it every few seconds. */
	private roams(): void {
		const t = this.t + 0.5 * Math.sin(this.t * 1.3);
		this.at = { x: ROAMS * (0.62 * Math.sin(t * 0.9) + 0.38 * Math.sin(t * 2.3 + 1)), y: ROAMS * (0.6 * Math.cos(t * 1.1 + 0.6) + 0.4 * Math.sin(t * 1.9)) * 0.8 };
	}

	/** `p` is where the mind is on, if anywhere. Says so if it got away. */
	step(dt: number, p: { x: number; y: number } | null, holds: boolean): 'holds' | 'frays' | 'away' {
		if (this.finished || this.spoiled) return 'frays';
		this.t += dt;
		this.roams();
		if (holds && p && Math.hypot(p.x - this.at.x, p.y - this.at.y) <= this.near) {
			this.hold = Math.min(1, this.hold + dt * 0.8);
			this.spent = Math.min(1, this.spent + dt / this.lasts);
			return 'holds';
		}
		this.hold -= dt * FRAYS;
		if (this.hold > 0) return 'frays';
		this.hold = 0.6;
		this.flaws++;
		return 'away';
	}
}

/** How many lights have to be kept, how long, how fast each drifts at the most, as a share of the way out, and how fast it is drawn back. */
export const LIGHTS = 3;
const DRIFTS = { least: 0.055, more: 0.075, quickens: 0.6 };
const DRAWS = 0.75;

/** The restless bound to a cairn: each light drifts off at a pace of its own, and is drawn back by turning to it before it is out of the ring. */
export class Binding extends Work {
	/** How far out each is, 0 to 1. */
	readonly out: number[];
	private readonly paces: number[];
	private kept = 0;
	private readonly lasts: number;

	constructor(a: Action, level: number, roll: Roll = Math.random) {
		super();
		const slow = 1 - 0.3 * ease(a, level);
		this.out = Array.from({ length: LIGHTS }, () => 0.2 + 0.2 * roll());
		this.paces = this.out.map(() => (DRIFTS.least + DRIFTS.more * roll()) * slow);
		this.lasts = (a.duration_ms ?? 18000) / 1000;
	}

	get done(): number {
		return this.kept;
	}

	/** `at` is which the player draws to them, or null. Says which got away, if one has. */
	step(dt: number, at: number | null): number | null {
		if (this.finished || this.spoiled) return null;
		this.kept = Math.min(1, this.kept + dt / this.lasts);
		const quick = 1 + DRIFTS.quickens * this.kept;
		let away: number | null = null;
		for (let k = 0; k < LIGHTS; k++) {
			this.out[k] = Math.max(0, this.out[k] + (k === at ? -DRAWS : this.paces[k] * quick) * dt);
			if (this.out[k] < 1) continue;
			this.out[k] = 0.35;
			this.flaws++;
			away = k;
		}
		return away;
	}
}
