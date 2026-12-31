import type { Spot } from './dungeon';

/** A search that can be left and gone on with: each time it stops it has done one step, a small part of a millisecond's work. */
export type Search<T> = Generator<void, T>;

/** What a search comes to, all of it at once. */
export function whole<T>(search: Search<T>): T {
	for (;;) {
		const { done, value } = search.next();
		if (done) return value;
	}
}

/** How many steps a frame has for all who look for a way in the valley. */
export const SEEKS = 3;

/** One search that shares a frame's steps. Who wants it on `asks` for it each frame; what nobody asks for stands still and costs nothing. */
export class Seek {
	done = false;
	/** The frame it was first asked for in. */
	since: number | null = null;
	/** Whether whoever wants it is in danger or in a fight and has no way at all. */
	presses = false;
	/** Whether whoever wants it is out of the player's sight, and so can wait. */
	afar = false;
	constructor(readonly search: Search<void>) {}
}

/** Hands out a frame's steps: the first to whoever has waited longest, so that nobody is passed over for good, and the others to those it presses for, the longest waiting first, before the rest. Whoever is out of sight gets what is over, and `idle` what is over then. */
export class Turns {
	/** What is worth doing before anybody asks. */
	idle: Search<void> | null = null;
	private readonly asked = new Set<Seek>();
	private now = 0;

	asks(seek: Seek, presses = false, afar = false): void {
		seek.since ??= this.now;
		[seek.presses, seek.afar] = [presses, afar];
		this.asked.add(seek);
	}

	/** To be called once a frame, before all who ask: what is not used is gone. */
	frame(left = SEEKS): void {
		this.now++;
		const all = [...this.asked].sort((a, b) => a.since! - b.since!);
		const step = (seek: Seek) => {
			left--;
			seek.done = !!seek.search.next().done;
		};
		const near = all.filter((seek) => !seek.afar);
		if (left > 0 && near.length) step(near[0]);
		for (const presses of [true, false]) for (const seek of near) while (left > 0 && seek.presses === presses && !seek.done) step(seek);
		for (const seek of all) while (left > 0 && !seek.done) step(seek);
		this.asked.clear();
		for (; this.idle && left > 0; left--) this.idle.next();
	}
}
/** The valley's. */
export const turns = new Turns();

/** How far a goal has to be from where it was a frame before to be another, in metres: nobody runs that far in one. */
const JUMPS = 4;
/** Within how many metres of where it was looked for a goal is the same still, and how many times rarer the way there is looked for again. */
const STAYS = 1;
const RARER = 4;

const gap = (a: Spot, b: Spot): number => Math.hypot(a.x - b.x, a.z - b.z);

/** A way round what stands between, looked for `every` so many seconds while whoever wants it goes on. */
export class Round {
	/** The last that was found, with nothing in it where there is none; null before that. */
	way: Spot[] | null = null;
	private seek: Seek | null = null;
	/** Where the goal was a frame ago, and what the search under way is for. */
	private goal: Spot | null = null;
	private sought: Spot | null = null;
	/** Whether the search under way took the place of one for another goal: it is let end, or goals that keep changing would let none. */
	private anew = false;
	private left = 0;
	constructor(
		private readonly path: (from: Spot, to: Spot) => Search<Spot[] | null>,
		private readonly every: number,
		private readonly all = turns,
	) {}

	get seeks(): boolean {
		return !!this.seek;
	}

	/** To be called each frame that something bars the straight way from `from` to `to`. */
	look(from: Spot, to: Spot, dt: number): void {
		this.left -= dt;
		if (this.goal && gap(this.goal, to) > JUMPS && !this.anew) {
			this.anew = true;
			this.way = null;
			this.begin(from, to, this.seek?.since);
		}
		this.goal = { x: to.x, z: to.z };
		if (!this.seek && this.left <= (this.way?.length && gap(this.sought!, to) < STAYS ? -(RARER - 1) * this.every : 0)) this.begin(from, to);
		if (!this.seek) return;
		if (!this.seek.done) return this.all.asks(this.seek, !this.way);
		this.seek = null;
		this.anew = false;
		// A goal that ran on meanwhile is looked for again at once.
		this.left = gap(this.sought!, to) > JUMPS ? 0 : this.every;
	}

	private begin(from: Spot, to: Spot, since: number | null = null): void {
		this.sought = { x: to.x, z: to.z };
		const search = this.path({ x: from.x, z: from.z }, this.sought);
		const puts = function* (this: Round): Search<void> {
			const found = yield* search;
			// It may have been given up since it was last asked for.
			if (this.seek === seek) this.way = found ?? [];
		};
		const seek = new Seek(puts.call(this));
		seek.since = since;
		this.seek = seek;
	}

	drop(): void {
		this.seek = this.way = this.goal = null;
		this.anew = false;
		this.left = 0;
	}
}
