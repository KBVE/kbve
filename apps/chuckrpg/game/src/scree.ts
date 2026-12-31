import { BufferGeometry, Mesh, Vector3, type Material } from 'three';
import { DEEP, JAMB, LINTEL, OPEN } from './doorway';
import { FERNS, chance } from './masonry';
import { Builder, Tile } from './room';
import { BARROWS, FRONT, base, height, type Barrow } from './valley';

/** How much of the rock picture one stone's side shows, in metres: enough for its grain to be seen. */
const SPAN = 0.6;
const UP = new Vector3(0, 1, 0);
/** How far into the ground a stone's foot goes, so that none is seen to float on a slope. */
const SUNK = 0.015;
/** Where the great stones beside a front stand back from it, from the front's edge out: how wide each is and how far back its face. */
const BESIDE = [[0.8, -0.05], [0.85, -0.4], [0.7, -0.75]] as const;

/** One stone, on the ground at `x, z`, about `size` across: four sides leaning in to a flat top. */
export function stone(b: Builder, x: number, z: number, size: number, turn: number, roll: (k: number) => number): void {
	const foot = [0, 1, 2, 3].map((k) => {
		const way = turn + (k + (roll(k) - 0.5) * 0.5) * Math.PI * 0.5;
		const far = size * (0.42 + 0.22 * roll(k + 4));
		const [fx, fz] = [x + Math.cos(way) * far, z + Math.sin(way) * far];
		return new Vector3(fx, height(fx, fz) - SUNK, fz);
	});
	const ground = height(x, z);
	const top = foot.map((q, k) => {
		const p = q.clone().lerp(new Vector3(x, q.y, z), 0.35 + 0.2 * roll(k + 8));
		return p.setY(Math.max(ground, height(p.x, p.z)) + size * (0.45 + 0.35 * roll(k + 12)));
	});
	const middle = new Vector3(x, ground, z);
	foot.forEach((q, k) => {
		const l = (k + 1) % 4;
		const run = foot[l].clone().sub(q).setY(0).setLength(SPAN);
		const facing = q.clone().add(foot[l]).multiplyScalar(0.5).sub(middle).setY(size * 0.4);
		b.face([q, foot[l], top[l], top[k]], facing, q.clone().addScaledVector(run, -roll(k + 16) * 0.3), run, new Vector3(0, SPAN, 0), Tile.rock);
	});
	const lie = [middle.clone().add(new Vector3(-roll(20) * SPAN * 0.5, 0, -roll(21) * SPAN * 0.5)), new Vector3(SPAN, 0, 0), new Vector3(0, 0, SPAN)] as const;
	b.face([top[0], top[1], top[2]], UP, ...lie, Tile.rock);
	b.face([top[0], top[2], top[3]], UP, ...lie, Tile.rock);
}

/** Where stones lie before a barrow, in its own terms: how far out from its front, how far to the side, and how big. */
export function strewn(salt: number): { ahead: number; side: number; size: number }[] {
	const all: { ahead: number; side: number; size: number }[] = [];
	const smooth = (a: number, b: number, x: number) => Math.min(1, Math.max(0, (x - a) / (b - a)));
	const edge = OPEN.w / 2 + JAMB;
	// Grit and pebbles on the ground before the door, fewer where it is walked.
	for (let i = 0; i < 110; i++) {
		const r = (k: number) => chance(i, salt, 100 + k);
		const ahead = DEEP + 0.05 + 4.2 * r(0) ** 1.4;
		const side = (r(1) - 0.5) * 2 * (1.3 + ahead * 0.35);
		if (r(2) > 0.2 + 0.8 * smooth(0.3, 1.4, Math.abs(side))) continue;
		all.push({ ahead, side, size: 0.04 + 0.06 * r(3) ** 2 });
	}
	// Bigger ones fallen at the feet of the jambs and along the front, and before the great stones beside it.
	for (let i = 0; i < 44; i++) {
		const r = (k: number) => chance(i, salt, 200 + k);
		const way = r(0) < 0.5 ? -1 : 1;
		const size = 0.08 + 0.2 * r(3) ** 2;
		const out = i < 10 ? edge + size * 0.7 + r(1) * 0.15 : edge + size * 0.7 + r(1) * (FRONT.w / 2 + 2.2 - edge);
		let back = 0;
		for (let x = FRONT.w / 2, k = 0; k < BESIDE.length; x += BESIDE[k][0], k++) if (out > x) back = BESIDE[k][1];
		const ahead = i < 10 ? 0.06 + r(2) * (DEEP - 0.1) : back + size * 0.5 + r(2) ** 2 * 0.45;
		all.push({ ahead, side: way * out, size });
	}
	return all;
}

/** A barrow's own terms to the world: how far out from its front, how far to the side, and how high above its foot. */
const placed = (b: Barrow, ahead: number, side: number, up = 0) => new Vector3(b.x + b.dx * ahead + b.dz * side, base(b) + up, b.z + b.dz * ahead - b.dx * side);

/** A small cluster of toadstools, a stalk and a flat cap each. */
export function toadstools(b: Builder, at: Vector3, roll: (k: number) => number): void {
	for (let i = 0; i < 2 + Math.floor(roll(0) * 3); i++) {
		const [a, r] = [roll(i * 4 + 1) * Math.PI * 2, 0.02 + roll(i * 4 + 2) * 0.06];
		const [x, z] = [at.x + Math.cos(a) * r, at.z + Math.sin(a) * r];
		const ground = height(x, z);
		const [tall, wide] = [0.025 + roll(i * 4 + 3) * 0.04, 0.015 + roll(i * 4 + 4) * 0.02];
		const ring = (y: number, w: number) => [0, 1, 2, 3, 4, 5].map((k) => new Vector3(x + Math.cos((k / 6) * Math.PI * 2) * w, y, z + Math.sin((k / 6) * Math.PI * 2) * w));
		const [foot, neck, rim] = [ring(ground - SUNK, wide * 0.3), ring(ground + tall, wide * 0.25), ring(ground + tall * 0.9, wide)];
		const peak = new Vector3(x, ground + tall + wide * 0.6, z);
		const lie = [new Vector3(x, ground, z), new Vector3(0.3, 0, 0), new Vector3(0, 0.3, 0)] as const;
		for (let k = 0; k < 6; k++) {
			const l = (k + 1) % 6;
			const out = foot[k].clone().add(foot[l]).multiplyScalar(0.5).sub(new Vector3(x, foot[k].y, z));
			b.face([foot[k], foot[l], neck[l], neck[k]], out, ...lie, Tile.bone);
			b.face([rim[k], rim[l], peak], out.clone().setY(wide), ...lie, Tile.clay);
			b.face([rim[l], rim[k], neck[k], neck[l]], out.clone().setY(-wide * 4), ...lie, Tile.bone);
		}
	}
}

/** A root come through between the stones, hanging from `from` down the front: a thin strip each way, bending as it goes. */
export function root(b: Builder, from: Vector3, out: Vector3, long: number, roll: (k: number) => number): void {
	const thick = 0.016 + roll(3) * 0.008;
	const across = new Vector3(-out.z, 0, out.x);
	const steps = 5;
	const at = (t: number) =>
		from
			.clone()
			.addScaledVector(out, 0.04 * Math.sin(t * Math.PI) + 0.02 * t)
			.addScaledVector(across, (roll(1) - 0.5) * 0.12 * t * t + 0.02 * Math.sin(t * 7 + roll(2) * 6))
			.setY(from.y - long * t);
	const lie = [from, across.clone().multiplyScalar(0.6), new Vector3(0, 0.6, 0)] as const;
	for (let i = 0; i < steps; i++) {
		const [t0, t1] = [i / steps, (i + 1) / steps];
		const [w0, w1] = [thick * (1 - t0 * 0.75), thick * (1 - t1 * 0.75)];
		const [p0, p1] = [at(t0), at(t1)];
		for (const way of [across, out]) b.face([p0.clone().addScaledVector(way, -w0), p0.clone().addScaledVector(way, w0), p1.clone().addScaledVector(way, w1), p1.clone().addScaledVector(way, -w1)], way === across ? out : across, ...lie, Tile.timber);
	}
}

/** The stones before one barrow, and what grows among them and over its door. */
export function scree(b: Barrow, salt: number): BufferGeometry {
	const builder = new Builder();
	strewn(salt).forEach(({ ahead, side, size }, i) => {
		const [x, z] = [b.x + b.dx * ahead + b.dz * side, b.z + b.dz * ahead - b.dx * side];
		stone(builder, x, z, size, chance(i, salt, 300) * Math.PI, (k) => chance(i, salt, 400 + k));
	});
	const roll = (i: number, k: number) => chance(i, salt, 500 + k);
	const edge = OPEN.w / 2 + JAMB;
	const away = Math.atan2(-b.dx, -b.dz);
	const out = new Vector3(b.dx, 0, b.dz);
	// Ferns at the feet of the jambs and the corners of the front, and along the top of it, leaning out over the edge.
	const ferns: [number, number, number][] = [
		...[-1, 1].flatMap((s, k) => [[0.35 + roll(k, 0) * 0.6, s * (edge + 0.22), 0], [0.12, s * (FRONT.w / 2 + 0.15), 0]] as [number, number, number][]),
		...[0, 1, 2].map((k) => [FRONT.cap.ahead - 0.1, (roll(k, 1) - 0.5) * (FRONT.w - 0.6), FRONT.h + FRONT.cap.high] as [number, number, number]),
	];
	ferns.forEach(([ahead, side, up], i) => {
		const at = placed(b, ahead, side, up);
		if (!up) at.y = height(at.x, at.z);
		builder.paste(FERNS[Math.floor(roll(i, 2) * FERNS.length)], at, away + (roll(i, 3) - 0.5) * 0.8);
	});
	// Toadstools in the jambs' shade.
	for (const [i, s] of [-1, 1].entries()) if (roll(i, 4) < 0.8) toadstools(builder, placed(b, 0.15 + roll(i, 5) * 0.5, s * (edge + 0.06)), (k) => roll(i * 20 + k, 6));
	// Roots come through under the slabs and hang down the front, most beside the door.
	for (let i = 0; i < 12; i++) {
		const side = (i % 2 ? 1 : -1) * (i < 8 ? edge - 0.1 + roll(i, 7) * 0.5 : roll(i, 7) * edge * 0.8);
		const over = Math.abs(side) < edge + 0.05 ? FRONT.h - OPEN.h - LINTEL - 0.05 : FRONT.h - 0.6;
		root(builder, placed(b, FRONT.cap.ahead - 0.04, side, FRONT.h + 0.02), out, Math.min(over, 0.25 + roll(i, 8) * 0.9), (k) => roll(i * 10 + k, 9));
	}
	return builder.build();
}

/** The stones and growth before every barrow, drawn with `material`. */
export function screes(material: Material): Mesh[] {
	return BARROWS.map((b, i) => new Mesh(scree(b, i * 7 + 3), material));
}
