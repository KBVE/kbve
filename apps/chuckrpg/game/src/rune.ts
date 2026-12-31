import { ease } from './craft';
import type { Action } from './skill';

export type At = readonly [u: number, v: number];
/** What is drawn in one go of the pen, as places on the page, from -1 to 1 across and up. */
export type Stroke = readonly At[];

const round = (x: number, y: number, r: number, from: number, to: number, tall = r, steps = 16): At[] => Array.from({ length: steps + 1 }, (_, i) => (([a]) => [x + Math.cos(a) * r, y + Math.sin(a) * tall] as const)([from + ((to - from) * i) / steps]));
const PI = Math.PI;
const legs = [0.62, 0.22, -0.22, -0.62];

/** How each is drawn, stroke by stroke, as its item says it looks. */
export const GLYPHS: Record<string, readonly Stroke[]> = {
	'heal-rune': [round(0, 0, 0.6, PI / 2, PI * 2.5, 0.6, 28)],
	'holy-shield-rune': [[[0, 0.72], [0, -0.72]], [[-0.48, 0.24], [0.48, 0.24]]],
	'venom-bolt-rune': [[[0.42, 0.7], [0.1, 0.62], [-0.2, 0.42], [-0.3, 0.16], [-0.08, 0], [0.2, -0.12], [0.3, -0.36], [0.08, -0.58], [-0.42, -0.7]]],
	'summon-minion-rune': [[[0.12, 0.74], [-0.16, 0.44], [0.2, 0.16], [-0.24, -0.14], [0.14, -0.42], [-0.08, -0.74]], [[-0.55, 0.3], [-0.55, -0.3]], [[0.55, 0.3], [0.55, -0.3]]],
	'sigil-of-the-edge': [[[-0.6, 0.6], [0.6, 0.6], [0.6, -0.6], [-0.6, -0.6], [-0.6, 0.6]]],
	'sigil-of-the-ward': [round(0, 0, 0.66, PI / 2, PI * 2.5, 0.66, 28), [[0, 0.3], [0.26, 0], [0, -0.3], [-0.26, 0], [0, 0.3]]],
	'sigil-of-the-well': [Array.from({ length: 41 }, (_, i): At => (([a, r]) => [Math.cos(a) * r, Math.sin(a) * r])([PI / 2 - (i / 40) * PI * 5, 0.74 - (i / 40) * 0.6]))],
	'sigil-of-the-spider': [...legs.map((y): Stroke => [[-0.14, y * 0.35], [-0.5, y * 0.8 + 0.12], [-0.74, y]]), ...legs.map((y): Stroke => [[0.14, y * 0.35], [0.5, y * 0.8 + 0.12], [0.74, y]])],
	'sigil-of-the-shade': [[[-0.46, -0.7], [-0.46, 0.2], ...round(0, 0.24, 0.46, PI, 0, 0.46, 12), [0.46, -0.7]], [[0.46, -0.7], [0.23, -0.46], [0, -0.7], [-0.23, -0.46], [-0.46, -0.7]], [[-0.3, 0.24], [-0.1, 0.24]], [[0.1, 0.24], [0.3, 0.24]]],
	'sigil-of-the-tide': [[[-0.62, 0.1], ...round(0, 0.1, 0.62, PI, 0, 0.56, 14), [-0.62, 0.1]], ...[-0.4, 0, 0.4].map((x): Stroke => [[x, 0.1], [x + 0.12, -0.16], [x - 0.12, -0.42], [x, -0.72]])],
	'sigil-of-crossed-blades': [[[-0.62, 0.68], [0.62, -0.6]], [[0.62, 0.68], [-0.62, -0.6]], [[0.26, -0.56], [0.58, -0.24]], [[-0.26, -0.56], [-0.58, -0.24]]],
	'sigil-of-the-bulwark': [[[-0.58, 0.56], [0.58, 0.56], [0.52, -0.12], [0, -0.74], [-0.52, -0.12], [-0.58, 0.56]], [[0, 0.8], [0, -0.42]], [[-0.24, 0.3], [0.24, 0.3]]],
	'sigil-of-the-magus': [[[-0.42, -0.3], [-0.12, 0.34], [0.2, 0.76], [0.2, 0.3], [0.42, -0.3]], [[-0.78, -0.36], [-0.3, -0.56], [0.3, -0.56], [0.78, -0.36], [0.3, -0.2], [-0.3, -0.2], [-0.78, -0.36]]],
};

/** How far off the line the pen may go, for a beginner at the glyph and for someone who has outgrown it. */
const OFF = { least: 0.13, most: 0.2 };
/** How many blots spoil the page. */
export const BLOTS = 3;
/** From which level a glyph fades from the page and is drawn from memory, and how long it stays before it does, in seconds, for each stroke. */
const MEMORY = 10;
const STAYS = { first: 1.6, each: 0.9, fades: 0.7 };
/** How far on along a line the pen is looked for, so that a line that crosses itself is not cut short. */
const ON = 0.3;

const far = (a: At, b: At) => Math.hypot(a[0] - b[0], a[1] - b[1]);
export const long = (s: Stroke): number => s.reduce((n, p, i) => n + (i ? far(s[i - 1], p) : 0), 0);
/** The place so far along a stroke. */
export function along(s: Stroke, d: number): At {
	for (let i = 1; i < s.length; i++) {
		const l = far(s[i - 1], s[i]);
		if (d <= l) return [s[i - 1][0] + ((s[i][0] - s[i - 1][0]) * d) / l, s[i - 1][1] + ((s[i][1] - s[i - 1][1]) * d) / l];
		d -= l;
	}
	return s[s.length - 1];
}

/** What the pen just did: began a stroke, went on along it, ended it, or blotted the page by leaving the line, lifting off it, or going to the wrong one. */
export type Pen = 'begins' | 'draws' | 'ends' | 'strays' | 'lifts' | 'wrong' | null;

/** A glyph being drawn on a page: every stroke in its order, from its start to its end without lifting or leaving the line. */
export class Tracing {
	/** Which stroke is next, and how far along it the pen is. */
	stroke = 0;
	at = 0;
	down = false;
	blots = 0;
	/** How often a glyph that had faded was looked up again. */
	looks = 0;
	private held = false;
	private t = 0;
	readonly off: number;
	private readonly known: number;

	constructor(
		readonly glyph: readonly Stroke[],
		readonly a: Action,
		level: number,
	) {
		const easy = ease(a, level);
		this.off = OFF.least + (OFF.most - OFF.least) * easy;
		this.known = a.required_level < MEMORY ? 1 : 0.45 * easy;
	}

	get finished(): boolean {
		return this.stroke >= this.glyph.length;
	}
	get spoilt(): boolean {
		return this.blots >= BLOTS;
	}
	get spotless(): boolean {
		return this.finished && !this.blots && !this.looks;
	}
	get done(): number {
		return Math.min(1, (this.stroke + (this.down ? this.at / long(this.glyph[this.stroke]) : 0)) / this.glyph.length);
	}
	/** How much of the glyph still to be drawn is to be seen, 0 to 1. */
	get shown(): number {
		return Math.max(this.known, Math.min(1, 1 - (this.t - STAYS.first - STAYS.each * this.glyph.length) / STAYS.fades));
	}

	step(dt: number): void {
		this.t += dt;
	}

	/** Has the glyph shown again. */
	again(): void {
		if (this.shown > 0.9) return;
		this.looks++;
		this.t = STAYS.first;
	}

	private blot(why: Pen): Pen {
		this.blots++;
		[this.down, this.at] = [false, 0];
		return why;
	}

	/** Where the pen is this frame, null off the page, and whether it is pressed to it. */
	pen(to: At | null, held: boolean): Pen {
		const fresh = held && !this.held;
		this.held = held;
		if (this.finished || this.spoilt) return null;
		const s = this.glyph[this.stroke];
		const all = long(s);
		if (!this.down) {
			if (!fresh || !to) return null;
			if (far(to, s[0]) <= this.off * 1.4) {
				[this.down, this.at] = [true, 0];
				return 'begins';
			}
			return this.blot('wrong');
		}
		if (!held || !to) return this.blot('lifts');
		// The nearest place on along the line from where the pen was, as it is moved quickly.
		let [best, near] = [this.at, Infinity];
		for (let d = this.at; d <= Math.min(all, this.at + ON) + 1e-6; d += 0.015) {
			const n = far(to, along(s, d));
			if (n < near - 1e-6) [best, near] = [d, n];
		}
		if (near > this.off) return this.blot('strays');
		this.at = best;
		if (all - best > this.off * 0.9) return 'draws';
		[this.down, this.at] = [false, 0];
		this.stroke++;
		return 'ends';
	}
}
