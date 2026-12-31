import type { Gauge } from './craft';
import type { Action } from './skill';

/** What the hands ask of work for a frame: a click, R, a digit, the mouse held, and how far across it is looked at, 0 to 1. */
export interface Asks {
	strikes: boolean;
	turns: boolean;
	answers: number | null;
	holds: boolean;
	across: number;
}
export const IDLE: Asks = { strikes: false, turns: false, answers: null, holds: false, across: 0.5 };

/** How many flaws work bears before it is lost. */
export const HOLD = 3;

/** Something being made by hand. `B` is what can come of a frame of it. */
export interface Work<B extends string = string> {
	readonly gauge: Gauge | null;
	readonly finished: boolean;
	/** Whether it is past saving, and what it was made of with it. */
	readonly lost: boolean;
	readonly flaws: number;
	step(dt: number, asks: Asks): B | null;
}
export const spotless = (w: Work): boolean => w.finished && !w.flaws;

/** How long a practised hand takes over it, in seconds. */
export const lasts = (a: Action, level: number): number => ((a.duration_ms ?? 1500) / 1000) * Math.max(0.6, 1 - (a.haste_per_level ?? 0) * Math.max(0, level - a.required_level));
