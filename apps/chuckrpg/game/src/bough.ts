import { BufferAttribute, BufferGeometry, Matrix4, Quaternion, Vector3 } from 'three';
import { DETAILS, PIXEL, STOUT, WOOD, grow, widthAt, type Kind } from './tree';

/** A bough that can be cut off a kind of tree: which it is, from 1, and its first straight piece out of the trunk, in metres for a tree of size 1 that is not turned. */
export interface Bough {
	n: number;
	from: Vector3;
	to: Vector3;
	/** How wide it is from its middle at either end of that piece, and how far along that it is cut, 0 to 1. */
	thick: [number, number];
	cut: number;
}
/** How far out of the trunk's bark one is cut, in metres. */
const COLLAR = 0.16;
/** How wide the cut opens along the bough to each side, in metres. */
const OPENS = 0.075;
/** How many strokes one takes, and how many bundles of branches it gives, by how thick it is. */
const STROKES = { least: 2, most: 4, each: 11 };
const BUNDLES = { least: 1, most: 4, each: 11 };

/** The boughs that come out of the side of a trunk, the lowest first. */
export function boughs(kind: Kind): Bough[] {
	if (kind.build === 'bush' || kind.build === 'pine') return [];
	const limbs = grow(kind);
	const [trunk] = limbs;
	return limbs
		.filter((l) => l.depth === 0 && l.bough)
		.map((l) => {
			const [start, bend, next] = l.points;
			const from = start.clone().setY(bend.y);
			const drawn = l.points.length - 2;
			const thick = [0, 1].map((i) => widthAt(l, i / drawn) * STOUT * PIXEL) as [number, number];
			const long = Math.hypot(next.x - from.x, next.z - from.z);
			const wide = widthAt(trunk, Math.min(1, from.y / trunk.points[trunk.points.length - 1].y)) * STOUT;
			return { n: l.bough!, from: from.multiplyScalar(PIXEL), to: next.clone().multiplyScalar(PIXEL), thick, cut: Math.max(0.3, Math.min(0.8, (wide * PIXEL + COLLAR) / (long * PIXEL))) };
		});
}
const between = (least: number, most: number, v: number) => Math.max(least, Math.min(most, Math.round(v)));
const wideAt = ({ thick, cut }: Bough) => thick[0] + (thick[1] - thick[0]) * cut;
/** How wide one is from its middle where it is cut, in metres, on a tree so large. */
export const girth = (b: Bough, size: number): number => wideAt(b) * size;
export const chops = (r: number): number => between(STROKES.least, STROKES.most, r * STROKES.each);
export const bundles = (r: number, flaws: number): number => Math.max(1, between(BUNDLES.least, BUNDLES.most, r * BUNDLES.each) - flaws);

/** How far one is cut through, 0 to 1, and from which side, as its own tree stands. */
export interface Hack {
	n: number;
	deep: number;
	from: Vector3;
}

const NAMES = [['position', 3], ['normal', 3], ['uv', 2], ['aGrain', 3]] as const;
type Corner = number[];

/** Cuts into the boughs of a tree drawn in wood and then leaves: what stands of it, and each bough that is cut through. `on` says which bough each corner is on. A `trunk` is drawn anew, without what is below it. */
export function pruned(g: BufferGeometry, on: Uint8Array, all: readonly Bough[], hacks: readonly Hack[], trunk?: Trunk): { tree: BufferGeometry; off: Map<number, BufferGeometry> } {
	const index = g.index!.array;
	const from = NAMES.map(([name]) => g.getAttribute(name).array);
	const sides = DETAILS[0].sides[1];
	const wood = g.groups.find((p) => p.materialIndex === 0)?.count ?? index.length;
	const tree = new Drawn(from, index.length, true);
	const off = new Map(hacks.filter((h) => h.deep >= 1).map((h) => [h.n, new Drawn(from, index.length, false)]));
	const rings = new Map(hacks.map((h) => [h.n, on.indexOf(h.n)]));
	const around = DETAILS[0].sides[0] + 1;
	const bole = trunk ? trunk.line.length * around : 0;
	// A pine's fronds grow right out of its trunk, each of so many corners, the second of them on it.
	const lie = from[2];
	let needles = trunk && !all.length ? on.length : 0;
	while (needles && lie[(needles - 1) * 2] >= 0) needles--;
	const frond = (DETAILS[0].twigs[1] + 1) * 3;
	const foot = (k: number) => from[0][(needles + Math.floor((k - needles) / frond) * frond + 1) * 3 + 1];
	const close = () => {
		for (const d of [tree, ...off.values()]) d.leaves = d.faces;
	};
	for (let i = 0; i < index.length; i += 3) {
		const [a, b, c] = [index[i], index[i + 1], index[i + 2]];
		const n = on[a];
		const bough = off.get(n);
		if (Math.max(a, b, c) < bole || (needles && i >= wood && foot(a) < trunk!.low)) {
			if (i + 3 === wood) close();
			continue;
		}
		// The first piece of one that is cut is drawn anew below.
		if (i < wood && rings.has(n) && Math.max(a, b, c) < rings.get(n)! + (sides + 1) * 2) {
			if (i + 3 === wood) close();
			continue;
		}
		if (bough) bough.face(bough.corner(a), bough.corner(b), bough.corner(c));
		else tree.face(a, b, c);
		if (i + 3 === wood) close();
	}
	const rowed = (first: number, count: number) => Array.from({ length: count }, (_, k) => from.flatMap((a, e) => Array.from({ length: NAMES[e][1] }, (_, c) => a[(first + k) * NAMES[e][1] + c])));
	if (trunk) sawn(trunk, (n) => rowed(n * around, around), tree);
	for (const h of hacks) {
		const b = all.find((o) => o.n === h.n);
		const first = rings.get(h.n)!;
		if (!b || first < 0) continue;
		const row = (r: number) => rowed(first + r * (sides + 1), sides + 1);
		cleft(b, h, row(0), row(1), tree, off.get(h.n) ?? tree);
	}
	return { tree: tree.build(), off: new Map([...off].map(([n, d]) => [n, d.build()])) };
}

/** A shape as it is put together, of the corners of another and some of its own; its wood comes before its leaves. */
class Drawn {
	private readonly index: Uint32Array;
	faces = 0;
	/** Where its leaves begin among its faces' corners. */
	leaves = Infinity;
	private readonly had: Int32Array;
	private readonly kept: number[] = [];
	private readonly own: Corner[] = [];
	private readonly wood: number[] = [];
	private readonly count: number;

	/** One that is `whole` has all the corners of the other, whether a face is on them or not. */
	constructor(
		private readonly from: ArrayLike<number>[],
		most: number,
		private readonly whole: boolean,
	) {
		this.count = from[0].length / 3;
		this.index = new Uint32Array(most);
		this.had = new Int32Array(whole ? 0 : this.count).fill(-1);
	}
	/** Which of its corners one of the other's is. */
	corner(k: number): number {
		if (this.had[k] < 0) this.had[k] = this.kept.push(k) - 1;
		return this.had[k];
	}
	/** A corner of its own, for `bark`. */
	add(c: Corner): number {
		return this.own.push(c) - 1;
	}
	face(a: number, b: number, c: number): void {
		this.index[this.faces++] = a;
		this.index[this.faces++] = b;
		this.index[this.faces++] = c;
	}
	/** A face of its own corners. */
	bark(three: number[]): void {
		this.wood.push(...three);
	}
	build(): BufferGeometry {
		const { whole, kept, own, from, wood, index, faces } = this;
		const g = new BufferGeometry();
		const had = whole ? this.count : kept.length;
		let first = 0;
		NAMES.forEach(([name, size], e) => {
			const all = new Float32Array((had + own.length) * size);
			if (whole) all.set(from[e]);
			else for (let k = 0; k < had; k++) for (let c = 0; c < size; c++) all[k * size + c] = from[e][kept[k] * size + c];
			own.forEach((q, k) => {
				for (let c = 0; c < size; c++) all[(had + k) * size + c] = q[first + c];
			});
			first += size;
			g.setAttribute(name, new BufferAttribute(all, size));
		});
		const bark = Math.min(this.leaves, faces);
		const order = new Uint32Array(faces + wood.length);
		order.set(index.subarray(0, bark));
		wood.forEach((k, i) => (order[bark + i] = had + k));
		order.set(index.subarray(bark, faces), bark + wood.length);
		g.setIndex(new BufferAttribute(order, 1));
		g.addGroup(0, bark + wood.length, 0);
		if (faces > bark) g.addGroup(bark + wood.length, faces - bark, 1);
		return g;
	}
}

/** The same shape without some of its boughs, and nothing in their place. */
export function without(g: BufferGeometry, on: Uint8Array, ns: ReadonlySet<number>): BufferGeometry {
	const index = g.index!.array;
	const kept = new Uint32Array(index.length);
	let n = 0;
	for (let i = 0; i < index.length; i += 3) if (!ns.has(on[index[i]])) for (let c = 0; c < 3; c++) kept[n++] = index[i + c];
	const less = new BufferGeometry();
	for (const [name] of NAMES) less.setAttribute(name, g.getAttribute(name).clone());
	less.setIndex(new BufferAttribute(kept.slice(0, n), 1));
	return less;
}

/** The corners round some wood at one place along it, and which of them the axe has been at. */
type Ring = { c: Corner; bare: boolean }[];
const mixed = (near: Corner[], far: Corner[], t: number): Corner[] => near.map((a, k) => a.map((v, e) => v + (far[k][e] - v) * t));
/** Brings in what is further out than `most` to one side of the middle. */
const hewn = (round: Corner[], middle: Vector3, across: Vector3, most: number): Ring =>
	round.map((c) => {
		const over = new Vector3(c[0], c[1], c[2]).sub(middle).dot(across) - most;
		return over > 0 ? { c: [c[0] - across.x * over, c[1] - across.y * over, c[2] - across.z * over, ...c.slice(3)], bare: true } : { c, bare: false };
	});
function tubed(into: Drawn, a: Ring, b: Ring, heart: Vector3): void {
	for (let k = 0; k + 1 < a.length; k++) {
		const four = [a[k], a[k + 1], b[k], b[k + 1]];
		const cut = four.some((q) => q.bare);
		const at = four.map(({ c }) => into.add(cut ? bared(c, heart, null) : c));
		into.bark([at[0], at[1], at[2]]);
		into.bark([at[1], at[3], at[2]]);
	}
}
const centre = (rim: Ring) => rim.slice(1).reduce((sum, { c }) => sum.add(new Vector3(c[0], c[1], c[2])), new Vector3()).divideScalar(rim.length - 1);
/** Closes some wood with an end of bare wood that faces `out`. */
function ended(into: Drawn, rim: Ring, out: Vector3, turns: boolean): void {
	const middle = centre(rim);
	const heart = into.add(bared([middle.x, middle.y, middle.z, ...rim[0].c.slice(3)], middle, out));
	const at = rim.map(({ c }) => into.add(bared(c, middle, out)));
	for (let k = 0; k + 1 < at.length; k++) into.bark(turns ? [at[k + 1], at[k], heart] : [at[k], at[k + 1], heart]);
}

/** A trunk that lies and is cut up from its foot: from how high it is left, as it stood, and how deep it is cut into where. */
export interface Trunk {
	/** Its middle line, as `spine` has it. */
	line: readonly Spine[];
	low: number;
	cut: { h: number; deep: number; from: Vector3 } | null;
}
/** A place along the middle of a trunk, and how wide it is from there, in metres for a tree of size 1 that is not turned. */
export interface Spine {
	at: Vector3;
	r: number;
}
export function spine(kind: Kind): Spine[] {
	const [trunk] = grow(kind);
	return trunk.points.map((p, i) => ({ at: p.clone().multiplyScalar(PIXEL), r: widthAt(trunk, i / (trunk.points.length - 1)) * STOUT * PIXEL }));
}
/** Where the middle of a trunk is at a height, and how wide it is there. */
export function middling(line: readonly Spine[], h: number): Spine {
	let i = 0;
	while (i < line.length - 2 && line[i + 1].at.y < h) i++;
	const [a, b] = [line[i], line[i + 1]];
	const t = Math.max(0, Math.min(1, (h - a.at.y) / (b.at.y - a.at.y)));
	return { at: a.at.clone().lerp(b.at, t), r: a.r + (b.r - a.r) * t };
}

/** Draws what is left of a trunk, whose rows of corners `row` gives. */
function sawn({ line, low, cut }: Trunk, row: (n: number) => Corner[], into: Drawn): void {
	const at = (h: number, side: Vector3 | null, deep: number): Ring => {
		let i = 0;
		while (i < line.length - 2 && line[i + 1].at.y < h) i++;
		const t = Math.max(0, Math.min(1, (h - line[i].at.y) / (line[i + 1].at.y - line[i].at.y)));
		const { at: middle, r } = middling(line, h);
		return hewn(mixed(row(i), row(i + 1), t), middle, side ?? new Vector3(1, 0, 0), side ? r - 2 * r * deep : Infinity);
	};
	const heights: { h: number; deep: number }[] = [{ h: low, deep: 0 }, ...line.filter(({ at: { y } }) => y > low + 0.02).map(({ at: { y } }) => ({ h: y, deep: 0 }))];
	if (cut) {
		for (let k = heights.length - 1; k > 0; k--) if (k < heights.length - 1 && Math.abs(heights[k].h - cut.h) < OPENS * 1.2) heights.splice(k, 1);
		heights.push({ h: cut.h - OPENS, deep: 0 }, { h: cut.h, deep: cut.deep }, { h: cut.h + OPENS, deep: 0 });
	}
	const side = cut?.from.clone().setY(0).normalize() ?? null;
	const rings = heights.filter(({ h }) => h >= low).sort((a, b) => a.h - b.h).map(({ h, deep }) => at(h, deep ? side : null, deep));
	const heart = middling(line, cut?.h ?? low).at;
	for (let k = 0; k + 1 < rings.length; k++) tubed(into, rings[k], rings[k + 1], heart);
	ended(into, rings[0], new Vector3(0, -1, 0), true);
}

/** Draws the first piece of a bough as it is cut into: the stub on the tree and the rest on the bough, with an end of bare wood each once it is through. */
function cleft({ from, to, thick, cut }: Bough, { deep, from: side }: Hack, near: Corner[], far: Corner[], stub: Drawn, rest: Drawn): void {
	const long = from.distanceTo(to);
	const way = to.clone().sub(from).normalize();
	const across = side.clone().addScaledVector(way, -side.dot(way)).normalize();
	const through = deep >= 1;
	const half = Math.min(OPENS / long, cut * 0.5, (1 - cut) * 0.5);
	/** The corners round it so far along, those on the struck side brought in by what is cut away there. */
	const ring = (t: number, open: number): Ring => {
		const middle = from.clone().lerp(to, t);
		const r = thick[0] + (thick[1] - thick[0]) * t;
		const most = r - 2 * r * Math.min(1, deep) * open;
		return hewn(mixed(near, far, t), middle, across, open ? most : Infinity);
	};
	const heartwood = from.clone().lerp(to, cut);
	const tube = (into: Drawn, a: Ring, b: Ring) => tubed(into, a, b, heartwood);
	if (through) {
		const whole = ring(cut, 0);
		tube(stub, ring(0, 0), whole);
		tube(rest, whole, ring(1, 0));
		ended(stub, whole, way, false);
		ended(rest, whole, way.clone().negate(), true);
		return;
	}
	const [low, heart, high] = [ring(cut - half, 0), ring(cut, 1), ring(cut + half, 0)];
	tube(stub, ring(0, 0), low);
	tube(stub, low, heart);
	tube(rest, heart, high);
	tube(rest, high, ring(1, 0));
}

/** A corner of bare wood: its rings go by how far it is from the middle. */
function bared(c: Corner, middle: Vector3, normal: Vector3 | null): Corner {
	const n = normal ? [normal.x, normal.y, normal.z] : c.slice(3, 6);
	return [c[0], c[1], c[2], ...n, WOOD + Math.hypot(c[0] - middle.x, c[1] - middle.y, c[2] - middle.z), 0, c[8], 2, 0];
}

/** Where a look from `eye` along `look` comes nearest the piece of a bough between two places: how far off that is, how far along, 0 to 1, and how wide of its middle; null if that is behind. */
export function meets(eye: Vector3, look: Vector3, from: Vector3, to: Vector3): { far: number; along: number; off: number } | null {
	const [way, by] = [to.clone().sub(from), from.clone().sub(eye)];
	const [a, b, c, d] = [way.dot(way), way.dot(look), way.dot(by), look.dot(by)];
	const flat = a - b * b;
	const along = Math.max(0, Math.min(1, flat < 1e-6 ? 0 : (b * d - c) / flat));
	const at = from.clone().addScaledVector(way, along).sub(eye);
	const far = at.dot(look);
	return far <= 0 ? null : { far, along, off: at.addScaledVector(look, -far).length() };
}

const FALL = 9.8;
/** How much it springs back off the ground, how much of its slide the ground takes, and how soon at the latest it lies still, in seconds. */
const SPRINGS = 0.18;
const DRAGS = 0.35;
const LATEST = 6;

/** Something long that falls as one piece and comes to lie on whichever of its points hold it up. */
export class Fall {
	readonly at: Vector3;
	readonly turn = new Quaternion();
	readonly speed = new Vector3();
	readonly spin = new Vector3();
	lies = false;
	private readonly middle: Vector3;
	private readonly arms: Vector3[];
	private readonly round: number;
	private t = 0;
	private still = 0;

	/** `points` are where it is as it is let go. */
	constructor(points: readonly Vector3[]) {
		this.middle = points.reduce((sum, p) => sum.add(p), new Vector3()).divideScalar(points.length);
		this.at = this.middle.clone();
		this.arms = points.map((p) => p.clone().sub(this.middle));
		this.round = Math.max(0.01, this.arms.reduce((sum, a) => sum + a.lengthSq(), 0) / points.length);
	}

	/** What brings all of it from where it was let go to where it is now. */
	matrix(): Matrix4 {
		return new Matrix4().makeRotationFromQuaternion(this.turn).setPosition(this.at).multiply(new Matrix4().makeTranslation(this.middle.clone().negate()));
	}

	/** Moves it on. Returns how hard it struck the ground, in metres a second. */
	update(dt: number, ground: (at: Vector3) => number): number {
		if (this.lies) return 0;
		let hit = 0;
		// A long frame would have it go through the ground.
		const steps = Math.max(1, Math.ceil(dt / 0.012));
		for (let i = 0; i < steps && !this.lies; i++) hit = Math.max(hit, this.step(dt / steps, ground));
		return hit;
	}

	private step(dt: number, ground: (at: Vector3) => number): number {
		const { at, turn, speed, spin } = this;
		this.t += dt;
		speed.y -= FALL * dt;
		at.addScaledVector(speed, dt);
		const fast = spin.length();
		if (fast > 1e-4) turn.premultiply(new Quaternion().setFromAxisAngle(spin.clone().divideScalar(fast), fast * dt)).normalize();
		let [deepest, hit] = [0, 0];
		const up = new Vector3(0, 1, 0);
		for (const a of this.arms) {
			const arm = a.clone().applyQuaternion(turn);
			const deep = ground(arm.clone().add(at)) - at.y - arm.y;
			if (deep <= 0) continue;
			deepest = Math.max(deepest, deep);
			const goes = spin.clone().cross(arm).add(speed);
			if (goes.y >= 0) continue;
			hit = Math.max(hit, -goes.y);
			const lever = arm.clone().cross(up);
			const push = (-(1 + (goes.y < -0.8 ? SPRINGS : 0)) * goes.y) / (1 + lever.lengthSq() / this.round);
			speed.y += push;
			spin.addScaledVector(lever, push / this.round);
			const drag = goes.clone().setY(0).multiplyScalar(-DRAGS / (1 + arm.lengthSq() / this.round));
			speed.add(drag);
			spin.addScaledVector(arm.cross(drag), 1 / this.round);
		}
		if (deepest) {
			at.y += Math.min(deepest, 0.5 * deepest + 0.002);
			spin.multiplyScalar(Math.exp(-3 * dt));
		}
		this.still = deepest && speed.length() + spin.length() < 0.35 ? this.still + dt : 0;
		this.lies = this.still > 0.25 || this.t > LATEST;
		return hit;
	}
}
