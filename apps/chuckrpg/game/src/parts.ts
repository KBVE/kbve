import { Matrix4, Quaternion, Vector3, type BufferGeometry } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { block } from './books';
import { blown, glass } from './bottle';
import { CELL, dice } from './dungeon';
import { lathe, type Turned } from './lathe';
import { FRAME, canvas, sizes } from './painting';
import { Builder, HIGH, Tile } from './room';
import { BOARDS, BOOKS, bulge, HOOP, HOOPS, RUNS, STAVES, STOOL, STRAPS, TIMBERS, vase } from './joinery';
import { BENCH, BUNK } from './quarters';
import { SETTLE } from './station';
import { LEAF, LINTEL, type PropKind, PROPS, THICK } from './props';
import { DIPPED, HUNG } from './tallow';

const UP = new Vector3(0, 1, 0);
const M = new Matrix4();

/** Something a prop comes apart into: where it was in it, turned about the upright, and half its width, height and depth. */
export interface Part {
	shape: BufferGeometry;
	at: Vector3;
	turn: number;
	half: Vector3;
}

type TileId = (typeof Tile)[keyof typeof Tile];

function slab(w: number, h: number, d: number, tile: TileId) {
	// The grain of a box's front runs across it, so what is tall is made lying down.
	const tall = h > w;
	const [wide, high] = tall ? [h, w] : [w, h];
	const shape = new Builder().box(0, -high / 2, 0, wide, high, d, tile, 1e3).build();
	if (tall) for (const name of ['position', 'normal', 'aAlong', 'aRise']) shape.getAttribute(name).applyMatrix4(M.makeRotationZ(Math.PI / 2));
	return (x: number, y: number, z: number, turn = 0): Part => ({ shape, at: new Vector3(x, y, z), turn, half: new Vector3(w / 2, h / 2, d / 2) });
}

/** A board cut from one plank of the planks' picture, its grain along its length. */
function board(w: number, h: number, d: number, plank: number) {
	const size = new Vector3(w, h, d);
	const axes = [0, 1, 2].sort((a, b) => size.getComponent(b) - size.getComponent(a));
	const unit = (k: number) => new Vector3().setComponent(k, 1);
	const b = new Builder();
	for (let k = 0; k < 3; k++)
		for (const side of [-1, 1]) {
			const [long, wide] = axes.filter((a) => a !== k);
			const [l, o] = [size.getComponent(long) / 2, size.getComponent(wide) / 2];
			const corner = (i: number, j: number) => unit(k).multiplyScalar((side * size.getComponent(k)) / 2).addScaledVector(unit(long), i * l).addScaledVector(unit(wide), j * o);
			// Clear of the dark joints at both its edges.
			const along = unit(wide).multiplyScalar((o * 2 * 16) / 0.8);
			b.face([corner(-1, -1), corner(1, -1), corner(1, 1), corner(-1, 1)], unit(k).multiplyScalar(side), corner(-1, -1).addScaledVector(along, -((plank % 15) + 0.15) / 16), along, unit(long).multiplyScalar(4.8), Tile.wood);
		}
	const shape = b.build();
	return (x: number, y: number, z: number, turn = 0): Part => ({ shape, at: new Vector3(x, y, z), turn, half: size.clone().multiplyScalar(0.5) });
}

/** `part` on each of four sides, `out` from the middle. */
function round(part: ReturnType<typeof slab>, along: number, y: number, out: number): Part[] {
	return [0, 1, 2, 3].map((k) => {
		const [c, s] = [Math.cos((k * Math.PI) / 2), Math.sin((k * Math.PI) / 2)];
		return part(along * c + out * s, y, out * c - along * s, (k * Math.PI) / 2);
	});
}

const thirds = [-1, 0, 1];

function crate(): Part[] {
	const { w, h } = PROPS.crate;
	const [high, post] = [h / 3 - 0.012, board(0.075, h, 0.075, 6)];
	return [
		...thirds.flatMap((i) => round(board(w - 0.1, high, 0.035, i * 3 + 5), 0, h / 2 + (i * h) / 3, w / 2 - 0.035)),
		...thirds.map((i) => board(w - 0.02, 0.035, w / 3 - 0.012, i * 2 + 10)(0, h - 0.02, (i * w) / 3)),
		...round(post, w / 2 - 0.0375, h / 2, w / 2 - 0.0375),
	];
}

/** Pieces of something round, one for each `step` of its sides: one is made, turned to face +z, and the rest are it again. */
function sherds(of: Omit<Turned, 'sides' | 'shard'>, step = 1): Part[] {
	const { round } = of;
	const each = (Math.PI * 2 * step) / round;
	const turn = Math.PI / 2 - each / 2;
	const sides = Array.from({ length: step }, (_, k) => k);
	const shape = new Builder().paste(lathe(new Builder(), { ...of, sides, shard: true }), new Vector3(), -turn).build();
	shape.computeBoundingBox();
	const middle = shape.boundingBox!.getCenter(new Vector3());
	const half = shape.boundingBox!.getSize(new Vector3()).multiplyScalar(0.5);
	shape.translate(-middle.x, -middle.y, -middle.z);
	return Array.from({ length: round / step }, (_, k) => ({ shape, at: middle.clone().applyAxisAngle(UP, k * each), turn: k * each, half }));
}

function barrel(): Part[] {
	const { w, h } = PROPS.barrel;
	const [middle, side] = [slab(w * 0.74, 0.025, w * 0.26, Tile.timber), slab(w * 0.56, 0.025, w * 0.22, Tile.timber)];
	const hoop = (y: number) => sherds({ outline: [[bulge(y) + 0.012, y * h], [bulge(y + HOOP) + 0.012, (y + HOOP) * h]], round: STAVES, tile: Tile.steel }, 3);
	return [...sherds({ outline: [0, 0.5, 1].map((y) => [bulge(y), y * h]), round: STAVES, tile: Tile.wood, staves: true }), ...HOOPS.flatMap(hoop), middle(0, h - 0.05, 0), ...[-1, 1].map((i) => side(0, h - 0.05, i * w * 0.25))];
}

function chest(): Part[] {
	const { w, h } = PROPS.chest;
	const [strap, post, band, lock] = [slab(0.06, 0.014, w, Tile.steel), slab(0.085, h, 0.085, Tile.steel), slab(w - 0.14, 0.05, 0.02, Tile.steel), slab(0.11, 0.14, 0.035, Tile.steel)];
	return [
		...[0, 1].flatMap((i) => round(board(w - 0.06, h / 2 - 0.035, 0.035, i * 4 + 3), 0, h * (0.25 + i * 0.44), w / 2 - 0.02)),
		...[-1, 0, 1].map((i) => board(w - 0.02, 0.045, w / 3 - 0.01, i * 3 + 9)(0, h - 0.03, (i * w) / 3)),
		...[-1, 1].map((x) => strap((x * w) / 5, h - 0.002, 0)),
		...round(post, w / 2 - 0.0375, h / 2, w / 2 - 0.0375),
		...[0.05, h * 0.56].flatMap((y) => round(band, 0, y, w / 2 + 0.004)),
		...round(lock, 0, h * 0.6, w / 2 + 0.012),
	];
}

function leaf(): Part[] {
	const wide = LEAF / 4;
	const [half, strap] = [board(wide - 0.012, LINTEL / 2 - 0.02, THICK * 0.7, 3), slab(RUNS, 0.07, 0.03, Tile.steel)];
	return [...[0, 1, 2, 3].flatMap((i) => [0.25, 0.75].map((y) => half((i + 0.5) * wide, LINTEL * y, 0))), ...STRAPS.map((y) => strap(RUNS / 2, y, THICK / 2))];
}

function wall(): Part[] {
	const [wide, high] = [CELL / 4, HIGH / 6];
	const [whole, less] = [slab(wide * 0.85, high * 0.85, wide * 0.7, Tile.brick), slab(wide * 0.6, high * 0.6, wide * 0.5, Tile.rock)];
	return Array.from({ length: 24 }, (_, i) => ((i * 7) % 3 ? whole : less)(((i % 4) - 1.5) * wide, (Math.floor(i / 4) + 0.5) * high, 0, i * 1.7));
}

const timbers = (of: number[][]) => of.map(([x, y, z, w, h, d]) => slab(w, h, d, Tile.timber)(x, y + h / 2, z));

const stool = () => timbers(STOOL);

function shelf(): Part[] {
	const fallen = BOOKS[0].filter((_, i) => i % Math.ceil(BOOKS[0].length / 20) === 0);
	return [...timbers(BOARDS), ...fallen.map(({ tome, at }) => ({ ...block(tome), at: new Vector3(tome.w / 2, tome.t / 2, tome.h / 2).applyMatrix4(at), turn: 0 }))];
}

function table(): Part[] {
	const { h } = PROPS.table;
	return [...timbers(TIMBERS), slab(0.24, 0.014, 0.24, Tile.steel)(0.12, h + 0.01, 0.1)];
}

/** What a bottle breaks into: its sides, its shoulder and its neck, some of them lost, and its cork. */
export function smithereens(which: number): Part[] {
	const { outline, round, cork } = blown(which);
	const last = outline.length - 1;
	const bands = [[1, 2], [2, last - 2], [last - 2, last]].map((of) => of.map((i) => outline[i]));
	const shape = lathe(new Builder(), { outline: [[0, 0], ...cork.map(([r, y]) => [r, y - cork[0][1]]), [0, cork[1][1] - cork[0][1]]], round: 7, tile: Tile.timber }).build();
	const [r, high] = [cork[1][0], (cork[1][1] - cork[0][1]) / 2];
	shape.translate(0, -high, 0);
	return [...bands.flatMap((some) => sherds({ outline: some, round, tile: glass(which) }, 2).filter((_, i) => round < 5 || i % 3 < 2)), { shape, at: new Vector3(0, cork[0][1] + high, 0), turn: 0, half: new Vector3(r, high, r) }];
}

/** What a painting falls apart into: the four sides of its frame, and its canvas. */
export function unframed(which: number): Part[] {
	const { w, h, rim } = sizes(which);
	const [flat, up] = [slab(w, rim, FRAME.deep * 0.7, Tile.timber), slab(rim, h - rim * 2, FRAME.deep * 0.7, Tile.timber)];
	return [...[rim / 2, h - rim / 2].map((y) => flat(0, y, 0)), ...[-1, 1].map((x) => up((x * (w - rim)) / 2, h / 2, 0)), { ...canvas(which), at: new Vector3(0, h / 2, 0), turn: 0 }];
}

function coffin(): Part[] {
	const { w, h } = PROPS.coffin;
	const [side, band, plate] = [board(0.03, h / 2 - 0.02, w - 0.08, 4), slab(0.62, 0.05, 0.02, Tile.steel), slab(0.2, 0.13, 0.016, Tile.steel)];
	const lid = [0, 1, 2, 3].map((i) => board(0.15, h / 2 - 0.02, 0.04, i * 4 + 2));
	return [
		...[0.25, 0.75].flatMap((y) => [-1, 1].flatMap((z) => lid.map((part, i) => part((i - 1.5) * 0.16, h * y, z * (w / 2 - 0.025))))),
		...[0.25, 0.75].flatMap((y) => [-1, 1].map((x) => side(x * (0.28 + y * 0.06), h * y, 0))),
		...[0.42, 1.28].map((y) => band(0, y, w / 2)),
		plate(0, 1.56, w / 2 + 0.01),
	];
}

function rack(): Part[] {
	const { w, long = 1, h } = PROPS.rack;
	const [post, foot, rail, wax] = [board(0.07, h / 2, 0.07, 5), board(0.08, 0.08, w, 6), board(long / 2, 0.05, 0.05, 8), slab(0.06, DIPPED.long, 0.06, Tile.bone)];
	const ends = [-1, 1].map((end) => (end * (long - 0.07)) / 2);
	return [
		...ends.flatMap((x) => [post(x, h * 0.25, 0), post(x, h * 0.75, 0), foot(x, 0.04, 0)]),
		...[0.925, 1.565].flatMap((y) => [-1, 1].map((end) => rail((end * long) / 4, y, 0))),
		...HUNG.filter((_, i) => i % 2).map(({ x, y, z }) => wax(x, y - DIPPED.long / 2, z)),
	];
}

const jug = () => round(slab(0.1, 0.12, 0.015, Tile.clay), 0, 0.1, 0.06);

function vases(): Part[] {
	const { w, h } = PROPS.vase;
	const outline = vase(w / 2, h);
	return [outline.slice(0, 2), outline.slice(1, 5)].flatMap((some) => sherds({ outline: some, round: 8, tile: Tile.clay }));
}

const cloth = (w: number, h: number, d: number) => slab(w, h, d, Tile.cloth);

const bunk = () => [...timbers(BUNK), ...[0.42, 1.26].flatMap((y) => [-0.5, 0.1, 0.6].map((x) => cloth(0.5, 0.06, 0.6)(x, y, 0)))];

const bench = () => [...timbers(BENCH), ...[0, 1, 2].map((i) => cloth(0.42, 0.05, 0.3)(-0.42, PROPS.bench.h + 0.03 + i * 0.03, 0))];

const rope = () => [0.03, 0.08, 0.13].flatMap((y) => round(cloth(0.2, 0.045, 0.045), 0, y, 0.17));

/** What each comes apart into, made when the first of its kind breaks; a door's are one leaf's. */
const MAKE: Partial<Record<PropKind, () => Part[]>> = { settle: () => timbers(SETTLE), crate, barrel, chest, door: leaf, wall, vase: vases, table, stool, shelf, jug, coffin, bunk, bench, rope, rack };
const made = new Map<PropKind, Part[]>();
export function parts(kind: PropKind): Part[] {
	let of = made.get(kind);
	if (!of) made.set(kind, (of = MAKE[kind]?.() ?? []));
	return of;
}

/** A blow a prop has had, in its own axes: where, and which way it went. */
export interface Dent {
	on: Vector3;
	way: Vector3;
}

/** A prop put together from its pieces, those near each blow knocked in and askew. After the second one is gone. */
export function battered(kind: PropKind, dents: Dent[]): BufferGeometry {
	const roll = dice(dents.length + 1);
	const some = () => roll(200) / 100 - 1;
	const all = parts(kind);
	const far = (p: Part, d: Dent) => p.at.distanceTo(d.on);
	const gone = dents.length > 1 ? all.reduce((a, b) => (far(b, dents[0]) < far(a, dents[0]) ? b : a)) : null;
	const shapes = all.flatMap((p) => {
		if (p === gone) return [];
		const at = p.at.clone();
		const turn = new Quaternion().setFromAxisAngle(UP, p.turn);
		for (const d of dents) {
			const much = Math.exp(-((far(p, d) / 0.28) ** 2));
			at.addScaledVector(d.way, 0.05 * much);
			turn.premultiply(new Quaternion().setFromAxisAngle(new Vector3(some(), some(), some()).normalize(), 0.22 * much));
		}
		const g = p.shape.clone();
		for (const name of ['normal', 'aAlong', 'aRise']) g.getAttribute(name).applyMatrix4(M.makeRotationFromQuaternion(turn));
		g.getAttribute('position').applyMatrix4(M.compose(at, turn, new Vector3(1, 1, 1)));
		return [g];
	});
	return mergeGeometries(shapes)!;
}

/** A cut in wood, lying flat and facing +z, long along x: dark, with its edges split up pale. */
export function gash(): BufferGeometry {
	const b = new Builder();
	const v = (x: number, y: number, z = 0) => new Vector3(x, y, z);
	const out = v(0, 0, 1);
	// All of one texel, from the black corner of the bones' tile.
	const wide = v(40, 0);
	b.face([v(-0.15, 0), v(0.02, -0.016), v(0.15, 0), v(-0.02, 0.016)], out, v(-35, -35), wide, v(0, 40), Tile.bone);
	for (const [x, y, to, up] of [[-0.12, 0.005, 0.05, 0.009], [-0.05, 0.013, 0.06, 0.012], [0.03, 0.01, 0.07, 0.009], [0.1, -0.004, -0.05, -0.009], [0.03, -0.014, -0.06, -0.011], [-0.04, -0.011, -0.07, -0.008]])
		for (const side of [1, -1]) b.face([v(x, y), v(x + to, y * 0.8), v(x + to * 0.8, y + up, 0.012)], v(0, 0, side), v(0, 0), v(4.8, 0), v(0, 4.8), Tile.clay);
	return b.build();
}
