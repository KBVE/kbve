import { Vector3 } from 'three';
import { CELL } from './dungeon';
import { type Fixture, out } from './fixture';
import { Builder, Tile } from './room';
import type { Stair } from './stairs';
import type { Footing } from './walker';

const v = (x: number, y: number, z = 0) => new Vector3(x, y, z);

/** The patches of a left hand pressed on a wall, as the corners of each about the middle of its palm, in metres. */
const HAND = [
	[[-0.04, -0.045], [0.03, -0.05], [0.044, -0.01], [0.04, 0.03], [-0.038, 0.035], [-0.046, 0]],
	[[-0.043, 0.042], [-0.025, 0.044], [-0.032, 0.098], [-0.046, 0.095]],
	[[-0.019, 0.046], [0, 0.046], [-0.001, 0.118], [-0.018, 0.117]],
	[[0.005, 0.045], [0.022, 0.042], [0.029, 0.108], [0.013, 0.111]],
	[[0.028, 0.038], [0.042, 0.032], [0.057, 0.079], [0.044, 0.084]],
	[[-0.05, -0.012], [-0.044, -0.034], [-0.092, 0.028], [-0.08, 0.04]],
];
/** The hands by a gate: how far from it, how high, how far over each leans, and whether it is a right one. */
const HANDS = [
	[0.42, 1.42, 0.2, 0],
	[0.6, 1.3, -0.15, 1],
	[0.74, 1.56, 0.35, 0],
	[0.98, 1.38, -0.3, 0],
];

/** Whitewashed hands on a wall that faces +z, from the origin on toward `way` along x. They are only ever on the side a gate is let go from. */
export function hands(way: 1 | -1): Builder {
	const b = new Builder();
	HANDS.forEach(([far, high, lean, right], n) => {
		const [c, s] = [Math.cos(lean), Math.sin(lean)];
		HAND.forEach((patch, i) => {
			// The last of them had little paint left.
			if (n === HANDS.length - 1 && i % 3 === 1) return;
			const points = patch.map(([x, y]) => (right ? [-x, y] : [x, y])).map(([x, y]) => v(far * way + x * c - y * s, high + x * s + y * c));
			b.face(points, v(0, 0, 1), v(far * way - 0.5, high - 0.5), v(2.4, 0), v(0, 2.4), Tile.bone);
		});
	});
	return b;
}

/** Where on the walls beside a bolted gate its hands go: the foot of each stretch, which way it faces, and which way along that is from the gate. */
export function released(f: Fixture, struck: Footing['struck']): { at: Vector3; turn: number; way: 1 | -1 }[] {
	if (f.kind !== 'gate' || !f.bolted) return [];
	const o = out(f);
	const aside = v(-o.z, 0, o.x);
	return [1, -1].flatMap((side) => {
		const met = [HANDS[0][0] - 0.1, HANDS[HANDS.length - 1][0] + 0.12].map((far) => {
			const from = v(f.x, 1.4, f.z).addScaledVector(o, far);
			return struck(from, from.clone().addScaledVector(aside, side * CELL), true);
		});
		const [near, last] = met;
		if (!near || !last || near.of || last.of || Math.abs(near.normal.dot(aside)) < 0.9 || Math.abs(near.at.clone().sub(last.at).dot(aside)) > 0.02) return [];
		const { at, normal } = near;
		return [{ at: at.clone().addScaledVector(o, 0.1 - HANDS[0][0]).addScaledVector(normal, 0.004).setY(0), turn: Math.atan2(normal.x, normal.z), way: (normal.z * o.x - normal.x * o.z > 0 ? 1 : -1) as 1 | -1 }];
	});
}

/** The beam over stairs down: how high its foot is, how tall and deep it is, and each cut's width and height and how far apart they are, in metres. */
const BEAM = { y: 2.42, h: 0.34, d: 0.3 };
const CUT = { w: 0.055, h: 0.2, apart: 0.2, deep: 0.05 };

/** Three cuts in the stone over stairs that go down, seen by whoever comes to them. Nothing else has three. */
export function cuts(b: Builder, s: Stair): void {
	if (!s.down) return;
	const [x, z] = [(s.x + 0.5) * CELL, s.z * CELL + 0.04];
	const { y, h, d } = BEAM;
	const wide = CELL + 0.2;
	const low = (h - CUT.h) / 2;
	const front = z + CUT.deep / 2;
	b.box(x, y, z + (d + CUT.deep) / 2, wide, h, d - CUT.deep, Tile.rock);
	for (const at of [y, y + h - low]) b.box(x, at, front, wide, low, CUT.deep, Tile.rock);
	const end = (wide - CUT.apart * 2 - CUT.w) / 2;
	for (const side of [-1, 1]) {
		b.box(x + (side * (wide - end)) / 2, y + low, front, end, CUT.h, CUT.deep, Tile.rock);
		b.box(x + (side * CUT.apart) / 2, y + low, front, CUT.apart - CUT.w, CUT.h, CUT.deep, Tile.rock);
	}
	// The corner of this tile that is all black.
	const dark = z + CUT.deep - 0.002;
	for (const i of [-1, 0, 1]) {
		const [l, r] = [x + i * CUT.apart - CUT.w / 2, x + i * CUT.apart + CUT.w / 2];
		b.face([v(r, y + low, dark), v(l, y + low, dark), v(l, y + h - low, dark), v(r, y + h - low, dark)], v(0, 0, -1), v(r + 4 * 0.82, y - 4 * 0.82, dark), v(-4, 0), v(0, 4), Tile.bone);
	}
}
