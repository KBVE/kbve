import { ease } from './craft';
import { Work } from './hide';
import { action, type Action } from './skill';

export const PLUMBS = action('engineering', 'mend-pump');
/** The village pump. */
export const PUMP = { x: 13, z: 99, yaw: -Math.PI / 2, high: 1.32 };
/** How many pipes it has across and up. */
export const GRID = { w: 5, h: 4 };

/** The ways a pipe opens, as bits: up, right, down and left; and what each is a step toward. */
const [UP, RIGHT, DOWN, LEFT] = [1, 2, 4, 8];
const STEPS: Record<number, readonly [x: number, y: number, back: number]> = { [UP]: [0, 1, DOWN], [RIGHT]: [1, 0, LEFT], [DOWN]: [0, -1, UP], [LEFT]: [-1, 0, RIGHT] };
export const STRAIGHT = UP | DOWN;
export const BEND = UP | RIGHT;
export const turned = (mask: number, by = 1): number => Array.from({ length: by % 4 }).reduce<number>((m) => ((m << 1) | (m >> 3)) & 15, mask);

/** How long a pipe takes to fill, in seconds, and how much of the first wait there is after a leak. */
const FILLS = 0.38;
const AGAIN = 0.6;

export type Flow = 'leaks' | 'fills';

/** A pump whose pipes have come loose: they are turned until water has a way from the left to the right, before the valve gives. */
export class Plumbing extends Work {
	/** Which way each pipe opens, row by row from below. */
	readonly pipes: number[];
	readonly from: number;
	readonly to: number;
	/** How long until the valve gives, in seconds, and which pipes are full. */
	waits: number;
	readonly full: number[] = [];
	flows = false;
	private t = 0;
	private out = false;
	private readonly first: number;

	constructor(a: Action, level: number, roll: () => number = Math.random) {
		super();
		const { w, h } = GRID;
		const pick = (n: number) => Math.floor(roll() * n);
		[this.from, this.to] = [pick(h), pick(h)];
		// A way across that goes up or down a random way in each column.
		this.pipes = Array.from({ length: w * h }, () => (roll() < 0.6 ? BEND : STRAIGHT));
		let y = this.from;
		for (let x = 0; x < w; x++) {
			const next = x === w - 1 ? this.to : pick(h);
			for (let at = y; ; at += Math.sign(next - y)) {
				this.pipes[at * w + x] = y === next || (at !== y && at !== next) ? STRAIGHT : BEND;
				if (at === next) break;
			}
			y = next;
		}
		this.pipes.forEach((p, k) => (this.pipes[k] = turned(p, pick(4))));
		this.first = this.waits = ((a.duration_ms ?? 30000) / 1000) * (1 + 0.3 * ease(a, level));
	}

	get done(): number {
		return this.out ? 1 : (this.full.length / this.pipes.length) * 0.9;
	}

	/** The pipes water would fill from the left, in order, and whether it would come out on the right. */
	way(): { through: number[]; out: boolean } {
		const { w, h } = GRID;
		const through: number[] = [];
		let [x, y, enters] = [0, this.from, LEFT];
		while (x >= 0 && x < w && y >= 0 && y < h) {
			const mask = this.pipes[y * w + x];
			if (!(mask & enters)) return { through, out: false };
			through.push(y * w + x);
			const [dx, dy, back] = STEPS[mask & ~enters];
			[x, y, enters] = [x + dx, y + dy, back];
		}
		return { through, out: x === w && y === this.to };
	}

	/** Turns a pipe a quarter clockwise, unless it is full. */
	turn(k: number): boolean {
		if (!(k in this.pipes) || this.full.includes(k) || this.finished || this.spoiled) return false;
		this.pipes[k] = turned(this.pipes[k]);
		return true;
	}

	/** How much of the wait is left, 1 to 0. */
	get left(): number {
		return this.waits / this.first;
	}

	/** Opens the valve before it gives. */
	opens(): void {
		this.waits = 0;
	}

	step(dt: number): Flow | null {
		if (this.finished || this.spoiled) return null;
		if (!this.flows) {
			this.waits = Math.max(0, this.waits - dt);
			this.flows = !this.waits;
			return null;
		}
		this.t += dt;
		if (this.t < FILLS) return null;
		this.t = 0;
		const { through, out } = this.way();
		if (this.full.length < through.length) {
			this.full.push(through[this.full.length]);
			return 'fills';
		}
		if (out) {
			this.out = true;
			return null;
		}
		this.full.length = 0;
		this.flows = false;
		this.waits = this.first * AGAIN;
		this.flaws++;
		return 'leaks';
	}
}
