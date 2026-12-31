import { ease } from './craft';
import { Work } from './hide';
import { action, type Action, type Done, type Skill } from './skill';

type Roll = () => number;
type Spot = { x: number; y: number };
/** What is proved beyond the yard, whose skill it is and by which row. */
export const PROOFS = { quintain: ['swordsmanship', 'parry-the-quintain'], glyph: ['wandcraft', 'outrun-a-glyph'], ossuary: ['necromancy', 'lay-out-the-bones'] } as const satisfies Record<string, readonly [Skill, string]>;
export type Proof = keyof typeof PROOFS;
export const proof = (of: Proof): Action => action(PROOFS[of][0], PROOFS[of][1] as Done);

/** Where a mace of the quintain comes in, from the left, from the right and from above, in metres from its middle. */
export const COMES: readonly Spot[] = [{ x: -0.36, y: 0.02 }, { x: 0.36, y: 0.02 }, { x: 0, y: 0.4 }];
/** How many are to be parried, how long each takes to come and how much shorter with every one, in seconds, from when on it can be parried, 0 to 1, how near the blade has to be, in metres, and how many in ten turn aside on the way. */
const SWINGS = { many: 12, long: 1.35, quickens: 0.97, from: 0.66, near: 0.2, turns: 0.3 };

export type Parry = 'parries' | 'early' | 'misses';

/** A turning post with three maces: each is met on the side it comes from, late enough and not too late. */
export class Quintain extends Work {
	parried = 0;
	at = 0;
	/** How far the mace has come, 0 to 1. */
	t = 0;
	private turns = false;
	private readonly long: number;
	private readonly from: number;
	private readonly roll: Roll;

	constructor(a: Action, level: number, roll: Roll = Math.random) {
		super();
		this.roll = roll;
		this.long = SWINGS.long * (1 + 0.3 * ease(a, level));
		this.from = SWINGS.from - 0.08 * ease(a, level);
		this.at = Math.floor(roll() * COMES.length);
	}

	get done(): number {
		return this.parried / SWINGS.many;
	}

	/** Whether it is near enough to be parried. */
	get close(): boolean {
		return this.t >= this.from;
	}

	private other(): number {
		return (this.at + 1 + Math.floor(this.roll() * (COMES.length - 1))) % COMES.length;
	}

	private next(): void {
		this.at = Math.floor(this.roll() * COMES.length);
		this.t = 0;
		this.turns = this.parried > 2 && this.roll() < SWINGS.turns;
	}

	step(dt: number): 'struck' | 'turns' | null {
		if (this.finished || this.spoiled) return null;
		this.t += dt / (this.long * SWINGS.quickens ** this.parried);
		if (this.turns && this.t > 0.42) {
			this.turns = false;
			this.at = this.other();
			this.t = 0.3;
			return 'turns';
		}
		if (this.t < 1) return null;
		this.flaws++;
		this.next();
		return 'struck';
	}

	parry(p: Spot): Parry {
		const by = COMES[this.at];
		const met = Math.hypot(p.x - by.x, p.y - by.y) <= SWINGS.near;
		if (met && this.close) {
			this.parried++;
			this.next();
			return 'parries';
		}
		this.flaws++;
		// One that was met too soon comes on all the same.
		return met ? 'early' : 'misses';
	}
}

/** The glyphs, each one line, in metres from the middle of the slate. */
export const GLYPHS: readonly (readonly Spot[])[] = [
	[[-0.3, -0.3], [-0.3, 0.3], [0.05, 0], [0.3, 0.3], [0.3, -0.3]],
	[[-0.32, 0.28], [0.32, 0.28], [-0.32, -0.28], [0.32, -0.28], [0.32, 0.05]],
	[[0, 0.36], [-0.3, -0.05], [0, -0.36], [0.3, -0.05], [0.1, 0.12], [-0.08, -0.06]],
].map((g) => g.map(([x, y]) => ({ x, y })));
/** How far on one can go in a frame, how far to the side is still on the line, in metres, and how long off it is a flaw, in seconds. */
const REACH = 0.1;
const BROAD = { least: 0.06, more: 0.03 };
const OFF = 0.35;
/** How fast the fire follows, in metres a second, how much faster on every further glyph, and how far it falls back once it has caught up. */
const FIRE = { speed: 0.17, quickens: 1.2, back: 0.4 };

export const reach = (g: readonly Spot[]): number => g.reduce((n, p, k) => n + (k ? Math.hypot(p.x - g[k - 1].x, p.y - g[k - 1].y) : 0), 0);
/** The place so far along a line. */
export function along(g: readonly Spot[], u: number): Spot {
	for (let k = 1; k < g.length; k++) {
		const [a, b] = [g[k - 1], g[k]];
		const l = Math.hypot(b.x - a.x, b.y - a.y);
		if (u <= l || k === g.length - 1) {
			const t = Math.max(0, Math.min(1, u / l));
			return { x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t };
		}
		u -= l;
	}
	return g[0];
}

/** Glyphs drawn on slate by the will, each in one line, with a fire running along it from where it was begun. */
export class Glyph extends Work {
	/** Which is drawn, how far, and how far the fire has come, in metres. */
	at = 0;
	drawn = 0;
	fire = 0;
	private out = 0;
	readonly broad: number;
	private readonly speed: number;

	constructor(a: Action, level: number) {
		super();
		this.broad = BROAD.least + BROAD.more * ease(a, level);
		this.speed = FIRE.speed * (1 - 0.25 * ease(a, level));
	}

	get line(): readonly Spot[] {
		return GLYPHS[Math.min(this.at, GLYPHS.length - 1)];
	}

	get done(): number {
		return Math.min(1, (this.at + (this.at < GLYPHS.length ? this.drawn / reach(this.line) : 0)) / GLYPHS.length);
	}

	/** How far ahead of the fire the line is, 0 to 1. */
	get lead(): number {
		return this.drawn ? Math.min(1, (this.drawn - this.fire) / 0.6) : 1;
	}

	/** `p` is where the will is on the slate, if it is. */
	step(dt: number, p: Spot | null, holds: boolean): 'draws' | 'strays' | 'burns' | 'whole' | null {
		if (this.finished || this.spoiled) return null;
		const [line, all] = [this.line, reach(this.line)];
		let says: 'draws' | 'strays' | null = null;
		if (holds && p) {
			let best = -1;
			for (let u = this.drawn; u <= Math.min(all, this.drawn + REACH) + 1e-6; u += 0.01) {
				const q = along(line, u);
				if (Math.hypot(q.x - p.x, q.y - p.y) <= this.broad) best = u;
			}
			if (best >= 0) {
				if (best > this.drawn) says = 'draws';
				[this.drawn, this.out] = [Math.max(this.drawn, best, 0.001), Math.min(0, this.out)];
			} else if (this.drawn) this.out += dt;
			if (this.out > OFF) {
				this.out = -OFF * 2;
				this.flaws++;
				says = 'strays';
			}
		}
		if (!this.drawn) return says;
		if (this.drawn >= all - 0.02) {
			this.at++;
			this.drawn = this.fire = this.out = 0;
			return 'whole';
		}
		this.fire += dt * this.speed * FIRE.quickens ** this.at;
		// It gives whoever has only begun a moment.
		if (this.fire < this.drawn + (this.drawn < 0.1 ? 0.15 : 0)) return says;
		this.fire = Math.max(0, this.drawn - FIRE.back);
		this.flaws++;
		return 'burns';
	}
}

/** What is laid out, from the head down, and where each goes on the board, in metres from its middle. */
export const BONES = ['skull', 'ribs', 'arm', 'spine', 'hips', 'thigh', 'foot'] as const;
export type Bone = (typeof BONES)[number];
export const LIES: Record<Bone, Spot> = { skull: { x: 0, y: 0.44 }, ribs: { x: 0, y: 0.22 }, arm: { x: 0.19, y: 0.17 }, spine: { x: 0, y: 0.02 }, hips: { x: 0, y: -0.12 }, thigh: { x: 0.07, y: -0.29 }, foot: { x: 0.08, y: -0.47 } };
/** Where the loose ones are. */
export const LOOSE: readonly Spot[] = [{ x: -0.5, y: 0.36 }, { x: -0.5, y: 0.02 }, { x: -0.5, y: -0.32 }, { x: 0.5, y: 0.42 }, { x: 0.5, y: 0.14 }, { x: 0.5, y: -0.14 }, { x: 0.5, y: -0.42 }];
/** How many bodies there are, how long each place is called, in seconds, how much shorter with every one, and how near a bone one has to point. */
const REST = { bodies: 2, calls: 4.2, quickens: 0.93, near: 0.15 };

/** Two bodies laid to rest: a place is called for, and the bone that goes there is taken from what lies loose. */
export class Ossuary extends Work {
	/** Which bone lies in each loose place, or null once it was laid. */
	loose: (Bone | null)[] = [];
	/** What is called for, in order. */
	private calls: Bone[] = [];
	private laid = 0;
	/** How much of the call is left, 1 to 0. */
	left = 1;
	private readonly long: number;
	private readonly roll: Roll;

	constructor(a: Action, level: number, roll: Roll = Math.random) {
		super();
		this.roll = roll;
		this.long = REST.calls * (1 + 0.35 * ease(a, level));
		this.strews();
	}

	private mixed(): Bone[] {
		const all = [...BONES];
		for (let k = all.length - 1; k > 0; k--) {
			const n = Math.floor(this.roll() * (k + 1));
			[all[k], all[n]] = [all[n], all[k]];
		}
		return all;
	}

	private strews(): void {
		[this.loose, this.calls, this.left] = [this.mixed(), this.mixed(), 1];
	}

	get wants(): Bone | null {
		return this.calls[0] ?? null;
	}

	get done(): number {
		return this.laid / (REST.bodies * BONES.length);
	}

	step(dt: number): 'late' | null {
		if (this.finished || this.spoiled) return null;
		this.left -= dt / (this.long * REST.quickens ** this.laid);
		if (this.left > 0) return null;
		this.left = 1;
		this.flaws++;
		return 'late';
	}

	/** Which loose bone is pointed at, or -1. */
	pointed(p: Spot): number {
		return LOOSE.findIndex((l, k) => this.loose[k] && Math.hypot(l.x - p.x, l.y - p.y) <= REST.near);
	}

	takes(k: number): 'lays' | 'wrong' | null {
		const bone = this.loose[k];
		if (!bone || this.finished || this.spoiled) return null;
		if (bone !== this.wants) {
			this.flaws++;
			return 'wrong';
		}
		this.loose[k] = null;
		this.calls.shift();
		this.left = 1;
		if (++this.laid % BONES.length === 0 && !this.finished) this.strews();
		return 'lays';
	}
}
