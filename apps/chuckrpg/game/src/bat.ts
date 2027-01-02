import type { Spot } from './dungeon';

/** How bats fly on ahead of whoever comes near, along the way down, and hang from the ceiling until they are followed. */

/** How far they fly at a time and how fast, in metres and metres a second. */
export const LEG = 12;
export const FAST = 4.6;
/** How near someone comes before they are off, in metres. */
export const SHY = 4.5;
/** How high over the floor they fly, and over how far they come down from the ceiling to that and go back up, in metres. */
export const HIGH = 1.9;
const CLIMBS = 3.8;
/** Over how far to either side of a place the way there is taken, so that it turns with no jerk, in metres. */
const TURNS = 0.6;
/** A leg shorter than this is not worth flying, in metres. */
const SHORT = 1.5;

/** A line over the floor with its corners rounded off, and how far along it each point is. */
export class Way {
	private readonly far: number[] = [0];
	private readonly all: Spot[];

	constructor(spots: readonly Spot[]) {
		// Every new point is between two old ones, so in cells side by side it stays inside them.
		let all = [...spots];
		for (let n = 0; n < 2 && all.length > 2; n++)
			all = [all[0], ...all.slice(1).flatMap((b, i) => [0.25, 0.75].map((k) => ({ x: all[i].x + (b.x - all[i].x) * k, z: all[i].z + (b.z - all[i].z) * k }))), all[all.length - 1]];
		this.all = all;
		for (let i = 1; i < all.length; i++) this.far.push(this.far[i - 1] + Math.hypot(all[i].x - all[i - 1].x, all[i].z - all[i - 1].z));
	}

	get long(): number {
		return this.far[this.far.length - 1];
	}

	private spot(d: number): Spot {
		const { all, far } = this;
		const on = Math.min(this.long, Math.max(0, d));
		let i = 1;
		while (i < all.length - 1 && far[i] < on) i++;
		const [a, b] = [all[i - 1], all[i] ?? all[i - 1]];
		const k = i < all.length && far[i] > far[i - 1] ? (on - far[i - 1]) / (far[i] - far[i - 1]) : 0;
		return { x: a.x + (b.x - a.x) * k, z: a.z + (b.z - a.z) * k };
	}

	/** Where it is after `d` metres, and which way it goes about there. */
	at(d: number): Spot & { yaw: number } {
		const on = Math.min(this.long, Math.max(0, d));
		const [a, b] = [this.spot(on - TURNS), this.spot(on + TURNS)];
		return { ...this.spot(on), yaw: Math.atan2(b.x - a.x, b.z - a.z) };
	}
}

export interface Bat {
	/** How far behind the first it flies, and how far out to the side, in metres. */
	lag: number;
	side: number;
	/** Its own step through its wobble. */
	phase: number;
	/** How far along the way it is. */
	d: number;
}

/** Some bats that keep together. */
export class Flight {
	mode: 'hang' | 'fly' | 'gone' = 'hang';
	/** Where along the way they hang, or hung last, and where they fly to. */
	from: number;
	to: number;
	private lead: number;
	t = 0;
	/** Whether something was shut before one of them on their way, so that all wait in the air. */
	held = false;

	/** `stops` gives how far they can go from a place along the way before something shut is in it, and `shut` whether something right before a place is. */
	constructor(
		readonly way: Way,
		at: number,
		readonly bats: Bat[],
		private readonly stops: (from: number, most: number) => number,
		private readonly shut: (d: number) => boolean = () => false,
	) {
		this.from = this.to = this.lead = at;
		for (const b of bats) b.d = at;
	}

	/** Sends them on, if they have anywhere to go. */
	startle(): boolean {
		if (this.mode !== 'hang') return false;
		const to = this.stops(this.from, Math.min(this.way.long, this.from + LEG));
		if (to - this.from < SHORT) return false;
		[this.mode, this.to, this.lead, this.t] = ['fly', to, this.from, 0];
		return true;
	}

	update(dt: number): void {
		this.t += dt;
		this.held = this.mode === 'fly' && this.bats.some((b) => b.d < this.to && this.shut(b.d));
		if (this.mode !== 'fly' || this.held) return;
		this.lead += FAST * dt;
		for (const b of this.bats) b.d = Math.min(this.to, Math.max(this.from, this.lead - b.lag));
		if (this.bats.some((b) => b.d < this.to)) return;
		this.from = this.to;
		this.mode = this.last ? 'gone' : 'hang';
	}

	/** Whether the leg they are on is the last, which ends in the air. */
	private get last(): boolean {
		return this.to >= this.way.long - 1e-6;
	}

	/** Whether one is in the air. */
	flies(b: Bat): boolean {
		return this.mode === 'gone' || (this.mode === 'fly' && b.d > this.from && (this.last || b.d < this.to));
	}

	/** How far it is down from the ceiling to the height they fly at, 0 to 1. */
	down(b: Bat): number {
		if (!this.flies(b)) return 0;
		if (this.mode === 'gone') return 1;
		const ends = this.last ? Infinity : this.to - b.d;
		const k = Math.min(1, Math.min(b.d - this.from, ends) / CLIMBS);
		return k * k * (3 - 2 * k);
	}
}
