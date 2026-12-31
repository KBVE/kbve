import { Group, Mesh, Vector3, type BufferGeometry, type Material } from 'three';
import { fire, flame } from './fire';
import { altar } from './joinery';
import { Builder, Tile } from './room';
import { casts } from './shadow';
import { chance } from './masonry';
import { ALTAR, FIRE, HOUSE, LAMPS, PIER, ROOM, TOLL, ground, stones } from './valley';

const WAY = PIER.high;
const EAVES = HOUSE.high;
/** How far down walls go, so that no slope shows under them. */
const DEEP = 1;

const v = (x: number, y: number, z: number) => new Vector3(x, y, z);

/** Four walls whose stones lie level on every side, which a box's do not. */
function walls(b: Builder, x: number, y: number, z: number, w: number, h: number, d: number): void {
	const up = v(0, h, 0);
	for (const side of [-1, 1]) {
		b.quad(v(x - (side * w) / 2, y, z + (side * d) / 2), v(side * w, 0, 0), up, Tile.brick);
		b.quad(v(x + (side * w) / 2, y, z + (side * d) / 2), v(0, 0, -side * d), up, Tile.brick);
	}
}

/** A pitched roof of boards with its ridge along x, `over` beyond the walls all round, and the walls that close its ends. */
function roof(b: Builder, x0: number, x1: number, y: number, d: number, rise: number, over: number): void {
	const deep = d / 2 + over;
	const low = y - (rise * over) / (d / 2);
	const long = v(x1 - x0 + over * 2, 0, 0);
	for (const side of [-1, 1]) {
		const eave = v(x0 - over, low, side * deep);
		const up = v(0, y + rise - low, -side * deep);
		const [a, u] = side > 0 ? [eave, long] : [eave.clone().add(long), long.clone().negate()];
		b.quad(a, u, up, Tile.wood);
		b.quad(a.clone().add(u).add(v(0, -0.1, 0)), u.clone().negate(), up, Tile.wood);
		b.box((x0 + x1) / 2, low - 0.12, side * deep, long.x, 0.16, 0.08, Tile.timber);
	}
	for (const [x, way] of [[x0, -1], [x1, 1]])
		b.face([v(x, y, -d / 2), v(x, y, d / 2), v(x, y + rise, 0)], v(way, 0, 0), v(x, y, -d / 2), v(0, 0, 4), v(0, 4, 0), Tile.wood);
	b.box((x0 + x1) / 2, y + rise - 0.06, 0, long.x, 0.14, 0.2, Tile.timber);
}

/** The tollhouse, from the middle of the road under it, which runs along z. */
export function tollhouse(): BufferGeometry {
	const b = new Builder();
	const wide = HOUSE.to - HOUSE.from;
	const middle = (HOUSE.from + HOUSE.to) / 2;
	walls(b, middle, -DEEP, 0, wide, EAVES + DEEP, HOUSE.d);
	b.box(middle, -DEEP, 0, wide + 0.24, DEEP + 0.35, HOUSE.d + 0.24, Tile.rock);
	for (const x of [HOUSE.from, HOUSE.to]) for (const z of [-1, 1]) b.box(x, 0, (z * HOUSE.d) / 2, 0.36, EAVES, 0.36, Tile.rock);
	roof(b, HOUSE.from, HOUSE.to, EAVES, HOUSE.d, 2, 0.35);

	const pier = (PIER.from + PIER.to) / 2;
	walls(b, pier, -DEEP, 0, PIER.to - PIER.from, WAY + DEEP, PIER.d);
	b.box(pier, -DEEP, 0, PIER.to - PIER.from + 0.2, DEEP + 0.35, PIER.d + 0.2, Tile.rock);

	// The room over the road, on beams that reach out past it.
	const [from, to] = [PIER.from, HOUSE.from];
	for (const z of [-1.3, -0.45, 0.45, 1.3]) b.box((from + to) / 2, WAY - 0.02, z, to - from + 0.1, 0.24, 0.22, Tile.timber);
	b.box((from + to) / 2, WAY + 0.2, 0, to - from, ROOM - 0.2, PIER.d, Tile.wood);
	for (let x = from + 0.07; x < to; x += 1.22) for (const z of [-1, 1]) b.box(x, WAY + 0.2, (z * PIER.d) / 2, 0.14, ROOM - 0.2, 0.12, Tile.timber);
	for (const z of [-1, 1]) {
		b.box((from + to) / 2, WAY + 0.2, (z * PIER.d) / 2, to - from, 0.14, 0.14, Tile.timber);
		// Shutters that look up and down the road.
		for (const x of [-1.2, 0.6]) b.box(x, WAY + 0.75, (z * PIER.d) / 2, 0.8, 0.85, 0.1, Tile.timber);
	}
	roof(b, from, to + 0.3, WAY + ROOM, PIER.d, 1.35, 0.3);
	for (const [x, way] of [[PIER.to, 1], [HOUSE.from, -1]])
		for (const z of [-1.1, 1.1]) {
			const foot = v(x, WAY - 0.9, z - way * 0.07);
			b.quad(foot, v(0, 0, way * 0.14), v(way * 0.9, 0.9, 0), Tile.timber);
			b.box(x + way * 0.06, WAY - 1, z, 0.14, 1, 0.14, Tile.timber);
		}

	// A door on the road, and the hatch the toll was paid at.
	const face = HOUSE.from;
	b.box(face, 0.35, 1.25, 0.12, 2, 1, Tile.wood);
	for (const z of [0.68, 1.82]) b.box(face, 0.2, z, 0.26, 2.2, 0.16, Tile.timber);
	b.box(face, 2.36, 1.25, 0.28, 0.2, 1.34, Tile.timber);
	b.box(face - 0.22, 0, 1.25, 0.5, 0.18, 1.2, Tile.rock);
	b.box(face, 1.15, -1, 0.1, 0.75, 0.9, Tile.wood);
	b.box(face - 0.14, 1.06, -1, 0.42, 0.09, 1.15, Tile.timber);
	b.box(face, 1.9, -1, 0.2, 0.12, 1.1, Tile.timber);
	// The bar that closed the road stands open.
	b.box(PIER.to + 0.2, 0, 1.75, 0.16, 3.1, 0.16, Tile.timber).box(PIER.to + 0.2, 0.2, 1.75, 0.24, 0.5, 0.24, Tile.steel);
	return b.build();
}

/** A lamp by the road, from the ground up: a bowl for the fire on a stone post. */
export function lamp(): BufferGeometry {
	const b = new Builder().box(0, -DEEP, 0, 0.46, DEEP + 0.28, 0.46, Tile.rock, 0.6).box(0, 0.28, 0, 0.26, 1.42, 0.26, Tile.rock, 0.6);
	b.box(0, 1.7, 0, 0.42, 0.1, 0.42, Tile.rock, 0.6).box(0, 1.8, 0, 0.34, 0.14, 0.34, Tile.steel, 0.4);
	for (const x of [-1, 1]) for (const z of [-1, 1]) b.box(x * 0.17, 1.8, z * 0.17, 0.035, 0.28, 0.035, Tile.steel, 0.4);
	return b.build();
}

/** The stones about the trees' feet, all in one: a few faces each, sat into the ground however it slopes. */
export function strewn(): BufferGeometry {
	const b = new Builder();
	const SIDES = 6;
	// How high each ring is, as a share of a stone's height, and how wide.
	const RINGS = [[-0.35, 0.92], [0.3, 1], [0.78, 0.6]];
	stones().forEach((s, n) => {
		const rings = RINGS.map(([up, out], r) =>
			Array.from({ length: SIDES }, (_, k) => {
				const turn = s.yaw + ((k + (chance(n, k + r * 8, 80) - 0.5) * 0.5) / SIDES) * Math.PI * 2;
				const wide = s.wide * out * (0.8 + chance(n, k + r * 8, 81) * 0.35);
				const [x, z] = [s.x + Math.cos(turn) * wide, s.z + Math.sin(turn) * wide];
				return v(x, ground({ x, z }) + s.high * up, z);
			}),
		);
		const middle = v(s.x, ground(s) + s.high * 0.5, s.z);
		const up = v(0, 1, 0);
		for (let r = 0; r + 1 < rings.length; r++)
			for (let k = 0; k < SIDES; k++) {
				const [a, b2, c, d] = [rings[r][k], rings[r][(k + 1) % SIDES], rings[r + 1][(k + 1) % SIDES], rings[r + 1][k]];
				const along = b2.clone().sub(a).setY(0).normalize();
				const out = a.clone().add(b2).multiplyScalar(0.5).sub(middle);
				b.face([a, b2, c, d], out, a.clone().addScaledVector(along, -0.3).setY(Math.min(a.y, b2.y) - 0.2), along, up, Tile.rock);
			}
		const top = v(s.x, ground(s) + s.high, s.z);
		const flat = v(1, 0, 0);
		const back = v(0, 0, 1);
		for (let k = 0; k < SIDES; k++) b.face([rings[2][k], rings[2][(k + 1) % SIDES], top], up, top.clone().add(v(-0.5, 0, -0.5)), flat, back, Tile.rock);
	});
	return b.build();
}

/** All that stands along the valley's road. */
export function wayside(stuff: Material): Group {
	const all = new Group();
	const set = (mesh: Mesh, { x, z, yaw }: typeof TOLL, up = 0) => {
		mesh.position.set(x, ground({ x, z }) + up, z);
		mesh.rotation.y = yaw;
		all.add(mesh);
	};
	set(casts(new Mesh(tollhouse(), stuff)), TOLL);
	const [post, tongue, burning] = [lamp(), flame(), fire()];
	for (const at of LAMPS) {
		set(casts(new Mesh(post, stuff)), at);
		set(new Mesh(tongue, burning), { ...at, yaw: 0 }, FIRE - 0.12);
	}
	set(casts(new Mesh(altar(), stuff)), ALTAR);
	all.add(new Mesh(strewn(), stuff));
	const offering = new Mesh(tongue, burning);
	offering.scale.setScalar(1.4);
	set(offering, ALTAR, ALTAR.high - 0.02);
	return all;
}
