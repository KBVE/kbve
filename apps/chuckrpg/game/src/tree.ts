import { BufferAttribute, BufferGeometry, Quaternion, Vector3 } from 'three';
import { chance } from './masonry';

/*
 * rareicon's trees (apps/rareicon/game/src/scenery/tree.rs), grown all round instead of on a page. Its numbers are in
 * its own pixels, and so are these; where a limb left to one side or the other there, it leaves at a turn about its parent here.
 */

/** Metres to one of its pixels, along a limb and through it: its trunks are drawn stouter than life. */
export const PIXEL = 0.088;
export const STOUT = 0.5;
const TRUNK = { high: 82, vary: 6, foot: 9.5, wander: 3.2 };
const GIRTH = [0.42, 1.34];
const BOUGHS = 7;
const BOUGH = { clear: 5, reach: 34, vary: 7, foot: 0.56, riseVary: 0.4, young: 0.55 };
const DEPTH = 5;
/** Murray's law: the cube of a limb's width is that of all that leaves it. */
const MURRAY = 3;
const THIN = 0.48;
const LEAST = 0.1;
const CARRY = 0.9;
const CROWN = { reach: 0.72, foot: 0.94, lean: 0.5 };
/** How far a limb reaches for the light, and how far its weight bends it down. */
const LIGHT = 0.2;
const WEIGHT = 0.42;
const DROOP = -0.22;
/** A leaf's turn from the one before it, which limbs keep to as well. */
const GOLDEN = 2.399963;

export type Build = 'spreading' | 'upright' | 'pine' | 'bush';
const BUILDS = {
	/** Like an oak: a wide crown on heavy low boughs. */
	spreading: { low: 0.36, high: 0.84, rise: 0.16, reach: 1.12, sibling: 0.42, forks: 0.62, head: 0.4 },
	/** A stem that goes on to the top, with shorter boughs. */
	upright: { low: 0.4, high: 0.94, rise: 0.3, reach: 0.74, sibling: 0.28, forks: 0.1, head: 0.5 },
	/** A straight stem that comes to a point, all of whose boughs are fronds. */
	pine: { low: 1, high: 1, rise: 0, reach: 0, sibling: 0.2, forks: 0, head: 0.08 },
} as const;

/** A bush: how many stems come from its root, how long they are and how thick. */
const BUSH = { stems: 11, long: 24, foot: 1.5 };

/** A pine: how much taller than other trees, how thick its stem is beside theirs, how far its lowest fronds reach, how far up they begin, and in how many tiers they are. */
const PINE = { tall: 1.5, thick: 0.72, wide: 37, low: 0.17, tiers: 15 };

/** One kind of tree. The same `seed` grows the same tree. */
export interface Kind {
	seed: number;
	build: Build;
	/** How far grown it is, 0 to 1. */
	age: number;
	/** One that died keeps no leaf and no twig. */
	dead?: boolean;
	/** Whether it is an ash, which grows as an elm does. */
	ash?: boolean;
}

/** One stroke of wood: its middle line, and how wide it is from end to end. */
export interface Limb {
	depth: number;
	points: Vector3[];
	foot: number;
	tip: number;
	taper: number;
	/** Whether it comes out of the side of another, and does not go on from its end. */
	side?: boolean;
	/** Which bough out of the side of the trunk it is or grows on, from 1. */
	bough?: number;
}

const lerp = (a: number, b: number, t: number) => a + (b - a) * t;
const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));
const ease = (t: number) => {
	const c = clamp(t, 0, 1);
	return c * c * c * (c * (c * 6 - 15) + 10);
};
/** What is kept of a width when a limb leaves it, and the width of that limb. */
function shed(parent: number, sibling: number): [kept: number, off: number] {
	const kept = parent / (1 + sibling ** MURRAY) ** (1 / MURRAY);
	return [kept, kept * sibling];
}
/** How far from its parent's way a limb leaves, by the balance of what their widths carry. */
function leaves(parent: number, kept: number, off: number): number {
	const raw = Math.acos(clamp((parent ** 4 + off ** 4 - kept ** 4) / (2 * parent ** 2 * off ** 2), -1, 1));
	return lerp(lerp(0.92, 0.48, Math.sqrt(clamp(off / parent, 0, 1))), raw, 0.18);
}
/** Toward the light, and down by its own weight. */
function pulled(way: Vector3, radius: number): Vector3 {
	const to = way.clone();
	to.y += LIGHT - WEIGHT * Math.min(1, radius / TRUNK.foot);
	to.normalize();
	if (to.y < DROOP) to.setY(DROOP).normalize();
	return to;
}
/** Some way square to `way`, the same for ways that are close. */
const square = (way: Vector3) => new Vector3(0.31, 0.17, 0.94).cross(way).normalize();

export const widthAt = ({ foot, tip, taper }: Limb, t: number): number => lerp(foot, tip, t ** taper);

/** All the wood of a tree from its foot up, in pixels. */
export function grow(kind: Kind): Limb[] {
	const { seed, build, age, dead } = kind;
	if (build === 'bush') return stems(kind);
	const b = BUILDS[build];
	const roll = (step: number, salt = 0) => chance(seed, step, 71 + salt);
	const about = (step: number, middle: number) => middle * (1 + (roll(step) - 0.5) * 0.6);
	const sibling = about(1, b.sibling);
	// Past full age a tree goes on getting taller and wider, but its trunk thickens little more and its boughs sag no further.
	const ripe = Math.min(1, age);
	const girth = lerp(GIRTH[0], GIRTH[1], Math.min(1.2, age) ** 1.5) * (build === 'pine' ? PINE.thick : 1);
	const thrift = girth / GIRTH[1];
	const curls = about(3, 0.28) * lerp(1.35, 0.85, ripe);
	const sags = about(4, 0.3) * lerp(0.45, 1.4, ripe);
	const bushy = about(7, 4.5);
	const bias = about(6, 1.45);
	const out: Limb[] = [];

	const full = (TRUNK.high + (roll(20) - 0.5) * 2 * TRUNK.vary) * (build === 'pine' ? PINE.tall : 1);
	const forked = roll(8) < b.forks && age > 0.6;
	const fork = lerp(0.52, 0.7, roll(9));
	const high = full * (forked ? fork : age);
	const leans = new Vector3(roll(21) - 0.5, 0, roll(22) - 0.5).multiplyScalar((build === 'pine' ? 0.6 : 2) * TRUNK.wander);
	const drift = (salt: number, up: number) => {
		const at = up / 14;
		const i = Math.floor(at);
		return lerp(roll(i, salt), roll(i + 1, salt), ease(at - i)) * 2 - 1;
	};
	const rows = Math.max(4, Math.round(high / 9));
	const trunk: Limb = {
		depth: -1,
		points: Array.from({ length: rows + 1 }, (_, i) => {
			const up = (high * i) / rows;
			const along = Math.min(1, up / full);
			const belly = Math.sin(along * Math.PI) * (build === 'pine' ? 0.5 : 2.4);
			return new Vector3(leans.x * along + drift(1, up) * belly, up, leans.z * along + drift(2, up) * belly);
		}),
		foot: TRUNK.foot * girth,
		tip: TRUNK.foot * girth * lerp(0.66, b.head, ripe),
		taper: 1.05,
	};
	out.push(trunk);

	/** One limb, and all that leaves it. `entry` is its parent's way at the join, and `to` the way it settles on. */
	function limb(from: Vector3, entry: Vector3, to: Vector3, long: number, radius: number, depth: number, salt: number, side = true): void {
		const own = (step: number) => chance(step, salt, seed);
		const curl = curls * long - sags * long * Math.min(1, radius / TRUNK.foot);
		const bow = (own(30) - 0.5) * 0.2 * long;
		const steps = depth === 0 ? 7 : depth < 3 ? 4 : 2;
		const points = [from.clone()];
		const at = from.clone();
		for (let i = 1; i <= steps; i++) {
			const t = (i - 0.5) / steps;
			const way = entry.clone().lerp(to, ease(t / (depth ? 0.2 : 0.28))).normalize();
			const aside = square(way);
			const steady = clamp(radius / 1.5, 0.28, 1);
			const sway = (bow * Math.PI * Math.cos(t * Math.PI) + (own(40 + i) - 0.5) * 9 * steady) / Math.max(1, long);
			way.addScaledVector(aside, sway).addScaledVector(aside.cross(way), ((own(50 + i) - 0.5) * 9 * steady) / Math.max(1, long));
			way.y += (curl * 2 * t) / Math.max(1, long);
			at.addScaledVector(way.normalize(), long / steps);
			points.push(at.clone());
		}
		const ends = (r: number, d: number) => d >= DEPTH || shed(r, sibling)[0] * THIN < LEAST;
		const minors = ends(shed(radius, sibling)[0] * THIN, depth + 1) ? 2 : radius / thrift > bushy && depth <= 1 ? 3 : 2;
		let kept = radius;
		for (let i = 0; i < minors; i++) kept = shed(kept, sibling)[0];
		const tip = kept * THIN;
		const foot = radius * (depth ? 1 : 1.2);
		const ending = depth >= DEPTH || tip < LEAST;
		const taper = depth ? lerp(0.8, 0.45, depth / DEPTH) : 0.5;
		const self: Limb = { depth, points, foot, tip: ending ? 0 : Math.min(tip, foot * 0.92), taper, side };
		out.push(self);
		if (ending) return;

		const last = points[steps].clone().sub(points[steps - 1]).normalize();
		const reach = (r: number, w: number) => long * (w / r) ** (2 / 3);
		// One goes on, and the rest leave it at an angle, each a turn round from the one before.
		limb(points[steps], last, pulled(last, tip), reach(radius, tip) * CARRY, tip, depth + 1, Math.imul(salt, 31) + 7, false);
		for (let i = 0; i < minors; i++) {
			const least = depth ? 0.4 : 0.3;
			const along = least + (0.94 - least) * ((i + own(80 + i)) / minors) ** bias;
			const place = along * steps;
			const k = Math.min(steps - 1, Math.floor(place));
			const start = points[k].clone().lerp(points[k + 1], place - k);
			const run = points[k + 1].clone().sub(points[k]).normalize();
			const width = widthAt(self, along);
			const [on, off] = shed(width, sibling);
			const split = clamp(leaves(width, on, off) + (own(60 + i) - 0.5) * 0.28, 0.48, ends(off, depth + 1) ? 1.05 : 0.92);
			const turn = salt * 1.7 + i * GOLDEN + (own(90 + i) - 0.5) * 0.8;
			const away = run.clone().applyAxisAngle(square(run).applyAxisAngle(run, turn), split);
			limb(start, run, pulled(away, off), reach(width, off) * lerp(1, 0.72, along) * (0.85 + own(70 + i) * 0.3), off, depth + 1, Math.imul(salt, 31) + 11 + i * 5);
		}
	}

	const boughs = build === 'pine' ? 0 : BOUGHS;
	const grown = lerp(BOUGH.young, 1, age);
	const [low, top] = [b.low, b.high].map((v) => v * (forked ? Math.min(1, (fork - BOUGH.clear / full) / b.high) : 1));
	const first = roll(23) * Math.PI * 2;
	const stem = forked ? full : high;
	for (let i = 0; i < boughs; i++) {
		const step = (top - low) / BOUGHS;
		const up = (low + step * (i + 0.5) + (roll(600 + i) - 0.5) * step * 0.7) * stem;
		if (up > high - BOUGH.clear) continue;
		const place = (up / high) * rows;
		const k = Math.min(rows - 1, Math.floor(place));
		const at = trunk.points[k].clone().lerp(trunk.points[k + 1], place - k);
		const entry = trunk.points[k + 1].clone().sub(trunk.points[k]).normalize();
		const climb = (up / stem - low) / (top - low);
		const rise = about(2, b.rise) + climb * BOUGH.riseVary + (roll(800 + i) - 0.5) * BOUGH.riseVary;
		const turn = first + i * GOLDEN + (roll(850 + i) - 0.5) * 0.7;
		const away = new Vector3(Math.cos(turn), rise, Math.sin(turn)).normalize();
		const long = (BOUGH.reach + (roll(700 + i) - 0.5) * 2 * BOUGH.vary) * b.reach * grown * lerp(1.08, 0.72, climb);
		limb(at, entry, away, long, widthAt(trunk, up / high) * BOUGH.foot, 0, 101 + i * 13);
	}
	let many = 0;
	let on = 0;
	for (const l of out) {
		if (l.depth === 0) on = ++many;
		if (l.depth >= 0) l.bough = on;
	}
	const head = trunk.points[rows];
	const entry = head.clone().sub(trunk.points[rows - 1]).normalize();
	const lean = new Vector3((roll(90) - 0.5) * CROWN.lean, 1, (roll(91) - 0.5) * CROWN.lean).normalize();
	const reach = BOUGH.reach * CROWN.reach * b.reach * grown;
	const foot = trunk.tip * CROWN.foot;
	if (!boughs) trunk.tip = 0;
	else if (!forked) limb(head, entry, lean, reach, foot, 0, 907, false);
	else {
		const [each] = shed(foot, 1);
		const axis = square(lean).applyAxisAngle(lean, roll(92) * 6);
		for (const side of [-1, 1]) limb(head, entry, pulled(lean.clone().applyAxisAngle(axis, side * 0.42), each), reach * 1.3, each, 0, 911 + side, false);
	}

	const count = 3 + Math.round(age * 4);
	for (let i = 0; i < count; i++) {
		const turn = first + ((i + 0.5 + (roll(400 + i) - 0.5) * 0.8) / count) * Math.PI * 2;
		const far = (20 + (roll(200 + i) - 0.5) * 9) * lerp(0.4, 1, age);
		const bend = (roll(300 + i) - 0.5) * 0.84;
		const heft = 0.7 + roll(500 + i) * 0.7;
		out.push({
			depth: -2,
			points: Array.from({ length: 5 }, (_, k) => {
				const t = k / 4;
				const angle = turn + bend * t * t;
				// It starts within the trunk, some way up, and ends under the ground.
				return new Vector3(Math.cos(angle), 0, Math.sin(angle)).multiplyScalar(trunk.foot * 0.1 + far * t).setY(6.5 * heft * (1 - t) ** 2.4 - 6 * t * t);
			}),
			foot: 3.9 * heft * girth,
			tip: 0.4,
			taper: 1.35,
		});
	}
	return dead ? out.filter((l) => l.depth < 3) : out;
}

/** A spray of leaves: where its middle is, how far it reaches, and which way is out of the crown from there. */
export interface Spray {
	at: Vector3;
	big: number;
	out: Vector3;
	/** How deep in the crown it is, from 0 at its heart to 1 on its rim. */
	rim: number;
	/** Which bough most of it hangs from, as a limb has it, or 0. */
	bough: number;
}

/** How high the lowest leaves of a tree hang, in pixels. */
const LOWEST = 22;
/** The leaves that hang from thin wood, as rareicon hangs them, gathered into sprays no nearer to each other than `apart`, in pixels. */
export function sprays(limbs: readonly Limb[], apart: number): Spray[] {
	const bole = limbs[0].foot;
	const found: { at: Vector3; sum: Vector3; n: number; bough: number }[] = [];
	for (const l of limbs) {
		if (l.depth < 1) continue;
		const steps = l.points.length - 1;
		const long = l.points[0].distanceTo(l.points[steps]);
		const nodes = Math.max(1, Math.round(long / 3));
		for (let i = nodes; i > nodes * 0.2; i--) {
			const t = i / nodes;
			if (widthAt(l, t) > bole * 0.2) continue;
			const k = Math.min(steps - 1, Math.floor(t * steps));
			const at = l.points[k].clone().lerp(l.points[k + 1], t * steps - k);
			if (at.y < LOWEST) continue;
			const near = found.find((f) => f.at.distanceToSquared(at) < apart * apart);
			if (near) {
				near.sum.add(at);
				near.n++;
			} else found.push({ at, sum: at.clone(), n: 1, bough: l.bough ?? 0 });
		}
	}
	const middle = new Vector3();
	for (const f of found) middle.add(f.at.copy(f.sum).divideScalar(f.n));
	middle.divideScalar(found.length || 1);
	const wide = Math.max(1, ...found.map((f) => f.at.distanceTo(middle)));
	return found.map(({ at, n, bough }) => {
		const out = at.clone().sub(middle);
		return { at, big: 2 + apart * (0.95 + 0.35 * Math.min(1, n / 8)), rim: clamp(out.length() / wide, 0, 1), out: out.normalize(), bough };
	});
}

/** How finely a tree is drawn: how thin its thinnest limbs are, how many sides wood has by its depth, and how far apart its sprays are. */
export interface Detail {
	depth: number;
	sides: readonly [trunk: number, bough: number, rest: number];
	apart: number;
	/** Whether the middle of a spray stands out of it, so that it is no board from the side. */
	cupped?: boolean;
	/** How far out in its crown a spray must be to be drawn: the rest are hidden by those about them. */
	shell?: number;
	/** A bush's twigs: how many there are, in how many pieces each bends, and how long they are beside those seen near by. */
	twigs: readonly [many: number, bends: number, long: number];
}
export const DETAILS: readonly Detail[] = [
	{ depth: 2, sides: [12, 7, 3], apart: 5.4, cupped: true, twigs: [230, 2, 1] },
	{ depth: 0, sides: [6, 3, 3], apart: 5.4, cupped: true, shell: 0.55, twigs: [80, 1, 1.45] },
];
/** As it stops the sun. */
export const SHADE: Detail = { depth: 1, sides: [8, 5, 3], apart: 7, twigs: [80, 1, 1.45] };
/** How wide and high a picture of bark lies on a trunk, in metres. */
export const BARK = 1.2;

/** A tree's parts as plain numbers, which a worker can hand over. `lie` is where in its picture a corner is, and for wood how far round and along it, in metres, less 100. `grain` is how far it sways, how much light comes to it through the crown, and a leaf's own shade or a root's trunk's width at its foot. */
export interface Shape {
	position: Float32Array;
	normal: Float32Array;
	lie: Float32Array;
	grain: Float32Array;
	index: Uint16Array;
	/** Which bough each corner is on, from 1, or 0. */
	bough?: Uint8Array;
}
export const WOOD = -100;
/** How many sprays there are in the picture of them, side by side, and how many twigs of a bush after those. */
export const PICKS = 4;
export const TWIGS = 2;
/** How many fronds of a pine come after those, and how many pictures that makes. */
export const FRONDS = 2;
export const PICTURES = PICKS + TWIGS + FRONDS;

/** A twig of a bush, from within it to its tip, in pixels: which way it grows, which way it faces, how long it is, and how much light comes to its tip. */
interface Twig {
	tip: Vector3;
	way: Vector3;
	face: Vector3;
	out: Vector3;
	long: number;
	light: number;
}
/** The twigs of a bush: they come out all over a dome of a few lumps, each its own way but all outward and up, and every fourth from deeper in, where it closes the gaps between them. */
export function twigs({ seed, age }: Kind, many: number, longer = 1): Twig[] {
	const own = (i: number, salt: number) => chance(i, salt, seed);
	const [wide, high] = [BUSH.long * age * 0.92, BUSH.long * age * 0.84];
	const lumps = Array.from({ length: 7 }, (_, i) => {
		const [turn, up] = [i * GOLDEN + own(i, 21), 0.15 + own(i, 22) * 0.7];
		return new Vector3(Math.cos(turn) * Math.sqrt(1 - up * up), up, Math.sin(turn) * Math.sqrt(1 - up * up));
	});
	return Array.from({ length: many }, (_, i) => {
		const y = 1 - ((i + 0.5) / many) * 1.32;
		const turn = i * GOLDEN;
		const flat = Math.sqrt(1 - y * y);
		const out = new Vector3(Math.cos(turn) * flat, y, Math.sin(turn) * flat);
		const lump = Math.max(...lumps.map((l) => l.dot(out)));
		const deep = i % 4 === 3;
		const far = (0.6 + 0.42 * clamp((lump - 0.6) / 0.36, 0, 1) + own(i, 23) * 0.12) * (deep ? 0.76 : 1);
		const tip = new Vector3(out.x * wide * far, high * 0.36 + out.y * high * far, out.z * wide * far);
		const way = out.clone().multiplyScalar(0.8).add(new Vector3((own(i, 24) - 0.5) * 0.9, 0.42 + (own(i, 25) - 0.5) * 0.5, (own(i, 26) - 0.5) * 0.9)).normalize();
		const face = out.clone().addScaledVector(way, -out.dot(way));
		if (face.lengthSq() < 0.02) face.copy(square(way));
		face.normalize().applyAxisAngle(way, (own(i, 27) - 0.5) * 2.2);
		return { tip, way, face, out, long: (8.2 + own(i, 28) * 2.6) * longer * (0.6 + 0.4 * age), light: (deep ? 0.5 : 1) * (0.5 + 0.5 * clamp(tip.y / (high * 1.1), 0, 1)) * (0.45 + 0.55 * clamp((lump - 0.6) / 0.36, 0, 1)) };
	});
}

/** The fronds of a pine, as a bush's twigs are: tier over tier from its top down, each tier wider than the one over it, and those within one a turn round from each other. */
export function fronds(kind: Kind, many: number, broader = 1): (Twig & { broad: number })[] {
	const { seed, age } = kind;
	const own = (i: number, salt: number) => chance(i, salt, seed);
	const [stem] = grow(kind);
	const top = stem.points[stem.points.length - 1].y;
	const [wide, tiers] = [PINE.wide * (0.5 + 0.5 * Math.min(1.3, age)), Math.round(PINE.tiers * (0.6 + 0.4 * age))];
	return Array.from({ length: many }, (_, i) => {
		// As many to a tier as it is wide.
		const down = Math.sqrt((i + 0.5) / many);
		const tier = (Math.floor(down * tiers) + 0.35 + own(i, 31) * 0.4) / tiers;
		const turn = i * GOLDEN + own(i, 32) * 0.5;
		const y = lerp(top * 0.985, top * PINE.low, tier);
		const long = wide * (0.1 + 0.9 * tier ** 0.85) * (0.82 + own(i, 33) * 0.3);
		// Those near the top reach for the light, and the lowest hang.
		const rise = lerp(0.75, -0.42, tier ** 0.6) + (own(i, 34) - 0.5) * 0.2;
		const way = new Vector3(Math.cos(turn), rise, Math.sin(turn)).normalize();
		const at = Math.min(stem.points.length - 1.001, (y / top) * (stem.points.length - 1));
		const from = stem.points[Math.floor(at)].clone().lerp(stem.points[Math.ceil(at)], at % 1).setY(y);
		const out = new Vector3(Math.cos(turn), 0.35, Math.sin(turn)).normalize();
		const face = new Vector3(0, 1, 0).addScaledVector(way, -way.y).normalize().applyAxisAngle(way, (own(i, 35) - 0.5) * 0.7);
		return { tip: from.addScaledVector(way, long), way, face, out, long, broad: long * (0.62 - 0.14 * (1 - tier)) * broader, light: 0.62 + 0.38 * (1 - tier) };
	});
}

export function shape(kind: Kind, { depth, sides, apart, cupped, shell = 0, twigs: [many, bends, longer] }: Detail): Shape {
	const limbs = grow(kind);
	const [position, normal, lie, grain, index, on]: number[][] = [[], [], [], [], [], []];
	const tall = Math.max(...limbs.map((l) => l.points[l.points.length - 1].y));
	const sway = (at: Vector3) => clamp(at.y / tall, 0, 1) ** 1.6 * 0.6 + Math.min(1, Math.hypot(at.x, at.z) / 45) * 0.4 * clamp(at.y / 20, 0, 1);
	const count = () => position.length / 3;
	// A root knows how wide the trunk it comes out of is at its foot, in metres.
	const foot = widthAt(limbs[0], 0) * 1.5 * STOUT * PIXEL;
	for (const l of limbs) {
		if (l.depth > depth || (l.depth === -2 && depth < 0)) continue;
		const n = l.depth === -1 ? sides[0] : l.depth < 1 || (l.depth === 1 && !l.side) ? sides[1] : sides[2];
		// Thin or far wood has fewer rows.
		const step = l.depth > 1 || (l.depth === 0 && depth === 0) ? 2 : 1;
		const line = l.points.filter((_, i) => i % step === 0 || i === l.points.length - 1);
		// A bough turns out of the trunk within it: were the bend drawn, its elbow would stand out of the bark.
		if (l.side && l.depth === 0) {
			const [start, bend] = l.points;
			line.splice(0, step === 1 ? 2 : 1, start.clone().setY(bend.y));
		}
		const from = count();
		// Whole pictures round a trunk, or there would be a seam. On thin wood none is seen.
		const about = l.foot * STOUT * Math.PI * 2 * PIXEL;
		const round = about > BARK * 0.7 ? Math.round(about / BARK) * BARK : about;
		const turn = new Quaternion();
		let way = line[1].clone().sub(line[0]).normalize();
		const side = square(way);
		let along = 0;
		line.forEach((p, i) => {
			const last = line.length - 1;
			const next = line[Math.min(last, i + 1)].clone().sub(line[Math.max(0, i - 1)]).normalize();
			side.applyQuaternion(turn.setFromUnitVectors(way, next));
			way = next;
			if (i) along += p.distanceTo(line[i - 1]);
			const t = i / last;
			// The trunk spreads where it goes into the ground, and what goes on from its top starts as wide as that is.
			const wide = (!i && l.depth === 0 && !l.side ? limbs[0].tip : widthAt(l, t) * (!i && l.depth === -1 ? 1.5 : 1)) * STOUT;
			const other = way.clone().cross(side);
			for (let k = 0; k <= n; k++) {
				const a = (k / n) * Math.PI * 2;
				const off = side.clone().multiplyScalar(Math.cos(a)).addScaledVector(other, Math.sin(a));
				const at = p.clone().addScaledVector(off, wide);
				position.push(at.x * PIXEL, (at.y - (l.depth === -1 && !i ? 6 : 0)) * PIXEL, at.z * PIXEL);
				normal.push(off.x, off.y, off.z);
				lie.push(WOOD + (k / n) * round, along * PIXEL + l.depth * 3.7);
				grain.push(sway(p), kind.dead ? 1 : l.depth < 0 ? 0.85 : 0.6, l.depth === -2 ? foot : 0);
				on.push(l.bough ?? 0);
				if (i && k) index.push(...[0, 1, n + 1, 1, n + 2, n + 1].map((c) => from + (i - 1) * (n + 1) + k - 1 + c));
			}
		});
	}
	const pine = kind.build === 'pine';
	if (kind.build === 'bush' || pine)
		(pine ? fronds(kind, Math.round(many * 0.62), (1 + longer) / 2) : twigs(kind, many, longer).map((t) => ({ ...t, broad: t.long }))).forEach(({ tip, way, face, out, long, light, broad }, i) => {
			const pick = PICKS + (pine ? TWIGS : 0) + Math.floor(chance(i, kind.seed, 230) * (pine ? FRONDS : TWIGS));
			const [right, flip] = [way.clone().cross(face), chance(i, kind.seed, 231) < 0.5];
			const from = count();
			for (let k = 0; k <= bends; k++) {
				const v = k / bends;
				for (const side of [-1, 0, 1]) {
					// Folded along its stem, and its tip hangs over a little.
					const p = tip.clone().addScaledVector(way, (v - 1) * long).addScaledVector(right, side * broad * 0.5).addScaledVector(face, (side ? -0.17 : 0) * broad + (0.12 * Math.sin(v * Math.PI) - 0.1 * v) * long);
					position.push(p.x * PIXEL, p.y * PIXEL, p.z * PIXEL);
					const soft = out.clone().multiplyScalar(0.8).addScaledVector(right, side * 0.3).setY(out.y * 0.8 + 0.35).normalize();
					normal.push(soft.x, soft.y, soft.z);
					lie.push((pick + (flip ? 1 - side : 1 + side) / 2) / PICTURES, v);
					grain.push(sway(tip) + 0.14 * v, light * (pine ? 0.3 + 0.7 * v ** 0.7 : 0.12 + 0.88 * v ** 0.8), chance(i, kind.seed, 232));
					if (k && side < 1) {
						const a = from + (k - 1) * 3 + side + 1;
						index.push(a, a + 1, a + 4, a, a + 4, a + 3);
					}
				}
			}
		});
	else if (!kind.dead)
		sprays(limbs, apart).forEach(({ at, big, out, rim, bough }, i) => {
			if (rim < shell) return;
			const own = (salt: number) => chance(i, kind.seed, 200 + salt);
			// Two crossed, so that neither is ever seen edge on without the other.
			const face = out.clone().multiplyScalar(0.8).add(new Vector3(own(1) - 0.5, own(2) * 0.6, own(3) - 0.5)).normalize();
			const right = square(face).applyAxisAngle(face, own(4) * 6.28);
			const soft = out.clone().multiplyScalar(0.85).setY(out.y * 0.85 + 0.4).normalize();
			for (let c = 0; c < 2; c++) {
				const up = c ? face.clone().addScaledVector(right, 0.35).normalize() : face.clone().cross(right);
				const pick = Math.floor(own(5 + c) * PICKS);
				const size = big * (0.9 + own(7 + c) * 0.25);
				const from = count();
				const ahead = right.clone().cross(up).normalize();
				if (ahead.dot(out) < 0) ahead.negate();
				for (const [u, v, rise] of cupped ? [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0], [0.5, 0.5, 0.42]] : [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0]]) {
					const p = at.clone().addScaledVector(right, (u - 0.5) * 2 * size).addScaledVector(up, (v - 0.5) * 2 * size).addScaledVector(ahead, rise * size);
					position.push(p.x * PIXEL, p.y * PIXEL, p.z * PIXEL);
					normal.push(soft.x, soft.y, soft.z);
					lie.push((pick + u) / PICTURES, v);
					grain.push(sway(at) + 0.12 * v, clamp(0.25 + rim * 0.75 + out.y * 0.12, 0, 1), own(9));
					on.push(bough);
				}
				if (cupped) for (let k = 0; k < 4; k++) index.push(from + k, from + ((k + 1) % 4), from + 4);
				else index.push(from, from + 1, from + 2, from, from + 2, from + 3);
			}
		});
	const bough = new Uint8Array(count());
	bough.set(on);
	return { position: new Float32Array(position), normal: new Float32Array(normal), lie: new Float32Array(lie), grain: new Float32Array(grain), index: new Uint16Array(index), bough };
}

export function solid({ position, normal, lie, grain, index }: Shape): BufferGeometry {
	const g = new BufferGeometry();
	g.setAttribute('position', new BufferAttribute(position, 3));
	g.setAttribute('normal', new BufferAttribute(normal, 3));
	g.setAttribute('uv', new BufferAttribute(lie, 2));
	g.setAttribute('aGrain', new BufferAttribute(grain, 3));
	g.setIndex(new BufferAttribute(index, 1));
	return g;
}

/** A bush's wood: a root, and stems that lean out from it to every side and then up, each with a few twigs. */
function stems({ seed, age }: Kind): Limb[] {
	const own = (i: number, salt: number) => chance(i, salt, seed);
	const out: Limb[] = [{ depth: -1, points: [0, 1, 2].map((y) => new Vector3(0, y, 0)), foot: 3, tip: 2, taper: 1 }];
	const stem = (from: Vector3, way: Vector3, long: number, foot: number, depth: number) => {
		const points = [from];
		for (let i = 1; i <= 4; i++) points.push(points[i - 1].clone().addScaledVector(way.clone().setY(way.y + (i / 4) ** 2 * 0.7).normalize(), long / 4));
		out.push({ depth, points, foot, tip: 0, taper: 0.8, side: depth > 1 });
		return points;
	};
	for (let i = 0; i < BUSH.stems; i++) {
		const turn = i * GOLDEN + own(i, 1) * 0.6;
		const lean = Math.sqrt((i + 0.5) / BUSH.stems) * 1.25;
		const way = new Vector3(Math.cos(turn) * Math.sin(lean), Math.cos(lean), Math.sin(turn) * Math.sin(lean));
		// Its wood ends within its leaves.
		const long = BUSH.long * age * (0.4 + own(i, 2) * 0.14);
		const points = stem(new Vector3(way.x, 0.5, way.z), way, long, BUSH.foot * (0.7 + own(i, 3) * 0.5), 1);
		for (let k = 0; k < 3; k++) {
			const side = square(way).applyAxisAngle(way, k * GOLDEN + own(i * 3 + k, 4) * 2);
			stem(points[k + 1].clone(), way.clone().addScaledVector(side, 0.9).normalize(), long * (0.55 - k * 0.12), BUSH.foot * 0.4, 2);
		}
	}
	return out;
}

/** The kinds that are sown in the valley, each as young as it is first seen. */
const SOWN: readonly Kind[] = [
	{ seed: 11, build: 'spreading', age: 1 },
	{ seed: 27, build: 'spreading', age: 0.82 },
	{ seed: 5, build: 'upright', age: 0.95 },
	{ seed: 42, build: 'upright', age: 0.66, ash: true },
	{ seed: 63, build: 'spreading', age: 0.5 },
	{ seed: 8, build: 'spreading', age: 0.92, dead: true },
	{ seed: 71, build: 'bush', age: 1 },
	{ seed: 72, build: 'bush', age: 0.74 },
	{ seed: 91, build: 'pine', age: 0.9 },
	{ seed: 94, build: 'pine', age: 0.62 },
];
/** How much older than sown a living tree may have grown: taller, with more boughs, and its leaves as large as ever. */
export const STAGES = [0, 0.4, 0.8] as const;
const GROWS = SOWN.flatMap((k, i) => (k.dead || k.build === 'bush' ? [] : [i]));
/** The kinds that stand in the valley: those sown, then each living tree again at every later stage. */
export const KINDS: readonly Kind[] = [...SOWN, ...STAGES.slice(1).flatMap((more) => GROWS.map((i) => ({ ...SOWN[i], age: SOWN[i].age + more })))];
/** Which of `KINDS` a sown kind is once grown to a stage. */
export const aged = (kind: number, stage: number): number => (stage && GROWS.includes(kind) ? SOWN.length + (stage - 1) * GROWS.length + GROWS.indexOf(kind) : kind);
/** A kind's roots in metres, for a tree of size 1 that is not turned: each piece of one, from a point to the next, how high over its foot and how thick at each end. */
export function rooting(kind: Kind): { from: Vector3; to: Vector3; thick: [number, number] }[] {
	return grow(kind)
		.filter((l) => l.depth === -2)
		.flatMap((l) => {
			const last = l.points.length - 1;
			return l.points.slice(1).map((to, i) => ({ from: l.points[i].clone().multiplyScalar(PIXEL), to: to.clone().multiplyScalar(PIXEL), thick: [i, i + 1].map((k) => widthAt(l, k / last) * STOUT * PIXEL) as [number, number] }));
		});
}

/** Where something `wide` metres from its middle is held between a kind's trunk and its lowest bough, and the way out from between them, for a tree of size 1 that is not turned, and which bough that is; null if none leaves it. */
export function forked(kind: Kind, wide: number): { at: Vector3; out: Vector3; bough: number } | null {
	const limbs = grow(kind);
	const trunk = limbs[0];
	const boughs = limbs.filter((l) => l.depth === 0).sort((a, b) => a.points[0].y - b.points[0].y);
	const on = ({ points }: Limb, t: number) => {
		const k = Math.min(points.length - 2, Math.floor(t * (points.length - 1)));
		return points[k].clone().lerp(points[k + 1], t * (points.length - 1) - k);
	};
	const high = trunk.points[trunk.points.length - 1].y;
	for (const bough of boughs)
		for (let t = 0; t < 0.7; t += 0.02) {
			const at = on(bough, t);
			if (at.y >= high) break;
			const up = at.y / high;
			const by = at.clone().sub(on(trunk, up)).setY(0);
			const far = by.length();
			const [near, end] = [widthAt(trunk, up) * STOUT, far - widthAt(bough, t) * STOUT];
			if ((end - near) * PIXEL < wide * 1.7) continue;
			by.divideScalar(far);
			const middle = on(trunk, up).addScaledVector(by, (near + end) / 2);
			// On a bough that goes out level it lies on that, and in one that goes up it is wedged.
			for (let k = 0; k < 1; k += 0.02) {
				const under = on(bough, k);
				if (Math.hypot(under.x - middle.x, under.z - middle.z) * PIXEL < wide * 0.5) middle.y = Math.max(middle.y, under.y + widthAt(bough, k) * STOUT * 0.9);
			}
			return { at: middle.multiplyScalar(PIXEL), out: new Vector3(-by.z, 0, by.x), bough: bough.bough ?? 0 };
		}
	return null;
}

/** How wide a kind's trunk is at its foot, from its middle, in metres. */
export const bole = (kind: Kind): number => grow(kind)[0].foot * STOUT * PIXEL;
