import { action, type Action } from './skill';

/** What catches fish, and the row of what is caught with it. */
export const ANGLES = 'fishing-rod';
export const CATCH = action('fishing', 'catch-salmon');

/** A kind of fish: its row, how many of a hundred are of it, how large its shadow is beside a salmon's, how hard it runs, how much sooner it tires, how long it keeps the float under, and from how far the float scares it. */
export interface Breed {
	a: Action;
	ref: 'perch' | 'salmon' | 'raw-trout' | 'old-mossback';
	share: number;
	size: number;
	runs: number;
	tires: number;
	bites: number;
	shy: number;
}
const SALMON: Breed = { a: CATCH, ref: 'salmon', share: 35, size: 1, runs: 1, tires: 1, bites: 1, shy: 1 };
export const BREEDS: readonly Breed[] = [
	{ a: action('fishing', 'catch-perch'), ref: 'perch', share: 40, size: 0.6, runs: 0.7, tires: 1.5, bites: 1.25, shy: 0.7 },
	SALMON,
	{ a: action('fishing', 'catch-trout'), ref: 'raw-trout', share: 25, size: 0.8, runs: 1.25, tires: 0.9, bites: 0.8, shy: 1.6 },
];
/** There is one of these in a water. */
export const GIANT: Breed = { a: action('fishing', 'catch-old-mossback'), ref: 'old-mossback', share: 0, size: 2, runs: 1.4, tires: 0.4, bites: 0.7, shy: 2 };
/** Which kind the one at a place in a shoal of so many is. */
export function breed(i: number, many: number): Breed {
	if (i === many - 1) return GIANT;
	const at = ((i + 0.5) / (many - 1)) * BREEDS.reduce((n, b) => n + b.share, 0);
	let past = 0;
	return BREEDS.find((b) => (past += b.share) > at) ?? SALMON;
}

/** How far a cast goes at the least and the most, in metres, and how long the rod is held back for the most, in seconds. */
export const CASTS = { least: 3, most: 18, fills: 1.2 };
export const reached = (power: number): number => CASTS.least + (CASTS.most - CASTS.least) * Math.max(0, Math.min(1, power));
/** How near a fish the float may land without scaring it, how near it has to be for the fish to come, and how much further off one is drawn from for each second it lies there, in metres. */
export const NEAR = { scares: 0.55, comes: 3.6, more: 0.9 };
/** How long is between two nibbles and how long one lasts, how long the float goes under for a bite, for a beginner and how much longer for a master, in seconds. */
const NIBBLES = { waits: [0.5, 1.5], lasts: 0.26, most: 3 };
const BITES = { least: 0.65, more: 0.45 };
/** The band of strain in which the line is taut and does not break, for a beginner, and how much wider each way for a master. */
const BAND = { low: 0.34, high: 0.76, more: 0.1 };
/** How long the strain may be past the band, and slack, before the line breaks or the hook comes out, in seconds. */
const BEARS = { over: 0.9, slack: 0.9 };
/** How fast strain comes of reeling and goes of giving, each second, and how much more a fish that runs adds. */
const PULLS = { reels: 0.42, gives: 0.62, runs: 0.55 };

export type Phase = 'waits' | 'nibbles' | 'bites' | 'plays' | 'landed' | 'lost';
/** What just came about: a nibble, a true bite, a bite missed, a fish scared, on the hook, off it, the line broken, and the fish out. */
export type Turn = 'nibble' | 'bite' | 'missed' | 'scared' | 'hooked' | 'slips' | 'breaks' | 'landed';

/** One cast, from the float on the water to the fish out of it. */
export class Angling {
	phase: Phase = 'waits';
	flaws = 0;
	/** How far under the float is, 0 to 1. */
	dips = 0;
	/** How taut the line is, 0 to 1, and how far the fish is tired out, 0 to 1. */
	strain = 0;
	tired = 0;
	/** How hard the fish runs, 0 to 1, and to which side it is, -1 to 1. */
	runs = 0;
	side = 0;
	private nibbles = 0;
	private left = 0;
	private over = 0;
	private slack = 0;
	private turns = 0;
	private way = 1;

	constructor(
		/** How easy it has become, 0 to 1. */
		readonly easy: number,
		private readonly roll: () => number,
		readonly breed: Breed = SALMON,
	) {}

	get band(): { low: number; high: number } {
		return { low: BAND.low - BAND.more * this.easy, high: BAND.high + BAND.more * this.easy };
	}
	get spotless(): boolean {
		return this.phase === 'landed' && !this.flaws;
	}

	/** A fish has come to the bait. */
	comes(): void {
		if (this.phase !== 'waits') return;
		this.phase = 'nibbles';
		this.nibbles = 1 + Math.floor(this.roll() * NIBBLES.most);
		this.rests();
	}
	private rests(): void {
		const [low, high] = NIBBLES.waits;
		this.left = low + (high - low) * this.roll();
		this.dips = 0;
	}

	/** Pulls at the rod. */
	strike(): Turn | null {
		if (this.phase === 'bites') {
			this.phase = 'plays';
			this.strain = (this.band.low + this.band.high) / 2;
			this.dips = 1;
			this.turns = 0;
			return 'hooked';
		}
		if (this.phase !== 'nibbles') return null;
		this.away();
		return 'scared';
	}
	private away(): void {
		this.phase = 'waits';
		this.dips = 0;
		this.flaws++;
	}

	/** Goes on, the line being reeled in or given. */
	update(dt: number, reels: boolean): Turn | null {
		if (this.phase === 'nibbles' || this.phase === 'bites') {
			this.left -= dt;
			if (this.left > 0) return null;
			if (this.phase === 'bites') {
				this.away();
				return 'missed';
			}
			if (this.dips) {
				this.rests();
				return null;
			}
			if (this.nibbles-- > 0) {
				[this.left, this.dips] = [NIBBLES.lasts, 0.35 + 0.2 * this.roll()];
				return 'nibble';
			}
			this.phase = 'bites';
			[this.left, this.dips] = [(BITES.least + BITES.more * this.easy) * this.breed.bites, 1];
			return 'bite';
		}
		if (this.phase !== 'plays') return null;
		this.turns -= dt;
		if (this.turns <= 0) {
			// By turns it runs to one side and rests.
			const rests = this.way !== 0 && this.runs > 0.3;
			this.turns = rests ? 0.6 + 0.6 * this.roll() : 0.7 + 0.9 * this.roll();
			this.way = rests ? 0 : this.roll() < 0.5 ? -1 : 1;
		}
		const k = 1 - Math.exp(-dt * 5);
		this.runs += ((this.way ? 1 - 0.5 * this.tired : 0) - this.runs) * k;
		this.side = Math.max(-1, Math.min(1, this.side + (this.way * 0.9 - this.side * 0.4) * dt));
		const run = PULLS.runs * this.runs * this.breed.runs;
		this.strain = Math.max(0, Math.min(1, this.strain + (reels ? PULLS.reels + run : run - PULLS.gives) * dt));
		const { low, high } = this.band;
		if (this.strain > high) {
			if (!this.over) this.flaws++;
			this.over += dt;
		} else this.over = Math.max(0, this.over - dt * 0.5);
		if (this.strain > high && (this.over > BEARS.over || this.strain >= 1)) {
			this.phase = 'lost';
			return 'breaks';
		}
		this.slack = this.strain < 0.06 ? this.slack + dt : 0;
		if (this.slack > BEARS.slack) {
			this.phase = 'lost';
			return 'slips';
		}
		if (this.strain >= low && this.strain <= high) this.tired = Math.min(1, this.tired + (dt * 1000 * this.breed.tires) / CATCH.duration_ms!);
		if (this.tired < 1) return null;
		this.phase = 'landed';
		return 'landed';
	}
}

/** A fish as it is seen from above. */
export interface Fish {
	x: number;
	z: number;
	/** The way its head is, in radians about up, 0 along x. */
	yaw: number;
	/** How fast it goes, in metres a second, and how long it goes on as it does, in seconds. */
	pace: number;
	left: number;
	to: { x: number; z: number };
	/** For how long it stays shy of any float, in seconds. */
	shy: number;
	readonly breed: Breed;
}
/** How long the giant keeps from any float once it has been caught and let go, in seconds. */
const KEEPS = 900;
const PACES = { idle: 0.28, comes: 0.75, flees: 2.6 };

/** The fish of one water, each in its own place where `deep` says there is room for one. */
export class Shoal {
	readonly fish: Fish[];

	constructor(
		many: number,
		private readonly spot: () => { x: number; z: number },
		private readonly deep: (x: number, z: number) => boolean,
		private readonly roll: () => number,
	) {
		this.fish = Array.from({ length: many }, (_, i) => ({ breed: breed(i, many), ...this.somewhere(), yaw: this.roll() * 6.28, pace: 0, left: 0, to: this.somewhere(), shy: 0 }));
	}

	private somewhere(): { x: number; z: number } {
		let at = this.spot();
		for (let k = 0; k < 30 && !this.deep(at.x, at.z); k++) at = this.spot();
		return at;
	}

	/** Which would come to a float that has lain there for so many seconds, for someone at `level`, or null. */
	drawn({ x, z }: { x: number; z: number }, waits = 0, level = Infinity): Fish | null {
		const off = (f: Fish) => Math.hypot(f.x - x, f.z - z);
		return this.fish.filter((f) => !f.shy && f.breed.a.required_level <= level && off(f) < NEAR.comes + NEAR.more * waits).sort((a, b) => off(a) - off(b))[0] ?? null;
	}

	/** Sends one off, away from a place. */
	scares(f: Fish, { x, z }: { x: number; z: number }): void {
		const way = Math.atan2(f.z - z, f.x - x) + (this.roll() - 0.5);
		f.to = { x: f.x + Math.cos(way) * 5, z: f.z + Math.sin(way) * 5 };
		[f.left, f.shy] = [2, 9];
	}

	/** A float comes down there: whatever is right under it is off. Returns whether anything was. */
	falls(at: { x: number; z: number }): boolean {
		const under = this.fish.filter((f) => Math.hypot(f.x - at.x, f.z - at.z) < NEAR.scares * f.breed.shy);
		for (const f of under) this.scares(f, at);
		return under.length > 0;
	}

	/** One is caught, and another is somewhere else in its place. */
	gone(f: Fish): void {
		Object.assign(f, this.somewhere(), { shy: f.breed === GIANT ? KEEPS : 4, left: 0 });
	}

	/** Moves them, one of them to the `bait`. Returns whether that is there. */
	update(dt: number, comes: Fish | null, bait: { x: number; z: number } | null): boolean {
		let there = false;
		for (const f of this.fish) {
			f.shy = Math.max(0, f.shy - dt);
			const to = f === comes && bait ? bait : f.to;
			const flees = f.shy > 0 && f.left > 0;
			const [dx, dz] = [to.x - f.x, to.z - f.z];
			const off = Math.hypot(dx, dz);
			if (f === comes && off < 0.22) {
				there = true;
				f.pace *= Math.exp(-dt * 6);
				continue;
			}
			f.left -= dt;
			if (f !== comes && (off < 0.3 || f.left < -14)) {
				f.to = this.somewhere();
				f.left = 0;
				continue;
			}
			const turn = Math.atan2(Math.sin(Math.atan2(dz, dx) - f.yaw), Math.cos(Math.atan2(dz, dx) - f.yaw));
			f.yaw += turn * (1 - Math.exp(-dt * (flees ? 9 : f === comes ? 4 : 1.2)));
			const pace = flees ? PACES.flees : f === comes ? PACES.comes * Math.min(1, 0.3 + off) : PACES.idle;
			f.pace += (pace - f.pace) * (1 - Math.exp(-dt * 3));
			// Turned well away from where it is to go, it goes on slower, or it would circle it.
			const step = f.pace * dt * Math.max(0.15, Math.cos(turn));
			const [x, z] = [f.x + Math.cos(f.yaw) * step, f.z + Math.sin(f.yaw) * step];
			if (this.deep(x, z)) [f.x, f.z] = [x, z];
			else f.to = this.somewhere();
		}
		return there;
	}
}
