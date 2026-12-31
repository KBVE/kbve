import { ease } from './craft';
import { actions, type Action } from './skill';

/** How many flaws a hide or a piece of leather bears before it is spoiled. */
export const BEARS = 3;
/** What a leatherworker makes. */
export const TANNED: ReadonlySet<string> = new Set([...actions('leatherworking'), ...actions('tailoring')].flatMap((a) => (a.outputs ?? []).map((o) => o.item_ref)));
type Roll = () => number;

/** How long the work takes, in seconds, for hands of a level. */
export const long = (a: Action, level: number): number => ((a.duration_ms ?? 5000) / 1000) * Math.max(0.5, 1 - (a.haste_per_level ?? 0) * Math.max(0, level - a.required_level));

/** Work that can be spoiled: how far it is done, 0 to 1, and its flaws. */
export abstract class Work {
	flaws = 0;
	abstract get done(): number;

	get spoiled(): boolean {
		return this.flaws >= BEARS;
	}

	get finished(): boolean {
		return this.done >= 1 && !this.spoiled;
	}

	get spotless(): boolean {
		return this.finished && !this.flaws;
	}
}

/** How many strokes take a skin off, how far to either side of one the knife may go, in metres, how far on it may be set down again, and how much further it may jump in a frame, as shares of a stroke. */
export const STROKES = 3;
const EDGE = { narrow: 0.045, eased: 0.03 };
const RESUMES = 0.12;
const JUMPS = 0.2;
/** How quickly the pull that is felt follows the knife, per second, and how much of the bar the quickest that does not cut through fills. */
const FEELS = 9;
export const PULL = 0.75;

export type Slice = 'idle' | 'cuts' | 'slips' | 'through';

/** The knife between hide and flesh: drawn along each stroke in turn with the button held, not off it and not too fast. */
export class Flensing extends Work {
	stroke = 0;
	/** How far along the stroke the cut is, 0 to 1. */
	cut = 0;
	/** How hard it is pulled: at `PULL` it is about to go through. */
	pull = 0;
	readonly wide: number;
	private readonly quickest: number;
	/** The knife is off the hide until the button is let go. */
	private lifted = false;
	private down = false;

	constructor(a: Action, level: number) {
		super();
		this.wide = EDGE.narrow + EDGE.eased * ease(a, level);
		this.quickest = (STROKES / long(a, level)) * (1.6 + 0.6 * ease(a, level));
	}

	get done(): number {
		return Math.min(1, (this.stroke + this.cut) / STROKES);
	}

	/** `along` is where on the stroke the knife is, 0 to 1, and `off` how far to the side of it, in metres. */
	step(dt: number, along: number, off: number, holds: boolean): Slice {
		if (!holds) this.lifted = this.down = false;
		const on = holds && !this.lifted && !this.finished && !this.spoiled;
		if (!on || !this.down) this.pull += -this.pull * (1 - Math.exp(-dt * FEELS));
		if (!on || !dt) return 'idle';
		if (!this.down) {
			this.down = off < this.wide && Math.abs(along - this.cut) < RESUMES;
			return 'idle';
		}
		if (off > this.wide) return this.flaw('slips');
		const on_by = Math.max(0, along - this.cut);
		this.pull += ((on_by / dt / this.quickest) * PULL - this.pull) * (1 - Math.exp(-dt * FEELS));
		if (this.pull > PULL || on_by > JUMPS) return this.flaw('through');
		this.cut = Math.max(this.cut, along);
		if (this.cut > 0.985) {
			[this.cut, this.lifted, this.down] = [0, true, false];
			this.stroke++;
		}
		return 'cuts';
	}

	private flaw(how: 'slips' | 'through'): Slice {
		this.flaws++;
		[this.lifted, this.down, this.pull] = [true, false, 0];
		return how;
	}
}

/** The fur on a pelt, in tufts: how many across and down. */
export const TUFTS = { across: 4, down: 7 };
/** How quickly the scraper bears down while the button is held, and lets up after, per second. */
const BEARS_DOWN = 0.75;
const LETS_UP = 3;

export type Scraped = 'idle' | 'light' | 'scrapes' | 'tears';

/** A scraper on a pelt: it bears harder the longer the button is held, and takes fur off where it goes only between too light and too hard. */
export class Scraping extends Work {
	press = 0;
	readonly band: { low: number; high: number };
	/** Which tufts are off. */
	readonly off: boolean[] = Array(TUFTS.across * TUFTS.down).fill(false);
	private lifted = false;
	private last: { u: number; h: number } | null = null;

	constructor(a: Action, level: number) {
		super();
		const more = 0.1 * ease(a, level);
		this.band = { low: 0.3 - more, high: 0.82 + more };
	}

	get done(): number {
		return this.off.filter(Boolean).length / this.off.length;
	}

	/** `at` is where on the pelt the scraper is, 0 to 1 across and up, or null off it. */
	step(dt: number, at: { u: number; h: number } | null, holds: boolean): Scraped {
		if (!holds) this.lifted = false;
		const on = holds && !this.lifted && at && !this.finished && !this.spoiled;
		this.press = Math.max(0, Math.min(1, this.press + (on ? BEARS_DOWN : -LETS_UP) * dt));
		const from = this.last;
		this.last = on ? at : null;
		if (!on) return 'idle';
		if (this.press > this.band.high) {
			this.flaws++;
			this.lifted = true;
			return 'tears';
		}
		if (this.press < this.band.low || !from) return 'light';
		// It takes fur off as it is drawn down, and only slides over it on the way up.
		if (at.h >= from.h) return 'light';
		const across = Math.min(TUFTS.across - 1, Math.floor(at.u * TUFTS.across));
		const row = (h: number) => Math.min(TUFTS.down - 1, Math.max(0, Math.floor((1 - h) * TUFTS.down)));
		let some = false;
		for (let k = row(from.h); k <= row(at.h); k++) {
			some ||= !this.off[k * TUFTS.across + across];
			this.off[k * TUFTS.across + across] = true;
		}
		return some ? 'scrapes' : 'light';
	}
}

/** The parts of a hide on the frame, which dry each at their own pace: how many across and down. */
export const PARTS = { across: 3, down: 2 };
/** How wet a part is that tans, how much a daub adds, how wet is sodden, and how dry it cracks. */
export const DAMP = { low: 0.25, high: 0.8 };
const DAUB = 0.5;
const SODDEN = 1.12;
const CRACKS = 0.03;
/** How quickly the slowest and the quickest part dries, per second. */
const DRIES = [0.07, 0.15];

export type Daub = 'takes' | 'sodden' | 'tanned';

/** A hide in the frame, daubed with bark liquor: each part tans while it is damp, cracks if it dries out and spoils if it is drowned. */
export class Tanning extends Work {
	readonly wet: number[];
	readonly tan: number[];
	private readonly dries: number[];
	private readonly long: number;

	constructor(a: Action, level: number, roll: Roll = Math.random) {
		super();
		const all = Array.from({ length: PARTS.across * PARTS.down });
		this.wet = all.map(() => 0.45 + roll() * 0.4);
		this.tan = all.map(() => 0);
		const slow = 1 - 0.35 * ease(a, level);
		this.dries = all.map(() => (DRIES[0] + (DRIES[1] - DRIES[0]) * roll()) * slow);
		this.long = long(a, level);
	}

	get done(): number {
		return this.tan.reduce((n, t) => n + t, 0) / this.tan.length;
	}

	daub(at: number): Daub {
		if (this.tan[at] >= 1) return 'tanned';
		this.wet[at] += DAUB;
		if (this.wet[at] <= SODDEN) return 'takes';
		this.wet[at] = 1;
		this.flaws++;
		return 'sodden';
	}

	/** Says which part has just cracked, if one has. */
	step(dt: number): number | null {
		let cracked: number | null = null;
		this.wet.forEach((wet, k) => {
			if (this.tan[k] >= 1) return;
			this.wet[k] = wet - this.dries[k] * dt;
			if (this.wet[k] > DAMP.low && this.wet[k] < DAMP.high) this.tan[k] = Math.min(1, this.tan[k] + dt / this.long);
			if (this.wet[k] > CRACKS || this.spoiled) return;
			this.wet[k] = DAMP.low + 0.1;
			this.flaws++;
			cracked = k;
		});
		return cracked;
	}
}

/** How far to the side of the seam the awl may go in, in metres, and how near the last hole is no new one, as a share of the way between two. */
export const ASIDE = 0.035;
const SAME = 0.25;

export type Stitch = 'holds' | 'near' | 'wide' | 'off';

/** The level past which a seam has no more holes in it. */
const LONGEST = 14;
/** Leather on the bench: holes through it with an awl along the seam, each as far from the last as the first two are from each other. */
export class Stitching extends Work {
	/** How far one hole is from the next, and how far off that is still even, as shares of the seam. */
	readonly gap: number;
	readonly spare: number;
	/** Where the holes are, 0 to 1 along the seam. */
	readonly holes: number[];

	constructor(a: Action, level: number) {
		super();
		this.gap = 1 / (6 + Math.min(LONGEST, a.required_level));
		this.spare = this.gap * (0.27 + 0.18 * ease(a, level));
		this.holes = [this.gap / 2, this.gap * 1.5];
	}

	get last(): number {
		return this.holes[this.holes.length - 1];
	}

	get done(): number {
		return this.last > 1 - this.gap ? 1 : (this.last - this.holes[1]) / (1 - this.gap - this.holes[1]);
	}

	/** The awl put in at a place along the seam, 0 to 1, and so far to the side of it, in metres. */
	pierce(along: number, off: number): Stitch {
		if (off > ASIDE) return this.flaw('off');
		const far = along - this.last;
		if (far < this.gap * SAME) return this.flaw('near');
		// Not taken, or one at the end would be the whole seam.
		if (far > this.gap + this.spare) return this.flaw('wide');
		this.holes.push(along);
		return far < this.gap - this.spare ? this.flaw('near') : 'holds';
	}

	private flaw(how: 'near' | 'wide' | 'off'): Stitch {
		this.flaws++;
		return how;
	}
}
