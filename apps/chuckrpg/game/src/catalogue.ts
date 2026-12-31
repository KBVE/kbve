import PLANS from './houses.json';
import { carried, goods, settled } from './household';
import { kind, type Ref } from './pack';
import { plain, SETS, trinket } from './trinkets';
import { HAMLET, STEADS, type House } from './valley';

/** Each thing within a house as the game sets it, in the house's own metres: what lies in what is worked out from this alone, so every page and the zone agree. */
export interface Listed {
	id: number;
	name: string;
	min: [number, number, number];
	max: [number, number, number];
	ref: Ref | null;
	holds: boolean;
	/** What it lies in, by id, if anything. */
	in: number | null;
}

/** A place in what holds things where one thing may be put down, its foot in the house's own metres. */
export interface Slot {
	into: number;
	slot: number;
	x: number;
	y: number;
	z: number;
}

/** What is within one house of the village: its place in `HAMLET`, its things by id, and where things may be put. */
export interface Stocked {
	key: string;
	at: number;
	things: Map<number, Listed>;
	slots: Slot[];
}

/** The most places one thing that holds others has, and the least side of one, in metres. */
const MOST = 6;
const CELL = 0.1;
/** How far over its foot the floor of what holds things is, at most, in metres. */
const FLOOR = 0.03;
/** How far over its rim a thing still lies in what holds it, in metres. */
const HEAPED = 0.1;
/** How much wider than what holds it a thing may be. */
const OVER = 1.5;

type Row = [id: number, name: string, x: number, y: number, z: number, half: number, high: number, w: number, d: number, on: number, top: number];

const bulk = ({ min, max }: Pick<Listed, 'min' | 'max'>) => (max[0] - min[0]) * (max[1] - min[1]) * (max[2] - min[2]);
const floor = ({ min, max }: Pick<Listed, 'min' | 'max'>) => (max[0] - min[0]) * (max[2] - min[2]);

/** Each thing within a house, where the game sets it, with what it lies in. */
function listed(house: House): Map<number, Listed> {
	const rows = PLANS[house].things as unknown as Row[];
	const own = goods(PLANS[house]);
	const now = settled(own);
	const out = new Map<number, Listed>();
	for (const [id, name, x, y, z, half, high, w, d, on, top] of rows) {
		const by = on < 0 ? [0, 0, 0] : carried(own, now, { on, top, x, z, half });
		if (!by) continue;
		const [cx, cy, cz] = [x + by[0], y + by[1], z + by[2]];
		const { ref, holds } = trinket(name);
		out.set(id, { id, name, min: [cx - w / 2, cy, cz - d / 2], max: [cx + w / 2, cy + high, cz + d / 2], ref, holds, in: null });
	}
	const all = [...out.values()];
	for (const one of all) {
		const c = [(one.min[0] + one.max[0]) / 2, (one.min[1] + one.max[1]) / 2, (one.min[2] + one.max[2]) / 2];
		let least = Infinity;
		for (const into of all) {
			if (into === one || !into.holds) continue;
			const size = bulk(into);
			if (size <= bulk(one) || size >= least) continue;
			if (c[0] < into.min[0] || c[0] > into.max[0] || c[2] < into.min[2] || c[2] > into.max[2] || c[1] < into.min[1] || c[1] > into.max[1] + HEAPED) continue;
			[one.in, least] = [into.id, size];
		}
	}
	return out;
}

/** Where things may be put in each that holds them: a few places on its floor, the middle first, clear of what was in it to begin with. */
function places(things: Map<number, Listed>): Slot[] {
	const out: Slot[] = [];
	for (const into of things.values()) {
		if (!into.holds) continue;
		const [w, d] = [into.max[0] - into.min[0], into.max[2] - into.min[2]];
		const [n, m] = [Math.max(1, Math.min(3, Math.floor(w / CELL))), Math.max(1, Math.min(3, Math.floor(d / CELL)))];
		const middle = [(into.min[0] + into.max[0]) / 2, (into.min[2] + into.max[2]) / 2];
		const lying = [...things.values()].filter((t) => t.in === into.id);
		const cells: [number, number][] = [];
		for (let i = 0; i < n; i++) for (let j = 0; j < m; j++) cells.push([into.min[0] + ((i + 0.5) * w) / n, into.min[2] + ((j + 0.5) * d) / m]);
		const y = into.min[1] + Math.min(FLOOR, (into.max[1] - into.min[1]) * 0.15);
		cells
			.filter(([x, z]) => !lying.some((t) => x > t.min[0] - 0.02 && x < t.max[0] + 0.02 && z > t.min[2] - 0.02 && z < t.max[2] + 0.02))
			.sort((a, b) => Math.hypot(a[0] - middle[0], a[1] - middle[1]) - Math.hypot(b[0] - middle[0], b[1] - middle[1]))
			.slice(0, MOST)
			.forEach(([x, z], slot) => out.push({ into: into.id, slot, x: round(x), y: round(y), z: round(z) }));
	}
	return out;
}

const round = (n: number) => Math.round(n * 1000) / 1000;

let made: Map<string, Stocked> | null = null;
/** Every house of the village by its key in `STEADS`. Houses of one kind hold the same things, by the same ids. */
export function catalogue(): Map<string, Stocked> {
	if (made) return made;
	const kinds = new Map<House, { things: Map<number, Listed>; slots: Slot[] }>();
	made = new Map();
	HAMLET.forEach(({ house }, at) => {
		if (!kinds.has(house)) {
			const things = listed(house);
			kinds.set(house, { things, slots: places(things) });
		}
		made!.set(STEADS[at], { key: STEADS[at], at, ...kinds.get(house)! });
	});
	return made;
}

/** The thing each that can be put down is drawn as and sized by: the first of its kind in the village, or of what it is a variant of. */
export function model(ref: Ref): Listed | null {
	const name = SETS[(kind(ref).variant?.of_ref as Ref | undefined) ?? ref];
	if (!name || !(ref in SETS)) return null;
	for (const { things } of catalogue().values()) for (const t of things.values()) if (plain(t.name) === name) return t;
	return null;
}

/** Whether a thing of `ref` may go in a slot of the house: one that is there, in what is not too small for it, of food that can be put down. */
export function takes(stocked: Stocked, into: number, slot: number, ref: Ref): boolean {
	const holder = stocked.things.get(into);
	const like = model(ref);
	return !!holder && !!like && stocked.slots.some((s) => s.into === into && s.slot === slot) && floor(like) <= floor(holder) * OVER;
}
