import { itemdb } from './rows';
import type { ShieldRef } from './shield';

/** How something wards off blows. */
export interface Ward {
	/** How much it takes before it is knocked aside. */
	much: number;
	/** How much of that comes back in a second. */
	mends: number;
	/** How far round it covers, as a cosine. */
	wide: number;
	/** How long it takes to come up, and how long after that a blow is turned rather than only stopped, in seconds. */
	rises: number;
	times: number;
	/** How much of their walk its bearer keeps behind it, 0 to 1. */
	walks: number;
	/** How long a shove with it takes, in seconds. */
	shoves?: number;
}

export const BLADE: Ward = { much: 45, mends: 20, wide: 0.62, rises: 0.1, times: 0.14, walks: 1 };
const ward = (ref: ShieldRef): Ward => {
	const s = itemdb[ref].shield;
	return { much: s.guard, mends: s.mends_per_second, wide: s.cover, rises: s.raise_seconds, times: s.parry_seconds, walks: s.pace, shoves: s.shove_seconds };
};
export const WARDS: Record<ShieldRef, Ward> = { buckler: ward('buckler'), 'round-shield': ward('round-shield'), 'wooden-shield': ward('wooden-shield'), 'iron-shield': ward('iron-shield'), 'kite-shield': ward('kite-shield'), 'gold-plated-shield': ward('gold-plated-shield') };

/** What each kind of blow takes of a guard, and a shove with the shield. */
export const COSTS = { sword: 20, bite: 16, fist: 10, torch: 14, arrow: 12, thrown: 14, sweep: 45, toss: 60, charge: 85, shove: 12 };

/** How long a guard that gave way is down, and how much of it there is after that, 0 to 1. */
export const DOWN = 1.1;
const LEAVES = 0.25;
/** How long after the last blow it begins to mend, in seconds. */
const WAITS = 0.8;
/** How long it must have been down for the next raising to turn a blow, in seconds. */
const APART = 0.4;
/** How long it shows that a blow was turned, in seconds. */
const SHINES = 0.3;

/** What becomes of a blow that meets a guard: it is turned, stopped, or stopped but knocks the guard aside. */
export type Met = 'turns' | 'holds' | 'breaks';

/** How much the player's guard has left. */
export class Guard {
	/** 0 to 1, of whatever is held up. */
	left = 1;
	/** How long it is still down, and how long it still shows that it turned a blow, in seconds. */
	broken = 0;
	shines = 0;
	private raised = false;
	private up = 0;
	private down = Infinity;
	private idle = Infinity;
	private fresh = false;

	/** `by` is what is held up, or would be. */
	update(dt: number, blocking: boolean, by: Ward): void {
		this.shines = Math.max(0, this.shines - dt);
		this.idle += dt;
		if (this.broken > 0) {
			this.broken = Math.max(0, this.broken - dt);
			if (!this.broken) this.left = LEAVES;
		}
		if (blocking && !this.broken) {
			if (this.raised) this.up += dt;
			else [this.raised, this.up, this.fresh] = [true, 0, this.down >= APART];
			this.down = 0;
			return;
		}
		this.raised = false;
		this.down += dt;
		if (!this.broken && this.idle > WAITS) this.left = Math.min(1, this.left + (by.mends * dt) / by.much);
	}

	/** Takes a blow, or returns null if it is not up. */
	meet(cost: number, by: Ward): Met | null {
		if (!this.raised || this.broken || this.up < by.rises) return null;
		this.idle = 0;
		if (this.fresh && this.up <= by.rises + by.times) {
			this.shines = SHINES;
			return 'turns';
		}
		this.left -= cost / by.much;
		if (this.left > 1e-6) return 'holds';
		[this.left, this.broken, this.raised] = [0, DOWN, false];
		return 'breaks';
	}

	/** Gives up some of it, if there is more than that. */
	spend(cost: number, by: Ward): boolean {
		if (this.broken || this.left * by.much <= cost) return false;
		this.left -= cost / by.much;
		this.idle = 0;
		return true;
	}

	renew(): void {
		[this.left, this.broken, this.raised, this.down, this.idle] = [1, 0, false, Infinity, Infinity];
	}
}
