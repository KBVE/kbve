import { ease } from './craft';
import { Work } from './hide';
import { action, type Action } from './skill';

export const BETS = action('thievery', 'find-the-pea');
/** The crate the cups are played on. */
export const TABLE = { x: 8, z: 85, yaw: Math.PI / 2, high: 0.72 };
export const CUPS = 3;
/** How often the pea has to be found, how long it is shown, how long a swap takes at first and how much quicker each find makes it, and how many swaps there are. */
const GAME = { finds: 3, shows: 1.1, swap: 0.52, quickens: 0.8, swaps: 5, more: 2 };
/** How long a lifted cup is looked at, in seconds. */
const LOOKS = 1;

export type Round = 'shows' | 'swaps' | 'asks' | 'lifts';

/** Three cups and a pea: it is shown, the cups change places, and it is found again, each time after quicker hands. */
export class Cups extends Work {
	/** Which cup is at each place, and which the pea is under. */
	readonly at: number[] = Array.from({ length: CUPS }, (_, k) => k);
	pea = 0;
	how: Round = 'shows';
	/** How far through what is being done it is, 0 to 1, and which places are changing. */
	t = 0;
	swap: [number, number] = [0, 1];
	/** The place that was lifted last. */
	lifted = 0;
	found = 0;
	private left = 0;
	private readonly slow: number;
	private readonly roll: () => number;

	constructor(a: Action, level: number, roll: () => number = Math.random) {
		super();
		this.roll = roll;
		this.slow = 1 + 0.4 * ease(a, level);
		this.pea = Math.floor(roll() * CUPS);
	}

	get done(): number {
		return this.how === 'lifts' ? Math.min(this.found / GAME.finds, 0.99) : this.found / GAME.finds;
	}

	private get takes(): number {
		return this.how === 'shows' ? GAME.shows : this.how === 'lifts' ? LOOKS : GAME.swap * this.slow * GAME.quickens ** this.found;
	}

	/** Which place the pea is at. */
	get under(): number {
		return this.at.indexOf(this.pea);
	}

	private deals(): void {
		const one = Math.floor(this.roll() * CUPS);
		this.swap = [one, (one + 1 + Math.floor(this.roll() * (CUPS - 1))) % CUPS];
	}

	step(dt: number): void {
		if (this.how === 'asks' || this.finished || this.spoiled) return;
		this.t += dt / this.takes;
		if (this.t < 1) return;
		this.t = 0;
		if (this.how === 'lifts') this.how = 'shows';
		else if (this.how === 'shows') {
			this.how = 'swaps';
			this.left = GAME.swaps + this.found * GAME.more;
			this.deals();
		} else {
			const [a, b] = this.swap;
			[this.at[a], this.at[b]] = [this.at[b], this.at[a]];
			if (--this.left) this.deals();
			else this.how = 'asks';
		}
	}

	/** Lifts the cup at a place. */
	lifts(place: number): 'found' | 'empty' | null {
		if (this.how !== 'asks' || !(place in this.at)) return null;
		[this.lifted, this.how, this.t] = [place, 'lifts', 0];
		if (place === this.under) {
			this.found++;
			return 'found';
		}
		this.flaws++;
		return 'empty';
	}
}
