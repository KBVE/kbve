import { ease } from './craft';
import { CELL, type Cells, type Spot } from './dungeon';
import type { Prop } from './props';
import { itemdb } from './rows';
import { action, type Action, type Done } from './skill';
import { stretches, type Station } from './station';
import type { words } from './words';

/** What there is to mend at a lift's station, each by the work on a ship's part that comes nearest to it. Nothing there fires, so there is no turret. */
export const WORKS = { winch: 'mend-drive', cells: 'mend-core', bell: 'mend-fittings', shelf: 'mend-cargo-rack', bench: 'mend-berth' } as const;
export type Work = keyof typeof WORKS;
export const KINDS = Object.keys(WORKS) as Work[];
export const mends = (w: Work): Action => action('engineering', WORKS[w] as Done);
export const NAMES: Record<Work, Parameters<typeof words>[0]> = { winch: 'station.winch', cells: 'station.cells', bell: 'station.bell', shelf: 'station.shelf', bench: 'station.bench' };

/** What all of them are mended with, which the clerk sells. */
export const PARTS = [...new Set(KINDS.flatMap((w) => (mends(w).inputs ?? []).map((i) => i.item_ref)))].sort((a, b) => cost(a) - cost(b)) as ('scrap-metal' | 'spare-battery')[];
export function cost(ref: string): number {
	return (itemdb as Record<string, { buy_price?: number }>)[ref]?.buy_price ?? 0;
}
/** What the government owes for one, in coins: what went into it, and half as many as it teaches. */
export const wage = (a: Action): number => (a.inputs ?? []).reduce((n, i) => n + cost(i.item_ref) * i.quantity, 0) + Math.round(a.xp_reward / 2);

/** How long one runs before it is worn again, in seconds. */
export const RUNS = 2400;
/** What one goes by in a save: the floor its station is on, and which it is. */
export const partOf = (level: number, w: Work) => `${level} ${w}`;

/** Where one is: its foot on the wall or the floor, and which way it faces. */
export interface Stood {
	work: Work;
	at: Spot;
	out: readonly [number, number];
}
/** Where a station has them: the bench is one of its settles, the shelf is over another, and the rest are on walls with nothing before them. */
export function stood(s: Station, open: Cells, props: readonly Prop[]): Stood[] {
	const near = (at: Spot, kind: Prop['kind'], far: number) => props.find((p) => p.kind === kind && Math.hypot(p.x - at.x, p.z - at.z) < far);
	const walls = stretches(s, open).filter(({ at, out }) => out[1] !== -1 && !near(at, 'door', CELL * 0.8));
	const sat = walls.filter(({ at }) => near(at, 'settle', CELL * 0.45));
	const free = walls.filter((w) => !sat.includes(w));
	const all: Stood[] = [];
	sat.slice(0, 2).forEach((w, i) => all.push({ work: i ? 'shelf' : 'bench', ...w }));
	free.slice(0, 3).forEach((w, i) => all.push({ work: (['winch', 'bell', 'cells'] as const)[i], ...w }));
	return all;
}

/** The sizes a part can be, as a share of half the board. */
export const SIZES = [0.13, 0.17, 0.21] as const;
/** How many parts turn each other, and where the spares lie. */
const LONG = 5;
export const TRAY = 0.74;
export const SPARES = [-0.45, 0, 0.45] as const;
/** How many mistakes ruin the parts it is mended with. */
export const BOTCHES = 3;
/** How often a worn part slips, in seconds, and how far, in radians, for a beginner at it and for someone who has outgrown it. */
const SLIPS = { each: 1.5, least: 0.34, most: 0.8 };
/** How quickly the first turns, in radians a second. */
const SPIN = 1.5;

export interface Wheel {
	u: number;
	v: number;
	size: number;
}
/** What a touch did: took the worn part out, or one that was sound; set one that fits, or one that does not. */
export type Touch = 'takes' | 'sound' | 'fits' | 'misfits' | null;

/** A mechanism laid open. Each part turns the next, and from the worn one on they all slip: the first that does is to be taken out, and one of its size set in its place. */
export class Mending {
	readonly wheels: Wheel[] = [];
	readonly spares: number[];
	worn: number;
	/** Whether the worn part is out. */
	out = false;
	/** How many were worn, and how many are mended. */
	readonly many: number;
	mended = 0;
	flaws = 0;
	private t = 0;
	private readonly slips: number;

	constructor(
		readonly a: Action,
		level: number,
		private readonly roll: () => number = Math.random,
	) {
		const easy = ease(a, level);
		this.slips = SLIPS.least + (SLIPS.most - SLIPS.least) * easy;
		this.many = a.required_level >= 6 ? 2 : 1;
		let last = -1;
		for (let k = 0; k < LONG; k++) {
			let n = Math.floor(roll() * SIZES.length);
			if (n === last) n = (n + 1) % SIZES.length;
			last = n;
			const size = SIZES[n];
			const was = this.wheels[k - 1];
			if (!was) this.wheels.push({ u: 0, v: 0, size });
			else {
				const a = (k % 2 ? 1 : -1) * (0.45 + 0.35 * roll());
				const far = (was.size + size) * 0.97;
				this.wheels.push({ u: was.u + Math.cos(a) * far, v: was.v + Math.sin(a) * far, size });
			}
		}
		const [lo, hi] = [Math.min(...this.wheels.map((w) => w.u - w.size)), Math.max(...this.wheels.map((w) => w.u + w.size))];
		const [low, high] = [Math.min(...this.wheels.map((w) => w.v - w.size)), Math.max(...this.wheels.map((w) => w.v + w.size))];
		for (const w of this.wheels) {
			w.u -= (lo + hi) / 2;
			w.v -= 0.22 + (low + high) / 2;
		}
		this.spares = SIZES.map((_, i) => i).sort(() => roll() - 0.5);
		this.worn = this.wears();
	}

	/** Never the first, which nothing turns but what drives it. */
	private wears(): number {
		return 1 + Math.floor(this.roll() * (LONG - 1));
	}

	get finished(): boolean {
		return this.mended >= this.many;
	}
	get botched(): boolean {
		return this.flaws >= BOTCHES;
	}
	get spotless(): boolean {
		return this.finished && !this.flaws;
	}
	get done(): number {
		return (this.mended + (this.out && !this.finished ? 0.5 : 0)) / this.many;
	}

	step(dt: number): void {
		this.t += dt;
	}

	/** Whether a part does what the one before it does not: slips. */
	slipping(k: number): boolean {
		return !this.finished && k >= this.worn;
	}

	/** How far round one is, in radians: each the other way from the one that turns it, the smaller the faster, and stopped past a gap. */
	turned(k: number): number {
		const way = k % 2 ? -1 : 1;
		const rate = (SPIN * SIZES[1]) / this.wheels[k].size;
		if (this.out && k >= this.worn) return 0;
		if (!this.slipping(k)) return way * rate * this.t;
		// It hangs, then jumps on to where it ought to be.
		const turn = (this.t / SLIPS.each) % 1;
		const lags = turn < 0.6 ? turn / 0.6 : 1 - (turn - 0.6) / 0.4;
		return way * (rate * this.t - ((this.slips * SIZES[1]) / this.wheels[k].size) * lags * 1.6);
	}

	/** Something touched at a place on the board. */
	touch(u: number, v: number): Touch {
		if (this.finished || this.botched) return null;
		if (!this.out) {
			const k = this.wheels.findIndex((w) => Math.hypot(w.u - u, w.v - v) < w.size);
			if (k < 0) return null;
			if (k !== this.worn) {
				this.flaws++;
				return 'sound';
			}
			this.out = true;
			return 'takes';
		}
		const at = SPARES.findIndex((x) => Math.hypot(x - u, TRAY - v) < SIZES[2]);
		if (at < 0) return null;
		if (SIZES[this.spares[at]] !== this.wheels[this.worn].size) {
			this.flaws++;
			return 'misfits';
		}
		this.out = false;
		this.mended++;
		if (!this.finished) this.worn = this.wears();
		return 'fits';
	}
}
