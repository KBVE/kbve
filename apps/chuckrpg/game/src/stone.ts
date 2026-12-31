import { ease } from './craft';
import { chance } from './masonry';
import { itemdb, mapdb } from './rows';
import { action, type Action } from './skill';
import { flooded, height, road, shore, standing, stony, trodden, wooded } from './valley';

/** A stone that lies bedded in the valley's ground: bare by the road, or mossy where it is damp. */
export interface Loose {
	x: number;
	z: number;
	yaw: number;
	/** How large it is next to most. */
	size: number;
	mossy: boolean;
}

/** How long the bed of one that was taken lies empty, in seconds. */
export const GROWS: number = mapdb['ore-seam'].respawn_time_secs;
/** How far along the road they are looked for, in metres, a stretch at a time, and how many tries each has. */
const ALONG = { from: -640, to: 240, each: 17 };
const TRIES = 24;
/** The steepest ground one lies on, as metres up for each along. */
const STEEP = 0.4;

function lies(x: number, z: number): boolean {
	const y = height(x, z);
	if (Math.hypot(height(x + 0.6, z) - y, height(x, z + 0.6) - y) / 0.6 > STEEP || flooded(x, z) || trodden(x, z) < 2.4 || stony(x, z) < 0.8) return false;
	return standing({ x, z }).every(({ a, b, r }) => {
		const [dx, dz] = [b.x - a.x, b.z - a.z];
		const t = Math.max(0, Math.min(1, ((x - a.x) * dx + (z - a.z) * dz) / (dx * dx + dz * dz || 1)));
		return Math.hypot(a.x + dx * t - x, a.z + dz * t - z) - r > 0.8;
	});
}

let all: readonly Loose[] | null = null;
/** Every loose stone, which are the same for everyone: a bare one and a mossy one in turn, each at the first place of its stretch of road that will have it. */
export function loose(): readonly Loose[] {
	return (all ??= Array.from({ length: Math.floor((ALONG.to - ALONG.from) / ALONG.each) }, (_, k) => {
		const mossy = k % 2 === 1;
		for (let n = 0; n < TRIES; n++) {
			const roll = (i: number) => chance(k, n, 900 + i);
			const z = ALONG.from + (k + roll(0)) * ALONG.each;
			const x = road(z) + (roll(1) < 0.5 ? -1 : 1) * ((mossy ? 7 : 3.2) + roll(2) * (mossy ? 22 : 6));
			const damp = wooded(x, z) > 0.12 || (shore(x, z) > 0.5 && shore(x, z) < 6);
			if (lies(x, z) && (!mossy || damp)) return { x, z, yaw: roll(3) * Math.PI * 2, size: 0.85 + roll(4) * 0.4, mossy };
		}
		return null;
	}).filter((s) => s !== null));
}
/** What one goes by in a save. */
export const known = (s: Loose) => `${Math.round(s.x)},${Math.round(s.z)}`;
export const workOf = (s: Loose): Action => action('mining', s.mossy ? 'gather-mossy-stone' : 'gather-stone');

/** How often a stone rocks a second, bedded and nearly out: it swings slower the further it goes. */
const ROCKS = { bedded: 1.05, loose: 0.7 };
/** How much further a good push has it rock, a perfect one, and how much of that it loses a second, all as shares of what frees it. */
const PUSHES = { good: 0.2, best: 0.36 };
const SETTLES = 0.045;
/** Rocking no further than this, it lies still. */
const STILL = 0.05;
/** How much of its rocking a push against it takes. */
const STOPS = 0.45;

/** A stone being rocked out of its bed. Pushed as it starts back from the player it rocks further each time; pushed against, it is stopped. */
export class Rocking {
	/** How far it rocks, 0 to 1 where it comes free, and where in its rocking it is, in turns: a quarter is all the way from the player, three quarters all the way toward them. */
	far = 0;
	turn = 0;
	flaws = 0;
	pushes = 0;
	/** For how much of its turn a push is with it. */
	readonly wide: number;

	constructor(a: Action, level: number) {
		this.wide = 0.2 + 0.12 * ease(a, level) - (a.required_level || a.xp_reward > 10 ? 0.03 : 0);
	}

	get finished(): boolean {
		return this.far >= 1;
	}

	get spotless(): boolean {
		return this.finished && !this.flaws;
	}

	/** Where in its swing it is, from -1 all the way toward the player to 1 away from them, and how far it leans for it. */
	get swings(): number {
		return this.far < STILL ? 0 : Math.sin(this.turn * Math.PI * 2);
	}
	get leans(): number {
		return this.swings * (0.3 + 0.7 * Math.min(1, this.far));
	}

	/** How far from the best moment for a push it is, in turns. */
	private get off(): number {
		const d = Math.abs(((this.turn % 1) + 1) % 1 - 0.84);
		return Math.min(d, 1 - d);
	}

	/** Whether a push would be with it now. */
	get ripe(): boolean {
		return this.far < STILL || this.off < this.wide;
	}

	step(dt: number): void {
		if (this.finished) return;
		this.turn += dt * (ROCKS.bedded + (ROCKS.loose - ROCKS.bedded) * this.far);
		this.far = Math.max(0, this.far - SETTLES * dt);
	}

	/** A push. Says whether it was with the stone. */
	push(): boolean {
		if (this.finished) return true;
		this.pushes++;
		if (this.far < STILL) {
			[this.far, this.turn] = [PUSHES.good, 0];
			return true;
		}
		if (!this.ripe) {
			this.flaws++;
			this.far *= STOPS;
			return false;
		}
		this.far = Math.min(1, this.far + PUSHES.good + (PUSHES.best - PUSHES.good) * (1 - this.off / this.wide));
		return true;
	}
}

export const SCRAPES: Action = (() => {
	const a = action('mining', 'scrape-moss');
	// The herb is known only once those who gather it are.
	return { ...a, outputs: a.outputs?.filter((o) => o.item_ref in itemdb) };
})();
/** How many tufts of moss there are, how near one the blade must come, as a share of the stone's size, and how many nicks blunt it past use. */
export const TUFTS = 7;
export const TUFT = 0.34;
export const NICKS = 3;
/** How fast the stone is turned in the hand, in radians a second, the slowest for whoever has outgrown it. */
const TURNS = { most: 1.15, least: 0.6 };

/** A mossy stone turned before a blade that takes the moss off it, tuft by tuft, without touching the rock. */
export class Scraping {
	/** Where each tuft is: round the stone, in radians, and up it, -1 to 1; and which are off. */
	readonly tufts: readonly { round: number; up: number }[];
	readonly off: boolean[];
	turned = 0;
	way = 1;
	nicks = 0;
	private readonly speed: number;

	constructor(level: number, roll: () => number = Math.random) {
		this.speed = TURNS.most + (TURNS.least - TURNS.most) * ease(SCRAPES, level);
		this.tufts = Array.from({ length: TUFTS }, (_, k) => ({ round: ((k + 0.7 * roll()) / TUFTS) * Math.PI * 2, up: (k % 2 ? 0.45 : -0.1) + 0.25 * roll() }));
		this.off = this.tufts.map(() => false);
	}

	get done(): number {
		return this.off.filter(Boolean).length / TUFTS;
	}
	get finished(): boolean {
		return this.done === 1;
	}
	get spoilt(): boolean {
		return this.nicks >= NICKS;
	}
	get spotless(): boolean {
		return this.finished && !this.nicks;
	}

	step(dt: number): void {
		this.turned += dt * this.speed * this.way;
	}

	/** Where a tuft is as it is looked at, across and up, or null round the back. */
	at(k: number): [number, number] | null {
		const { round, up } = this.tufts[k];
		const a = round + this.turned;
		return Math.cos(a) > 0.25 ? [Math.sin(a) * Math.sqrt(1 - up * up), up] : null;
	}

	/** A stroke of the blade at a place: the tuft it took, or null for a nick. */
	scrape(u: number, v: number): number | null {
		const near = this.tufts.map((_, k) => ({ k, at: this.off[k] ? null : this.at(k) })).flatMap(({ k, at }) => (at ? [{ k, far: Math.hypot(at[0] - u, at[1] - v) }] : [])).sort((a, b) => a.far - b.far)[0];
		if (!near || near.far > TUFT) {
			this.nicks++;
			return null;
		}
		this.off[near.k] = true;
		return near.k;
	}
}
