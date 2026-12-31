import { CELL } from './dungeon';
import { CHAINS, WINCH } from './fixture';
import { BAR } from './joinery';
import { lathe } from './lathe';
import { Builder, Tile } from './room';
import { type BufferGeometry, Matrix4, Vector3 } from 'three';

/** How far apart a gate's bars are, as near as its width allows, and how thick each is, in metres. */
const APART = 0.17;
const BARS = 0.034;
/** How high its crosspieces are, as shares of its height, and how tall each is, in metres. */
const CROSS = [0.06, 0.44, 0.94];
const TALL = 0.07;
/** A gate's bolt: how high it is, how long, how far it is drawn to let the gate go, and how far from its end the handle is, in metres. */
export const BOLT = { y: 1.42, long: 0.86, goes: 0.24, grip: 0.62, off: 0.1 };

/** A gate of iron bars, pointed below, its opening's middle at the origin and the side its bolt is on toward +z. */
export function gate(w: number, h: number): BufferGeometry {
	const b = new Builder();
	const many = Math.round(w / APART);
	const point = 0.1;
	for (let i = 0; i < many; i++) {
		const x = ((i + 0.5) / many - 0.5) * w;
		b.box(x, point, 0, BARS, h - point, BARS, Tile.steel);
		b.paste(lathe(new Builder(), { outline: [[0, 0], [BARS * 0.75, point * 0.8], [BARS * 0.5, point + 0.02]], round: 4, tile: Tile.steel }), new Vector3(x, 0, 0), Math.PI / 4);
	}
	for (const y of CROSS) {
		b.box(0, h * y - TALL / 2, 0, w, TALL, BARS + 0.02, Tile.steel);
		for (let i = 0; i < many; i += 2) b.box(((i + 0.5) / many - 0.5) * w, h * y - 0.018, 0, 0.034, 0.034, BARS + 0.044, Tile.steel);
	}
	// What the bolt runs through, on a plate across three bars.
	const end = w / 2 - BOLT.long;
	b.box(w / 2 - 0.43, BOLT.y - 0.075, BARS / 2 + 0.008, 0.76, 0.15, 0.016, Tile.steel);
	for (const x of [end + 0.16, w / 2 - 0.1]) b.box(x, BOLT.y - 0.045, 0.05, 0.05, 0.09, 0.07, Tile.steel);
	return b.build();
}

/** The bolt of a gate, shut, where the gate's own middle is the origin. */
export function bolt(w: number): BufferGeometry {
	const b = new Builder().box(w / 2 - BOLT.long / 2, BOLT.y - 0.02, 0.05, BOLT.long, 0.04, 0.04, Tile.steel);
	const x = w / 2 - BOLT.grip;
	for (const y of [-0.09, 0.07]) b.box(x, BOLT.y + y, 0.05 + BOLT.off / 2, 0.022, 0.022, BOLT.off, Tile.steel);
	b.box(x, BOLT.y - 0.02, 0.06, 0.05, 0.12, 0.03, Tile.steel).box(x, BOLT.y - 0.11, 0.05 + BOLT.off, BAR.thick, 0.22, BAR.thick, Tile.steel);
	return b.build();
}

/** The stone over a gate up to a ceiling at `top`, with the iron it runs in on either side and what holds its bolt. */
export function housing(w: number, h: number, top: number, deep: number): BufferGeometry {
	const b = new Builder().box(0, h, 0, CELL, top - h, deep, Tile.brick);
	const side = (CELL - w) / 2;
	for (const end of [-1, 1]) {
		if (side > 0.01) b.box((end * (w + side)) / 2, 0, 0, side, h, deep, Tile.brick);
		for (const z of [-0.055, 0.055]) b.box(end * (w / 2 - 0.02), 0, z, 0.05, h, 0.03, Tile.steel);
	}
	b.box(w / 2 - 0.02, BOLT.y - 0.1, 0.09, 0.06, 0.2, 0.05, Tile.steel);
	for (const z of [-1, 1]) b.box(0, h - 0.06, z * (deep / 2 - 0.02), w, 0.07, 0.06, Tile.timber);
	return b.build();
}

/** A lever: how high it turns, how far from the wall, how long it is, where on it the hand goes, and how far it leans either way, in radians. */
export const LEVER = { y: 1.08, off: 0.11, long: 0.5, grip: 0.4, leans: 0.55 };

/** What a lever turns on: a plate on the wall behind, which is away from +z, and the box its chain comes out of. */
export function plate(): BufferGeometry {
	const b = new Builder().box(0, LEVER.y - 0.2, 0, 0.5, 0.42, 0.08, Tile.timber).box(0, LEVER.y - 0.13, 0.045, 0.34, 0.28, 0.03, Tile.steel);
	for (const x of [-0.14, 0.14]) for (const y of [-0.1, 0.1]) b.box(x, LEVER.y + y - 0.005, 0.064, 0.03, 0.03, 0.016, Tile.steel);
	return b.box(0, LEVER.y - 0.045, 0.08, 0.09, 0.09, 0.06, Tile.steel).box(0, LEVER.y + 0.2, 0.06, 0.1, 0.16, 0.12, Tile.steel).build();
}

/** A lever's rod, upright from where it turns at the origin. */
export function rod(): BufferGeometry {
	const b = new Builder().box(0, -0.03, 0, 0.06, 0.06, 0.04, Tile.steel).box(0, 0, 0, 0.026, LEVER.long, 0.026, Tile.steel);
	return lathe(b, { outline: [[0.012, LEVER.grip - 0.1], [0.02, LEVER.grip - 0.09], [0.017, LEVER.grip], [0.021, LEVER.grip + 0.09], [0.026, LEVER.grip + 0.12], [0, LEVER.grip + 0.14]], round: 7, tile: Tile.timber }).build();
}

/** A winch: how high its drum is and how far from the wall, how wide its crank goes round, and where along the drum the hand is, in metres. */
export const DRUM = { y: 1.2, off: CHAINS[1], r: 0.12, crank: 0.19, peg: 0.45 };

/** The frame a winch's drum turns in, its back to the wall, which is away from +z. */
export function frame(): BufferGeometry {
	const b = new Builder();
	for (const x of [-0.3, 0.3]) {
		b.box(x, 0, DRUM.off, 0.1, WINCH.h - 0.08, 0.12, Tile.timber);
		b.box(x, 0, WINCH.d / 2, 0.12, 0.1, WINCH.d - 0.04, Tile.timber);
		b.box(x, DRUM.y - 0.07, DRUM.off, 0.115, 0.14, 0.15, Tile.steel);
	}
	return b.box(0, 0.3, DRUM.off, 0.5, 0.09, 0.07, Tile.timber).box(0, WINCH.h - 0.12, DRUM.off, 0.74, 0.1, 0.14, Tile.timber).build();
}

/** A winch's drum with the chain on it and its crank, where it turns at the origin, along x. */
export function drum(): BufferGeometry {
	const b = lathe(new Builder(), { outline: [[0.02, -0.4], [0.02, -0.24], [0.16, -0.24], [0.16, -0.21], [DRUM.r * 0.7, -0.2], [DRUM.r * 0.7, 0.2], [0.16, 0.21], [0.16, 0.24], [0.02, 0.24], [0.02, 0.4]], round: 9, tile: Tile.timber });
	for (let i = 0; i < 6; i++) lathe(b, { outline: [[DRUM.r * 0.7, i * 0.06 - 0.17], [DRUM.r, i * 0.06 - 0.155], [DRUM.r, i * 0.06 - 0.135], [DRUM.r * 0.7, i * 0.06 - 0.12]], round: 9, tile: Tile.steel });
	b.box(0, 0.37, DRUM.crank / 2, 0.045, 0.03, DRUM.crank + 0.05, Tile.steel);
	const shape = b.paste(lathe(new Builder(), { outline: [[0.014, 0.38], [0.018, 0.4], [0.016, 0.45], [0.02, 0.51], [0, 0.52]], round: 7, tile: Tile.timber }), new Vector3(0, 0, DRUM.crank), 0).build();
	// It was made upright.
	shape.rotateZ(-Math.PI / 2);
	for (const name of ['aAlong', 'aRise']) shape.getAttribute(name).applyMatrix4(new Matrix4().makeRotationZ(-Math.PI / 2));
	return shape;
}

/** How long two links of a chain are, one each way. It looks the same after it has gone so far. */
export const LINKS = 0.15;
/** A chain `long` metres down from the origin, or a little less. */
export const chain = (long: number): BufferGeometry => links(new Builder(), new Vector3(), long).build();

/** The same, down from `at`. */
export function links(b: Builder, at: Vector3, long: number): Builder {
	const many = Math.max(1, Math.round((long / LINKS) * 2));
	const each = LINKS / 2;
	for (let i = 0; i < many; i++) {
		const [w, d] = i % 2 ? [0.056, 0.018] : [0.018, 0.056];
		for (const side of [-1, 1]) b.box(at.x + (i % 2 ? side * 0.02 : 0), at.y - (i + 1) * each - 0.008, at.z + (i % 2 ? 0 : side * 0.02), i % 2 ? 0.014 : d / 3, each + 0.016, i % 2 ? w / 4 : 0.014, Tile.steel, 1e3);
	}
	return b;
}

/** The wheel a chain turns over, and the iron that holds it up to a ceiling `high` above it. */
export function pulley(high: number): BufferGeometry {
	const b = new Builder().paste(lathe(new Builder(), { outline: [[0, -0.02], [0.085, -0.025], [0.06, -0.008], [0.06, 0.008], [0.085, 0.025], [0, 0.02]], round: 10, tile: Tile.steel }), new Vector3(), 0);
	return b.box(0, 0.02, 0, 0.03, Math.max(0.05, high), 0.03, Tile.steel).build();
}
