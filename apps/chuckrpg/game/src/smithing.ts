import { ease, recipes as of } from './craft';
import type { Ref } from './pack';
import { action, actions, type Action, type Done } from './skill';

/** Where a smith's work is done. */
export type Facility = 'forge' | 'anvil';

/** What can be made at one. */
export const recipes = (at: Facility): Action[] => (at === 'forge' ? [...of('smithing', at), ...of('smithing', 'coal-heap')].sort((a, b) => a.required_level - b.required_level) : [...of('smithing', at), ...PACKS]);
/** What is only packed together, which takes no fire and no hammer. */
const PACKS = actions('smithing').filter((a) => a.ref.startsWith('compress-'));
export const packs = (a: Action): boolean => PACKS.includes(a);
/** What comes out of a pack of something when it is opened. A block of stone stays one. */
export function opened(ref: string): { ref: Ref; count: number } | null {
	const of = ref === 'stone-block' ? undefined : PACKS.find((a) => a.outputs![0].item_ref === ref)?.inputs![0];
	return of ? { ref: of.item_ref as Ref, count: of.quantity } : null;
}

/** How hot metal is, 0 to 1, for it to melt or move under the hammer, and past which it burns. The harder the metal the narrower, but never so narrow that a push of the bellows goes from under it to over it. */
export interface Band {
	low: number;
	high: number;
}
export const band = (a: Action, level: number): Band => {
	const half = Math.max(0.085, 0.13 - a.required_level * 0.003) + 0.04 * ease(a, level);
	return { low: 0.7 - half, high: 0.7 + half };
};

/** How quickly the fire heats on its own up to `IDLE`, what a push of the bellows gives it, and how quickly heat goes, per second. */
const IDLE = 0.35;
const WARMS = 0.5;
const PUSH = 0.13;
const BLOWN = 0.3;
const COOLS = 0.075;

/** What is seen of the work: how hot it is, 0 to 1, how far it is made, and its flaws. */
export interface Wrought {
	heat: number;
	band: Band;
	done: number;
	flaws: number;
}

export type Melt = 'cold' | 'melts' | 'burns';

/** Ore in the fire: it is a bar once it has been in its band for long enough, and slag if it burns for too long. */
export class Smelting {
	heat = IDLE;
	/** How far it is through, 0 to 1, and how much of it has burnt off. */
	done = 0;
	burnt = 0;
	private air = 0;
	readonly band: Band;
	private readonly long: number;

	constructor(a: Action, level: number) {
		this.band = band(a, level);
		this.long = ((a.duration_ms ?? 4000) / 1000) * Math.max(0.5, 1 - (a.haste_per_level ?? 0) * Math.max(0, level - a.required_level));
	}

	get finished(): boolean {
		return this.done >= 1 && !this.slag;
	}

	get slag(): boolean {
		return this.burnt >= 1;
	}

	/** Not a breath too hot from first to last. */
	get spotless(): boolean {
		return this.finished && !this.burnt;
	}

	/** Pushes the bellows. */
	push(): void {
		this.air += PUSH;
	}

	step(dt: number): Melt {
		const blown = Math.min(this.air, BLOWN * dt);
		this.air -= blown;
		this.heat = Math.min(1, this.heat + blown);
		this.heat += this.heat < IDLE ? Math.min(IDLE - this.heat, WARMS * dt) : blown ? 0 : -Math.min(this.heat - IDLE, COOLS * dt);
		if (this.heat < this.band.low) return 'cold';
		if (this.heat > this.band.high) {
			this.burnt = Math.min(1, this.burnt + dt / 2.5);
			return 'burns';
		}
		this.done = Math.min(1, this.done + dt / this.long);
		return 'melts';
	}
}

/** How many places along the metal the hammer is brought down on. */
export const PLACES = 5;
/** How much thinner than the next to it a place may be before the metal folds. */
const FOLDS = 2;
/** How many flaws the work bears before it breaks. */
export const HOLD = 3;

/** What a blow did: drew the metal out, landed on what is thin enough, folded it, or fell on metal too cold to move. */
export type Beat = 'draws' | 'thin' | 'folds' | 'cold';

/** Metal on the anvil. It is hammered down place by place, none ever two blows ahead of the next, and only while it is hot. */
export class Forging {
	/** How many blows each place still wants, and how many all of them did. */
	readonly thick: number[];
	readonly blows: number;
	heat = 0;
	flaws = 0;
	/** How often it was in the fire. */
	heats = 0;
	readonly band: Band;
	private readonly cools: number;

	/** `roll` gives how uneven the metal is before the first blow. */
	constructor(a: Action, level: number, roll: () => number = Math.random) {
		this.band = band(a, level);
		this.cools = COOLS * (1 - 0.35 * ease(a, level));
		const deep = Math.min(4, 2 + Math.floor(a.required_level / 8));
		let last = deep;
		this.thick = Array.from({ length: PLACES }, () => (last = Math.max(1, Math.min(deep, last + Math.floor(roll() * 3) - 1))));
		this.blows = this.thick.reduce((n, t) => n + t, 0);
	}

	get finished(): boolean {
		return !this.broken && this.thick.every((t) => !t);
	}

	get broken(): boolean {
		return this.flaws >= HOLD;
	}

	/** How far it is drawn out, 0 to 1. */
	get done(): number {
		return 1 - this.thick.reduce((n, t) => n + t, 0) / this.blows;
	}

	get spotless(): boolean {
		return this.finished && !this.flaws;
	}

	get hot(): boolean {
		return this.heat >= this.band.low;
	}

	/** Out of the fire as hot as it can be without burning. */
	reheat(): void {
		this.heat = this.band.high;
		this.heats++;
	}

	cool(dt: number): void {
		this.heat = Math.max(0, this.heat - this.cools * dt);
	}

	/** Whether a blow at a place would fold the metal over what is next to it. */
	folds(at: number): boolean {
		return [at - 1, at + 1].some((n) => n >= 0 && n < PLACES && this.thick[n] - (this.thick[at] - 1) >= FOLDS);
	}

	/** A blow at a place, on metal that was `hot` as it was begun. */
	strike(at: number, hot = this.hot): Beat {
		if (this.finished || this.broken) return 'thin';
		if (!hot) return this.flaw('cold');
		if (!this.thick[at]) return this.flaw('thin');
		const folds = this.folds(at);
		this.thick[at]--;
		return folds ? this.flaw('folds') : 'draws';
	}

	private flaw(beat: Beat): Beat {
		this.flaws++;
		return beat;
	}
}

export const smith = (ref: string): Action => action('smithing', ref as Done);
