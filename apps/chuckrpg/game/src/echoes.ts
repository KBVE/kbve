import { ease } from './craft';
import { Work } from './hide';
import { action, type Action } from './skill';

export const HEARS = action('enchanting', 'answer-the-stones');
/** The ring of stones, and how far out they stand, in metres. */
export const RING = { x: -6, z: 106, yaw: Math.PI / 2, r: 1.5 };
export const STONES = 5;
/** Where a stone stands from the middle, all of them before whoever stands at the open side. */
export const stoneAt = (k: number) => {
	const a = ((k - (STONES - 1) / 2) / (STONES - 1)) * Math.PI * 0.95;
	return { x: Math.sin(a) * RING.r, z: -Math.cos(a) * RING.r, turn: -a };
};
/** How many the first round has, how many rounds there are, how long each is lit at first, how much shorter every round, and the dark between, in seconds. */
const CALLS = { first: 3, rounds: 4, lit: 0.62, quickens: 0.88, dark: 0.16 };
const PAUSE = 0.7;

export type Answer = 'right' | 'wrong' | 'round';

/** Stones that light one after another and are to be touched in that order, one more every round. */
export class Echo extends Work {
	readonly calls: number[];
	round = 0;
	/** How many of the round have been answered; null while it is still being called. */
	answered: number | null = null;
	/** Which stone is lit by the call. */
	lit: number | null = null;
	private t = -PAUSE;
	private readonly slow: number;

	constructor(a: Action, level: number, roll: () => number = Math.random) {
		super();
		this.slow = 1 + 0.35 * ease(a, level);
		this.calls = [];
		// Never the same stone twice running, which could not be told apart.
		for (let k = 0; k < CALLS.first + CALLS.rounds - 1; k++) this.calls.push(k ? (this.calls[k - 1] + 1 + Math.floor(roll() * (STONES - 1))) % STONES : Math.floor(roll() * STONES));
	}

	get many(): number {
		return CALLS.first + this.round;
	}

	get done(): number {
		return this.round / CALLS.rounds;
	}

	step(dt: number): void {
		if (this.answered !== null || this.finished || this.spoiled) return;
		this.t += dt;
		const lit = CALLS.lit * this.slow * CALLS.quickens ** this.round;
		const k = Math.floor(this.t / (lit + CALLS.dark));
		this.lit = this.t >= 0 && k < this.many && this.t - k * (lit + CALLS.dark) < lit ? this.calls[k] : null;
		if (k >= this.many) this.answered = 0;
	}

	private calling(): void {
		[this.answered, this.lit, this.t] = [null, null, -PAUSE];
	}

	touch(k: number): Answer | null {
		if (this.answered === null || this.finished || this.spoiled) return null;
		if (this.calls[this.answered] !== k) {
			this.flaws++;
			this.calling();
			return 'wrong';
		}
		if (++this.answered < this.many) return 'right';
		this.round++;
		this.calling();
		return 'round';
	}
}
