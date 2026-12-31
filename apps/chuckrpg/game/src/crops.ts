import { BufferAttribute, BufferGeometry, Vector3 } from 'three';
import { BEDS, EACH, GARDEN, grows, middle, type Crop } from './farming';
import { Sprout, dyed } from './wild';

const v3 = (x: number, y: number, z: number) => new Vector3(x, y, z);
const round = (a: number, r: number, y: number) => v3(Math.cos(a) * r, y, Math.sin(a) * r);

const seedling = (b: Sprout) => b.leaf(v3(0, 0, 0), 0.4, 0.05, 0.03, 0.03, 0.004).leaf(v3(0, 0, 0), 3.5, 0.05, 0.03, 0.03, 0.004);

/** A head of leaves, the outer ones lying and the inner standing. */
function salad(b: Sprout, many: number, long: number): void {
	for (let k = 0; k < many; k++) {
		const t = k / many;
		b.leaf(round(k * 2.4, 0.01, 0.01), k * 2.4, long * (1 - t * 0.45), long * (0.62 - t * 0.12), long * (0.12 + t * 0.75), long * (0.1 - t * 0.3), k % 3 ? 'green' : 'leaf', 0.1 + t * 0.4, 0.8 + t * 0.2);
	}
	b.turned(v3(0, -0.05, 0), [[0.006, 0], [0.02, 0.05], [0.026, 0.09]], 'cream', 5, 0.5, 1);
}

/** Feathery tops, on a root when it is one to pull. */
function carrot(b: Sprout, many: number, high: number, root: number): void {
	for (let k = 0; k < many; k++) {
		const [a, out] = [k * 2.4, high * (0.25 + (k % 3) * 0.16)];
		const top = round(a, out, high * (1 - (k % 3) * 0.14));
		b.stem([v3(0, 0, 0), round(a, out * 0.35, high * 0.55), top], 0.004, 0.002, 'green', 3);
		for (let i = 0; i < 7; i++) {
			const t = 0.4 + i * 0.1;
			b.leaf(round(a, out * t * t, high * t * (1 - (k % 3) * 0.14)), a + (i % 2 ? 1.1 : -1.1), high * 0.24 * (1.25 - t), high * 0.07, 0.01, 0.014, 'green', 0.2, 1);
		}
	}
	if (root) b.turned(v3(0, -0.17, 0), [[0.001, 0], [0.012, 0.05], [0.023, 0.13], [0.026, 0.176], [0.012, 0.188]], 'carrot', 7);
}

/** A tuft of corn, in ear once it is nearly ripe. */
function corn(b: Sprout, many: number, high: number, ripe: boolean, eared: boolean): void {
	for (let k = 0; k < many; k++) {
		const [a, tall] = [k * 2.4, high * (0.82 + ((k * 5) % 7) * 0.03)];
		const foot = round(a, 0.012 + (k % 3) * 0.012, 0);
		const top = round(a, 0.04 + (k % 4) * 0.022, tall);
		b.stem([foot, foot.clone().lerp(top, 0.5).setY(tall * 0.55), top], 0.004, 0.003, ripe ? 'straw' : 'green', 3);
		for (let i = 0; i < (ripe ? 2 : 3); i++) b.leaf(foot.clone().lerp(top, 0.18 + i * 0.2), a + i * 2.2 + 0.6, high * 0.3, 0.014, high * 0.12, high * (ripe ? 0.2 : 0.07), ripe ? 'straw' : 'green', 0.1, 0.8);
		if (!eared) continue;
		b.turned(top, [[0.004, 0], [0.013, 0.022], [0.012, 0.075], [0.002, 0.11]], ripe ? 'straw' : 'green', 4, 0.5, 1, round(a, ripe ? 0.04 : 0.012, 0));
		for (let i = 0; i < 4; i++) b.stem([top.clone().add(v3(0, 0.05 + i * 0.012, 0)), top.clone().add(round(a + (i - 1.5) * 0.5, 0.05, 0.14 + i * 0.014))], 0.0012, 0.0006, ripe ? 'straw' : 'green', 3);
	}
}

/** What stands above the earth at each stage of a crop's row, from its root. */
export function plant(crop: Crop, stage: number): BufferGeometry {
	const b = new Sprout();
	const last = stage === grows(crop).stages.length - 1;
	if (!stage) seedling(b);
	else if (crop === 'greens') salad(b, last ? 17 : 8, last ? 0.21 : 0.13);
	else if (crop === 'carrot') carrot(b, last ? 8 : 5, last ? 0.27 : 0.17, last ? 1 : 0);
	else corn(b, last || stage === 2 ? 10 : 6, [0, 0.17, 0.5, 0.62][stage], last, stage >= 2);
	return b.build();
}

/** Across a furrow, from one side to the other: how far out and how high, in metres. */
const SECTION: readonly (readonly [number, number])[] = [[-0.33, -0.02], [-0.25, 0.09], [-0.16, 0.115], [-0.05, 0.015], [0.05, 0.015], [0.16, 0.115], [0.25, 0.09], [0.33, -0.02]];
/** How many lengths a furrow is made of. */
export const LENGTHS = 14;
/** The corners of one length of it. */
export const LENGTH = (SECTION.length - 1) * 6;
const uneven = (a: number, b: number) => {
	const v = Math.sin(a * 91.7 + b * 47.3) * 24634.6;
	return v - Math.floor(v) - 0.5;
};

/** A furrow with its earth thrown up to both sides, along z, on ground as high as `ground` says. Its lengths follow one another, so that any run of them from an end can be drawn. */
export function furrow(x: number, z: number, ground: (x: number, z: number) => number): BufferGeometry {
	const { long } = GARDEN;
	const at = (i: number, k: number) => {
		const [across, up] = SECTION[k];
		const on = (i / LENGTHS - 0.5) * (long + 0.2);
		const [px, pz] = [x + across + uneven(i + x, k + z) * 0.03, z + on + uneven(k + x, i - z) * 0.035];
		// Its ends run out into the ground.
		const end = i === 0 || i === LENGTHS ? 0.1 : 1;
		return v3(px, ground(px, pz) + 0.012 + up * end * (1 + uneven(i * 3 + z, k * 5 + x) * 0.7), pz);
	};
	const position: number[] = [];
	for (let i = 0; i < LENGTHS; i++)
		for (let k = 0; k + 1 < SECTION.length; k++) {
			const [a, b, c, d] = [at(i, k), at(i + 1, k), at(i + 1, k + 1), at(i, k + 1)];
			for (const p of [a, b, c, a, c, d]) position.push(p.x, p.y, p.z);
		}
	const g = new BufferGeometry();
	g.setAttribute('position', new BufferAttribute(new Float32Array(position), 3));
	g.setAttribute('uv', new BufferAttribute(new Float32Array((position.length / 3) * 2), 2));
	g.computeVertexNormals();
	return g;
}

/** The plot as it lies: rough earth where each bed is, and a cord on pegs round it all. */
export function plot(ground: (x: number, z: number) => number): BufferGeometry {
	const b = new Sprout();
	const N = 7;
	for (let n = 0; n < BEDS; n++) {
		const m = middle(n);
		const at = (i: number, k: number) => {
			const [x, z] = [m.x + (i / N - 0.5) * 1.3 + uneven(i + n, k) * 0.09, m.z + (k / N - 0.5) * 1.5 + uneven(k, i + n) * 0.09];
			const rim = i === 0 || k === 0 || i === N || k === N;
			return v3(x, ground(x, z) + (rim ? -0.01 : 0.022 + uneven(i * 5 + n, k * 3) * 0.034), z);
		};
		for (let i = 0; i < N; i++)
			for (let k = 0; k < N; k++) {
				// From another part of the dye each time, or its crumbs would come again in rows.
				const from = 0.29 + uneven(i + n * 3, k) * 0.58;
				b.face([at(i, k), at(i, k + 1), at(i + 1, k + 1), at(i + 1, k)], 'tilth', from, from + ((i + k) % 2 ? 0.42 : -0.42), false);
			}
	}
	const [w, d] = [(GARDEN.across * GARDEN.wide) / 2 + 0.05, (GARDEN.along * GARDEN.deep) / 2 + 0.05];
	const pegs = [[-w, -d], [0, -d], [w, -d], [w, 0], [w, d], [0, d], [-w, d], [-w, 0]].map(([x, z]) => v3(GARDEN.x + x, ground(GARDEN.x + x, GARDEN.z + z), GARDEN.z + z));
	pegs.forEach((p, i) => {
		const next = pegs[(i + 1) % pegs.length];
		b.stem([p.clone().add(v3(0, -0.08, 0)), p.clone().add(v3(uneven(i, 1) * 0.05, 0.3, uneven(i, 2) * 0.05))], 0.021, 0.015, 'wood', 5);
		b.stem([p.clone().add(v3(0, 0.24, 0)), p.clone().lerp(next, 0.5).add(v3(0, 0.19, 0)), next.clone().add(v3(0, 0.24, 0))], 0.005, 0.005, 'cream', 4);
	});
	return b.build();
}

/** Darkens a furrow's earth by how wet it is at each of its plants, and by what was dug into it. */
export function damp(g: BufferGeometry, wet: readonly number[], fed: boolean): void {
	const uv = g.getAttribute('uv');
	for (let i = 0; i < LENGTHS; i++) {
		const at = ((i + 0.5) / LENGTHS) * EACH - 0.5;
		const k = Math.max(0, Math.min(EACH - 1, Math.floor(at)));
		const t = Math.max(0, Math.min(1, at - k));
		const w = wet[k] + (wet[Math.min(EACH - 1, k + 1)] - wet[k]) * t;
		for (let c = 0; c < LENGTH; c++) uv.setXY(i * LENGTH + c, ...dyed('soil', 0.5 + uneven(i, Math.floor(c / 3)) * 0.9, 0.26 + (fed ? 0.12 : 0) + w * 0.6 + uneven(i + 9, Math.floor(c / 3)) * 0.14 + (c >= LENGTH * 0.36 && c < LENGTH * 0.64 ? 0.12 : 0)));
	}
	uv.needsUpdate = true;
}

/** How big the can is: its height, how far its spout reaches out and up, and how high over its foot its handle is, in metres. */
export const CAN = { high: 0.24, out: 0.33, spout: 0.27, handle: 0.34 };
/** A watering can, its spout toward -z and its handle over it. */
export function can(): BufferGeometry {
	const { handle, high, out, spout } = CAN;
	const b = new Sprout().turned(v3(0, 0, 0), [[0, 0], [0.105, 0], [0.1, high], [0.09, high]], 'iron', 9).turned(v3(0, 0, 0), [[0.09, high], [0.09, high - 0.03], [0, high - 0.03]], 'water', 9, 0.2, 1).turned(v3(0, 0, 0), [[0.107, 0.05], [0.11, 0.06], [0.106, 0.07]], 'rust', 9);
	b.stem([v3(0, 0.05, -0.09), v3(0, 0.12, -0.2), v3(0, spout, -out)], 0.022, 0.013, 'iron', 6);
	b.stem([v3(0, spout, -out), v3(0, spout + 0.02, -out - 0.045)], 0.014, 0.038, 'iron', 7);
	b.stem([v3(0, high - 0.02, 0.095), v3(0, handle, 0.07), v3(0, handle, -0.05), v3(0, high - 0.01, -0.09)], 0.011, 0.011, 'wood', 6);
	return b.build();
}

/** How long a hoe is, and how far up it the hand holds it, in metres. Its blade is toward -z. */
export const HOE = { long: 1.02, held: 0.68 };
/** A hoe, its blade at the origin and its haft up +y. */
export function hoe(): BufferGeometry {
	const b = new Sprout().stem([v3(0, 0.01, 0), v3(0, HOE.long, 0)], 0.015, 0.013, 'wood', 6).stem([v3(0, 0.0, 0), v3(0, 0.08, 0)], 0.021, 0.019, 'iron', 6);
	const [w, d] = [0.075, 0.13];
	const [top, tip] = [0.035, -0.055];
	b.face([v3(-0.03, top, -0.01), v3(0.03, top, -0.01), v3(w, tip, -d), v3(-w, tip, -d)], 'iron', 0.2, 1, false).face([v3(-w, tip - 0.006, -d), v3(w, tip - 0.006, -d), v3(0.03, top - 0.02, -0.01), v3(-0.03, top - 0.02, -0.01)], 'iron', 0.9, 0.1, false).face([v3(-w, tip, -d), v3(w, tip, -d), v3(w, tip - 0.006, -d), v3(-w, tip - 0.006, -d)], 'iron', 1, 1, false);
	return b.build();
}
