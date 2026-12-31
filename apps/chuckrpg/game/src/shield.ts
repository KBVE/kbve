import { Matrix4, Vector3, type BufferGeometry } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { lathe } from './lathe';
import { Builder, Tile } from './room';

type Flat = [x: number, y: number];
type TileId = (typeof Tile)[keyof typeof Tile];

/** What a shield is made from, in metres. It faces +z, so whoever bears it on their left arm has their right hand toward -x. */
interface Made {
	/** Its outline, the same way round as a clock run backward, seen from the front. */
	outline: Flat[];
	/** How far it bends back toward its bearer at a metre from its middle. */
	bow: number;
	/** What its face is one sheet of, if it is not boards. */
	plated?: TileId;
	/** What its face is tinted, if it is not bare: red, green and blue, as many times the page's. */
	paint?: [number, number, number];
	rim: TileId;
	/** The iron knob in its middle: how wide, or none. */
	boss: number;
	/** How high each iron band across it lies, and whether one runs down it. */
	bands: number[];
	spine?: boolean;
	/** Where the hand holds it, and how far along the forearm a strap goes round that, or none if it is held in the middle. */
	hand: Flat;
	strap?: number;
	/** How far toward the elbow a torch stands. */
	torch: number;
}

const round = (r: number, sides = 20): Flat[] => Array.from({ length: sides }, (_, i) => [Math.cos((i / sides) * Math.PI * 2) * r, Math.sin((i / sides) * Math.PI * 2) * r]);
/** One with both its sides alike, from the half of it on the +x side, top to bottom. */
const even = (half: Flat[]): Flat[] => [...half.filter(([x]) => x > 0).map(([x, y]): Flat => [-x, y]), ...half.slice().reverse()];

export const SHIELDS = {
	buckler: { outline: round(0.155, 16), bow: 0.5, rim: Tile.book, boss: 0.052, bands: [], hand: [0, 0], torch: 0.07 },
	'round-shield': { outline: round(0.25), bow: 0.3, rim: Tile.book, boss: 0.066, bands: [], hand: [0, 0.03], torch: 0.1 },
	'wooden-shield': { outline: even([[0.07, 0.235], [0.14, 0.232], [0.205, 0.225], [0.21, 0.13], [0.207, 0.03], [0.185, -0.07], [0.14, -0.165], [0.075, -0.24], [0, -0.29]]), bow: 0.7, paint: [0.75, 0.29, 0.22], rim: Tile.steel, boss: 0, bands: [0.1], spine: true, hand: [-0.1, 0.06], strap: 0.12, torch: 0.085 },
	'iron-shield': { outline: round(0.275), bow: 0.35, rim: Tile.steel, boss: 0.08, bands: [0.13, -0.13], hand: [-0.1, 0.06], strap: 0.125, torch: 0.1 },
	'kite-shield': { outline: even([[0, 0.29], [0.07, 0.282], [0.135, 0.255], [0.18, 0.2], [0.195, 0.12], [0.185, 0.02], [0.155, -0.1], [0.105, -0.235], [0.05, -0.35], [0, -0.42]]), bow: 0.9, plated: Tile.steel, rim: Tile.steel, boss: 0.05, bands: [0.06], spine: true, hand: [-0.09, 0.09], strap: 0.11, torch: 0.085 },
	'gold-plated-shield': { outline: round(0.24, 24), bow: 0.4, plated: Tile.steel, paint: [2.4, 1.5, 0.46], rim: Tile.steel, boss: 0.075, bands: [], hand: [-0.09, 0.04], strap: 0.115, torch: 0.09 },
} satisfies Record<string, Made>;
export type ShieldRef = keyof typeof SHIELDS;
export const made = (ref: ShieldRef): Made => SHIELDS[ref];
export const isShield = (ref: string | undefined): ref is ShieldRef => ref !== undefined && Object.hasOwn(SHIELDS, ref);

const THICK = 0.014;
const RIM = 0.02;
/** A board's width, and how many lie side by side on the page. */
const BOARD = 0.072;
const BOARDS = 16;
const SPAN = 4.8;
/** How far behind it the handle is, and the middle of a forearm in the strap. */
const STANDS = 0.075;
/** How far its flame is over its upper edge, and where the iron takes hold of it under that, for one as large as it is carried. */
const CLEARS = 0.09;
const HOOPS = [-0.155, -0.36];
const STEM = 0.026;

/** Its wood and iron are as a torch's, but far from any flame. */
export const CLEAN = { flame: 3, size: 1 };

const X = new Vector3(1, 0, 0);
const Y = new Vector3(0, 1, 0);
const Z = new Vector3(0, 0, 1);

/** What of a rounded-out outline lies between two uprights. */
function between(of: Flat[], low: number, high: number): Flat[] {
	const cut = (points: Flat[], inside: (x: number) => boolean, at: number) =>
		points.flatMap((p, i): Flat[] => {
			const q = points[(i + 1) % points.length];
			const [a, b] = [inside(p[0]), inside(q[0])];
			const on: Flat = [at, p[1] + ((q[1] - p[1]) * (at - p[0])) / (q[0] - p[0] || 1)];
			return a ? (b ? [p] : [p, on]) : b ? [on] : [];
		});
	// A corner right at a cut would be there twice.
	return cut(cut(of, (x) => x >= low, low), (x) => x <= high, high).filter(([x, y], i, all) => Math.hypot(x - all[(i + 1) % all.length][0], y - all[(i + 1) % all.length][1]) > 1e-5);
}

/** Where the handle is, in a shield's own space. */
export function grip(ref: ShieldRef): Vector3 {
	const { hand, bow } = made(ref);
	return new Vector3(...hand, -THICK - STANDS - bow * hand[0] ** 2);
}

/** Where the flame of a torch that stands in it is. */
export function socket(ref: ShieldRef): Vector3 {
	const { outline, torch, bow } = made(ref);
	const top = Math.max(...outline.map(([, y]) => y));
	return new Vector3(torch, top + CLEARS, -bow * torch ** 2 - THICK - STEM - 0.004);
}

/** A shield with its handle, strap and iron for a torch. What is of its second group is painted, if any of it is. */
export function shield(ref: ShieldRef): BufferGeometry {
	const { outline, bow, plated, paint, rim, boss, bands, spine, hand, strap } = made(ref);
	const [plain, face] = [new Builder(), new Builder()];
	const sinks = (x: number) => -bow * x * x;
	const at = (x: number, y: number, z: number) => new Vector3(x, y, sinks(x) + z);
	const wide = Math.max(...outline.map(([x]) => x));
	const inside = (x: number) => between(outline, x - 1e-4, x + 1e-4).map(([, y]) => y);
	type Lie = [origin: Vector3, along: Vector3, rise: Vector3];
	const whole: Lie = [new Vector3(-0.6, -0.8, 0), X.clone().multiplyScalar(SPAN), Y.clone().multiplyScalar(SPAN)];
	const flat = (b: Builder, points: Vector3[], out: Vector3, tile: TileId) => b.face(points, out, ...whole, tile);

	const count = Math.ceil((wide * 2) / BOARD);
	for (let i = 0; i < count; i++) {
		const [low, high] = [i, i + 1].map((k) => -wide + (k * wide * 2) / count);
		const board = between(outline, low, high);
		if (board.length < 3) continue;
		const along = new Vector3((high - low) * BOARDS, 0, 0);
		const n = (i * 5 + 3) % BOARDS;
		const from = new Vector3(low, -0.7 - (i % 3) * 0.3, 0).addScaledVector(along, -n / BOARDS);
		const up = new Vector3(0, SPAN, 0);
		for (const [b, z, out] of [[face, 0, Z], [plain, -THICK, Z.clone().negate()]] as const) {
			const points = board.map(([x, y]) => at(x, y, z));
			if (plated !== undefined && z === 0) flat(b, points, out, plated);
			else b.face(points, out, from, along, up, Tile.wood);
		}
	}

	const edge = outline.flatMap((p, i): Flat[] => {
		const q = outline[(i + 1) % outline.length];
		const steps = Math.max(1, Math.round(Math.hypot(q[0] - p[0], q[1] - p[1]) / 0.1));
		return Array.from({ length: steps }, (_, k) => [p[0] + ((q[0] - p[0]) * k) / steps, p[1] + ((q[1] - p[1]) * k) / steps]);
	});
	const middle = (Math.max(...outline.map(([, y]) => y)) + Math.min(...outline.map(([, y]) => y))) / 2;
	const within = ([x, y]: Flat, much: number): Flat => {
		const far = Math.hypot(x, y - middle);
		return [x * (1 - much / far), middle + (y - middle) * (1 - much / far)];
	};
	const metal = paint && plated !== undefined ? face : plain;
	edge.forEach((p, i) => {
		const q = edge[(i + 1) % edge.length];
		const [a, b] = [within(p, RIM), within(q, RIM)];
		const out = new Vector3(p[0] + q[0], p[1] + q[1] - middle * 2, 0);
		const [front, back] = [0.005, -THICK - 0.005];
		flat(metal, [at(...p, front), at(...q, front), at(...b, front), at(...a, front)], Z, rim);
		flat(plain, [at(...p, back), at(...q, back), at(...b, back), at(...a, back)], Z.clone().negate(), rim);
		// Looked at from the side, the page is drawn along it.
		const run = new Vector3(q[0] - p[0], q[1] - p[1], 0).setLength(SPAN);
		metal.face([at(...p, front), at(...q, front), at(...q, back), at(...p, back)], out, at(...p, 0).addScaledVector(run, -((i * 0.07) % 0.8)), run, new Vector3(0, 0, SPAN), rim);
	});

	/** A band laid over it from `x0` to `x1`, standing `z` off what is under it. */
	const band = (b: Builder, x0: number, x1: number, y: number, high: number, side: number, z: number, tile: TileId) => {
		const steps = Math.max(2, Math.round((x1 - x0) / 0.09));
		const off = side > 0 ? z : -THICK - z;
		for (let i = 0; i < steps; i++) {
			const [l, r] = [i, i + 1].map((k) => x0 + ((x1 - x0) * k) / steps);
			const [lo, hi] = [y - high / 2, y + high / 2];
			const grain: Lie = tile === Tile.steel ? whole : [new Vector3(x0, lo - high * 2, 0), new Vector3(0, high * 10, 0), new Vector3(SPAN, 0, 0)];
			b.face([at(l, lo, off), at(r, lo, off), at(r, hi, off), at(l, hi, off)], new Vector3(0, 0, side), ...grain, tile);
			for (const [v, out] of [[lo, -1], [hi, 1]]) b.face([at(l, v, off), at(r, v, off), at(r, v, off - side * z), at(l, v, off - side * z)], new Vector3(0, out, 0), ...grain, tile);
		}
	};
	const reach = (y: number) => Math.max(...edge.filter(([, v]) => Math.abs(v - y) < 0.06).map(([x]) => x), 0.05) - 0.012;
	for (const y of bands) band(plain, -reach(y), reach(y), y, 0.034, 1, 0.004, Tile.steel);
	if (spine) {
		const [low, high] = [Math.min(...inside(0)), Math.max(...inside(0))];
		plain.box(0, low + 0.01, 0.001, 0.034, high - low - 0.02, 0.008, Tile.steel);
	}
	// What holds the boards together behind.
	const [top, foot] = [Math.max(...outline.map(([, y]) => y)), Math.min(...outline.map(([, y]) => y))];
	for (const y of [middle + (top - middle) * 0.58, middle + (foot - middle) * 0.55]) band(plain, -reach(y), reach(y), y, 0.036, -1, 0.009, Tile.timber);

	/** Turned things: each is built upright, and then laid to look along `way` from `to`. */
	const shapes: [BufferGeometry, boolean][] = [];
	const turned = (points: number[][], sides: number, tile: TileId, to: Vector3, way: 'front' | 'up', painted = false) => {
		const g = lathe(new Builder(), { outline: points, round: sides, tile }).build();
		const m = way === 'front' ? new Matrix4().makeRotationX(Math.PI / 2) : new Matrix4();
		for (const name of ['position', 'normal', 'aAlong', 'aRise']) g.getAttribute(name).applyMatrix4(m);
		shapes.push([g.translate(to.x, to.y, to.z), painted]);
	};
	if (boss) turned([[boss + 0.018, -0.004], [boss + 0.018, 0.004], [boss, 0.007], [boss * 0.88, 0.028], [boss * 0.5, 0.046], [0, 0.052]], 10, plated ?? Tile.steel, at(0, 0, 0), 'front', metal === face);
	const stud = (x: number, y: number, z: number) => turned([[0.0085, 0], [0.006, 0.005], [0, 0.007]], 4, plated ?? Tile.steel, at(x, y, z), 'front', metal === face);
	const ring = edge.length;
	for (let i = 0; i < 8; i++) stud(...within(edge[Math.round((i * ring) / 8) % ring], RIM / 2), 0.004);
	if (boss) for (let i = 0; i < 4; i++) stud(Math.cos((i + 0.5) * Math.PI * 0.5) * (boss + 0.01), Math.sin((i + 0.5) * Math.PI * 0.5) * (boss + 0.01), 0.003);

	const held = grip(ref);
	turned([[0, -0.066], [0.013, -0.066], [0.0155, -0.03], [0.0165, 0], [0.0155, 0.03], [0.013, 0.066], [0, 0.066]], 7, Tile.timber, held, 'up');
	const behind = sinks(hand[0]) - THICK;
	for (const y of [-0.062, 0.062]) plain.box(held.x, held.y + y - 0.007, (held.z - 0.014 + behind) / 2, 0.024, 0.014, behind - held.z + 0.014, Tile.steel);
	if (strap) {
		const x = hand[0] + strap;
		const from = sinks(x) - THICK;
		const arc = Array.from({ length: 8 }, (_, i) => {
			const a = ((i / 7) * 2 - 1) * 1.75;
			return new Vector3(x, held.y + Math.sin(a) * 0.054, i % 7 ? held.z - Math.cos(a) * 0.05 + 0.006 : from);
		});
		const [l, r] = [-0.024, 0.024].map((d) => X.clone().multiplyScalar(d));
		for (let i = 0; i + 1 < arc.length; i++) {
			const [a, b] = [arc[i], arc[i + 1]];
			const out = a.clone().add(b).multiplyScalar(0.5).sub(new Vector3(x, held.y, held.z + 0.01));
			for (const side of [1, -1]) plain.face([a.clone().add(l), a.clone().add(r), b.clone().add(r), b.clone().add(l)], out.clone().multiplyScalar(side), a.clone().add(l).addScaledVector(b.clone().sub(a).setLength(0.1), -1), b.clone().sub(a).setLength(0.5), new Vector3(SPAN, 0, 0), Tile.book);
		}
		// Padded where the arm lies.
		band(plain, x - 0.07, x + 0.05, held.y, 0.075, -1, 0.012, Tile.book);
	}

	const flame = socket(ref);
	const wall = sinks(flame.x) - THICK;
	for (const y of HOOPS) {
		turned([[STEM - 0.004, 0], [STEM, 0], [STEM, 0.02], [STEM - 0.004, 0.02], [STEM - 0.004, 0]], 8, Tile.steel, new Vector3(flame.x, flame.y + y - 0.01, flame.z), 'up');
		plain.box(flame.x, flame.y + y - 0.02, wall - 0.003, 0.07, 0.04, 0.008, Tile.steel);
	}
	plain.box(flame.x, flame.y + HOOPS[1] - 0.026, flame.z, 0.04, 0.008, 0.04, Tile.steel);

	const join = (all: BufferGeometry[]) => mergeGeometries(all)!;
	const [bare, painted] = [plain, face].map((b, i) => join([b.build(), ...shapes.filter(([, p]) => p === !!i).map(([g]) => g)]));
	return !paint ? join([bare, painted]) : mergeGeometries([bare, painted], true)!;
}
