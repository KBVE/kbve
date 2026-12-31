import { ease } from './craft';
import { FOLK } from './folk';
import type { Ref } from './pack';
import { itemdb } from './rows';
import { action, type Action } from './skill';

/** Whose pocket it is, as the profession has them. Nobody noble lives in the valley. */
export const mark = (who: (typeof FOLK)[number]): Action => action('thievery', who.sells ? 'pickpocket-merchant' : 'pickpocket-commoner');

/** A pocket's row, with only what there is in this world. */
export const pocket = (a: Action): Action => ({ ...a, outputs: (a.outputs ?? []).filter((o) => o.item_ref in itemdb) as (Action['outputs'] & { item_ref: Ref }[]) });

/** How much longer than its row says a pocket takes, since the hand is still for part of it. */
const LONGER = 1.7;
/** How long they are at ease for, at least and at most, how long they stir before they look round, and how long they look, in seconds. */
const EASY = [0.9, 2.3];
const STIRS = 0.5;
const LOOKS = 0.8;
/** How long after they look a hand may still move, in seconds. */
const QUICK = 0.12;

export type Does = 'easy' | 'stirs' | 'looks';

/** A hand on its way into a pocket: it goes on while the button is held, and must be still when they look round. */
export class Reaching {
	/** How far in it is, 0 to 1. */
	in = 0;
	flaws = 0;
	does: Does = 'easy';
	seen = false;
	private left: number;
	private readonly long: number;
	private readonly stirs: number;
	private moved = false;

	constructor(a: Action, level: number, private readonly roll: () => number = Math.random) {
		this.long = ((a.duration_ms ?? 1500) / 1000) * LONGER;
		this.stirs = STIRS + 0.35 * ease(a, level);
		this.left = this.easy();
	}

	private readonly easy = () => EASY[0] + (EASY[1] - EASY[0]) * this.roll();

	get finished(): boolean {
		return this.in >= 1 && !this.seen;
	}
	get spotless(): boolean {
		return this.finished && !this.flaws;
	}
	/** How wary they are, 0 to 1, for the bar. */
	get wary(): number {
		return this.does === 'looks' ? 1 : this.does === 'stirs' ? 0.55 + 0.3 * (1 - this.left / this.stirs) : 0.18;
	}

	step(dt: number, holds: boolean): void {
		if (this.finished || this.seen) return;
		this.left -= dt;
		if (this.left <= 0) {
			this.does = this.does === 'easy' ? 'stirs' : this.does === 'stirs' ? 'looks' : 'easy';
			this.left = this.does === 'easy' ? this.easy() : this.does === 'stirs' ? this.stirs : LOOKS;
			this.moved = false;
		}
		if (!holds) return;
		if (this.does === 'looks') {
			if (LOOKS - this.left > QUICK) this.seen = true;
			return;
		}
		// Whoever is still at it as they have half begun to turn was lucky.
		if (this.does === 'stirs' && this.left < this.stirs / 2 && !this.moved) {
			this.moved = true;
			this.flaws++;
		}
		this.in = Math.min(1, this.in + dt / this.long);
	}
}
