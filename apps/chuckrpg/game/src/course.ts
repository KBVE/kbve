import { blend, type Aim } from './moves';

const ease = (t: number) => t * t * (3 - 2 * t);

/** One stretch of a hand's way: how long it takes, where it ends (left out, the hand comes back to rest), and what it does on getting there. */
export interface Step {
	long: number;
	to?: () => Aim;
	does?: () => void;
}

/** A hand going through its steps one after another. */
export class Course {
	private n = 0;
	private t = 0;
	private from: Aim | null = null;
	/** Where the hand is this frame, and how far it is there rather than at rest, 0 to 1. */
	aim: Aim | null = null;
	out = 0;

	constructor(readonly steps: Step[]) {}

	get done(): boolean {
		return this.n >= this.steps.length;
	}

	/** Which step it is at. */
	get at(): number {
		return this.n;
	}

	/** Moves it on; says whether it is still going. */
	go(dt: number): boolean {
		this.t += dt;
		while (this.n < this.steps.length && this.t >= this.steps[this.n].long) {
			const step = this.steps[this.n];
			this.t -= step.long;
			this.from = step.to?.() ?? null;
			this.n++;
			step.does?.();
		}
		if (this.done) {
			this.out = 0;
			return false;
		}
		const { long, to } = this.steps[this.n];
		const t = this.t / long;
		const next = to?.() ?? null;
		const was = this.from;
		this.out = !next ? 1 - t : was ? 1 : t;
		this.aim = !next || !was ? (next ?? was) : blend(was, next, ease(t));
		return true;
	}
}
