import { ease } from './craft';
import { KINDS } from './flowers';
import type { Ref } from './pack';
import { mapdb } from './rows';
import { action, actions, type Action, type Done } from './skill';

/** What is picked wild, as the profession's rows name the work. */
export type Pick = Extract<Done, `gather-${string}`>;
/** How long a root takes to put up another, in seconds, which it never does with the player by. */
export const REGROWS: number = mapdb['wild-plant'].respawn_time_secs;
/** Whatever is picked. */
export const PICKED: ReadonlySet<string> = new Set(actions('foraging').flatMap((a) => (a.outputs ?? []).map((o) => o.item_ref)));

/** What is planted in the valley by hand, by the names of its shapes in `wild.ts`. */
export type Wild = 'buttercup' | 'cornflower' | 'clover' | 'tulip' | 'rose' | 'sunflower' | 'lavender' | 'allium' | 'bellflower' | 'orchid' | 'herb' | 'bush' | 'porcini' | 'bolete' | 'agaric' | 'chanterelle' | 'jack' | 'mushroom' | 'deathcap' | 'barrel' | 'pear' | 'pitaya';
/** One plant of a patch: which, how far from its middle along x and z in metres, its turn in radians and its size. */
export type Plant = readonly [kind: Wild, x: number, z: number, turn: number, size: number];
export interface Patch {
	x: number;
	z: number;
	plants: readonly Plant[];
	/** Whether it stands under trees. */
	shade?: boolean;
}

const chance = (n: number, salt: number) => {
	const v = Math.sin(n * 127.1 + salt * 311.7) * 43758.5453;
	return v - Math.floor(v);
};
/** So many of the kinds named, one after another, spread about the middle no nearer each other than they are wide. */
const about = (x: number, z: number, wide: number, kinds: readonly Wild[], shade = false): Patch => ({
	x,
	z,
	shade,
	plants: kinds.map((kind, n) => {
		const [far, turn] = [wide * Math.sqrt((n + 0.4) / kinds.length), n * 2.4 + chance(x + n, z)];
		return [kind, Math.cos(turn) * far, Math.sin(turn) * far, chance(x, z + n) * 6.28, 0.85 + chance(x + n, z + n) * 0.3];
	}),
});
/** So many in a row along x, or along z, as they are planted by a wall. */
const row = (x: number, z: number, kind: Wild, many: number, each: number, along: 'x' | 'z'): Patch => ({
	x,
	z,
	plants: Array.from({ length: many }, (_, n): Plant => {
		const [on, off] = [(n - (many - 1) / 2) * each, (chance(x + n, z) - 0.5) * 0.12];
		return [kind, along === 'x' ? on : off, along === 'x' ? off : on, chance(x, z + n) * 6.28, 0.88 + chance(x + n, n) * 0.24];
	}),
});

/** What a hold of a plant in a patch goes by, in a save and to the zone. */
export const heldBy = (p: { x: number; z: number }, i: number, k: number): string => `p${p.x},${p.z}/${i}.${k}`;
/** Where they grow: the meadow's in the open, garden flowers by the walls of the village, mushrooms and bells at the feet of trees, orchids by the water, and what likes it dry at the foot of the coal rock, in the sun. */
export const PATCHES: readonly Patch[] = [
	about(15.5, 107.5, 0.7, ['buttercup', 'buttercup', 'buttercup', 'buttercup']),
	about(27.5, 88.5, 0.7, ['buttercup', 'buttercup', 'buttercup']),
	about(28.5, 100.5, 0.75, ['cornflower', 'cornflower', 'cornflower', 'cornflower']),
	about(-15.5, 105, 0.7, ['cornflower', 'cornflower', 'cornflower']),
	about(24.5, 111, 0.6, ['clover', 'clover', 'clover', 'clover', 'clover']),
	about(-20.5, 84, 0.6, ['clover', 'clover', 'clover', 'clover']),
	row(23.1, 94, 'tulip', 5, 0.34, 'z'),
	row(17, 119.5, 'rose', 3, 0.75, 'z'),
	row(21.5, 99.1, 'sunflower', 4, 0.8, 'x'),
	row(17, 115.4, 'lavender', 4, 0.5, 'z'),
	row(25.3, 80.5, 'allium', 5, 0.38, 'z'),
	about(-36.3, 65.2, 0.5, ['bellflower', 'bellflower', 'bellflower'], true),
	about(19.1, 146.4, 0.5, ['bellflower', 'bellflower', 'bellflower'], true),
	about(-48, 97.4, 0.4, ['orchid', 'orchid'], true),
	about(-56.2, -572.6, 0.5, ['orchid', 'orchid', 'orchid']),
	about(-43.4, -591.6, 0.4, ['orchid', 'orchid']),
	about(-35.6, 97.4, 0.5, ['herb', 'herb', 'herb'], true),
	about(28.6, 104.5, 0.4, ['herb', 'herb']),
	about(28.2, 108, 0.1, ['bush']),
	about(-22.5, 103.5, 0.1, ['bush']),
	about(18.2, 157, 0.1, ['bush']),
	about(18.6, 149.3, 0.5, ['porcini', 'bolete', 'agaric', 'porcini', 'bolete'], true),
	about(-38, 72.3, 0.5, ['bolete', 'porcini', 'agaric', 'agaric'], true),
	about(-36.4, 68, 0.45, ['chanterelle', 'jack', 'chanterelle', 'jack', 'chanterelle'], true),
	about(13.2, 150.4, 0.45, ['jack', 'chanterelle', 'chanterelle', 'jack'], true),
	about(-39.4, 79.1, 0.45, ['mushroom', 'deathcap', 'mushroom', 'mushroom', 'deathcap'], true),
	about(13.4, 146.2, 0.45, ['mushroom', 'mushroom', 'deathcap', 'mushroom'], true),
	{ x: 23.6, z: 125.4, plants: [['barrel', 0, 0, 0.4, 1], ['barrel', -0.55, 0.5, 2.2, 0.8], ['pear', 0.1, 1.15, 1.2, 1]] },
	{ x: 15.3, z: 83, plants: [['pitaya', 0, 0, 0.6, 1]] },
];

/** How far about what is planted none of those grow, in metres, or ferns would hide it. */
export const CLEAR = 0.75;
/** The flowers and leafy plants that grow all over the valley, by the names of `KINDS`, and what each is picked as. The rest are left. */
const STRAY: Record<string, Pick> = { lupin: 'gather-wildflower', hyacinth: 'gather-wildflower', yarrow: 'gather-wildflower', anemone: 'gather-wildflower', poppy: 'gather-poppy', daisy: 'gather-daisy', broadleaf: 'gather-herb', toadstool: 'gather-fly-agaric' };
export const stray = (kind: number): Pick | null => STRAY[KINDS[kind].name] ?? null;

/** How firmly a stem has to be pinched before it parts, 0 to 1: a mushroom's hardly at all, a rose's or a cactus's hard. */
const FIRM: Partial<Record<Pick, number>> = {
	'gather-porcini': 0.5, 'gather-chanterelle': 0.42, 'gather-mushroom': 0.44, 'gather-fly-agaric': 0.48,
	'gather-berry': 0.36, 'gather-rose': 0.78, 'gather-sunflower': 0.8, 'gather-tulip': 0.56, 'gather-lavender': 0.7,
	'gather-raw-cacti': 0.8, 'gather-cacti-needle': 0.64, 'gather-cacti-seeds': 0.5, 'gather-prickly-pear': 0.68, 'gather-dragonfruit': 0.74,
};
const USUAL = 0.62;
/** The quickest a pinch closes, for a row that gives no time of its own, in milliseconds. */
const QUICK = 500;

export interface Band {
	low: number;
	high: number;
}
/** Between which a pinch takes the stem and does not crush it. It gets wider as the level goes over what the plant asks. */
export function band(a: Action, level: number): Band {
	const [firm, half] = [FIRM[a.ref as Pick] ?? USUAL, 0.085 + 0.065 * ease(a, level)];
	return { low: firm - half, high: Math.min(0.97, firm + half) };
}

/** What became of a pinch: it came away clean, sprang back, or was crushed. */
export type End = 'comes' | 'slips' | 'crushed';

/** Fingers closing on a stem for as long as the mouse is held. Let go too soon it springs back; too late, and it is crushed. */
export class Pinch {
	grip = 0;
	readonly band: Band;
	private readonly long: number;

	constructor(readonly a: Action, level: number) {
		this.band = band(a, level);
		this.long = (2 * (a.duration_ms ?? QUICK)) / 1000;
	}

	/** `on` is whether the look is still on the stem. Returns how it ended, once it has. */
	step(dt: number, held: boolean, on: boolean): End | null {
		if (held && on) {
			this.grip = Math.min(1, this.grip + dt / this.long);
			return this.grip >= 1 ? 'crushed' : null;
		}
		return !held && this.grip > this.band.high ? 'crushed' : held || this.grip < this.band.low ? 'slips' : 'comes';
	}
}

/** Which of some places a look from `eye` along `look`, of length 1, passes nearest to, of those it passes within their own reach. */
export function aimed(eye: Spot3, look: Spot3, places: readonly { at: Spot3; r: number }[], far = Infinity): number | null {
	let [best, least]: [number | null, number] = [null, 1];
	places.forEach(({ at, r }, i) => {
		const [x, y, z] = [at.x - eye.x, at.y - eye.y, at.z - eye.z];
		const on = x * look.x + y * look.y + z * look.z;
		if (on <= 0 || Math.hypot(x, y, z) > far) return;
		const off = Math.sqrt(Math.max(0, x * x + y * y + z * z - on * on)) / r;
		if (off < least) [best, least] = [i, off];
	});
	return best;
}
interface Spot3 {
	x: number;
	y: number;
	z: number;
}

/** What has been picked, by where it stood, and how long until each is back, in seconds. */
export class Gone {
	private readonly left: Map<string, number>;
	/** Those the player picked, as a save has no others. */
	private readonly own: Set<string>;
	/** When each that the zone told of is back, by its clock. */
	private readonly till = new Map<string, number>();

	constructor(kept?: Record<string, number>) {
		this.left = new Map(Object.entries(kept ?? {}).flatMap(([k, v]): [string, number][] => (Number(v) > 0 ? [[k, Math.min(REGROWS, Number(v))]] : [])));
		this.own = new Set(this.left.keys());
	}

	take(id: string): void {
		this.left.set(id, REGROWS);
		this.own.add(id);
	}

	/** Has one be bare for so many seconds from `now`, whoever picked it. Says whether it was not. */
	told(id: string, left: number, now: number): boolean {
		if (!(left > 0)) return false;
		const anew = !this.left.has(id);
		this.left.set(id, Math.min(REGROWS, left));
		this.till.set(id, now + this.left.get(id)!);
		return anew;
	}

	has(id: string): boolean {
		return this.left.has(id);
	}

	get all(): string[] {
		return [...this.left.keys()];
	}

	/** Goes on growing, what the zone told of by its clock whatever is open. `by` says whether the player is too near one to have it come up before their eyes. Returns those that are back. */
	grow(dt: number, now: number, by: (id: string) => boolean): string[] {
		const back: string[] = [];
		for (const [id, was] of this.left) {
			const till = this.till.get(id);
			const left = till === undefined ? was - dt : till - now;
			if (left > 0 || by(id)) this.left.set(id, Math.max(1e-3, left));
			else {
				this.left.delete(id);
				this.own.delete(id);
				this.till.delete(id);
				back.push(id);
			}
		}
		return back;
	}

	/** As a save has them. */
	get kept(): Record<string, number> {
		return Object.fromEntries([...this.left].filter(([k]) => this.own.has(k)).map(([k, v]) => [k, Math.ceil(v)]));
	}
}

export const forage = (ref: Pick): Action => action('foraging', ref);
/** What a place gives first, by which it is named. */
export const gets = (ref: Pick): Ref => forage(ref).outputs![0].item_ref as Ref;
