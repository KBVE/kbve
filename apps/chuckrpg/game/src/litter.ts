import { BufferAttribute, BufferGeometry, Vector3 } from 'three';
import { broken } from './boulders';
import { chance } from './masonry';
import { axes, crag, owned } from './outcrop';
import { stain } from './stain';
import type { Vein } from './vein';
import { height } from './valley';

/** Stones about each outcrop: how many, how far out from its foot, and how large, in metres. */
const LOOSE = { many: 11, off: [0.02, 0.3], size: [0.05, 0.24] } as const;
/** Those that broke off a boulder as it came down, which lie behind it and beside it. */
const BROKEN = { many: 6, off: [0.05, 0.7], size: [0.22, 0.5] } as const;
/** The ledge either side of one in a wall: how far it runs, how far back it goes by its end and how far its top reaches into the slope, and how far apart its corners are, in metres. */
const LEDGE = { long: 2.6, back: 1.1, into: 2.6, cell: 0.13, rows: 12, cap: 6 } as const;
/** The largest that lies before the face, where the player stands. */
const UNDERFOOT = 0.09;

/** The rock that runs on from one in a wall to a `side`, lower by steps and further back, until the slope is over it. */
function ledge(v: Vein, side: 1 | -1, position: number[], facing: number[], own: number[], stains: number[]): void {
	const { right, out } = axes(v);
	const [from, to, , self] = owned(1, v).array;
	const { long, back, into, cell, rows, cap } = LEDGE;
	const [cols, wide] = [Math.round(long / cell), rows + cap + 1];
	const at: Vector3[] = [];
	const put = (u: number, z: number) => new Vector3(v.x, 0, v.z).addScaledVector(right, u).addScaledVector(out, z);
	for (let i = 0; i <= cols; i++) {
		const t = i / cols;
		const u = side * (v.w / 2 - 0.3 + t * long);
		const step = Math.floor(t * 4 + 0.6 * chance(v.salt, Math.floor(t * 4), 670 + side)) / 4;
		const lead = v.d / 2 - 0.22 - back * (0.35 * t + 0.65 * step);
		const foot = put(u, lead);
		foot.y = height(foot.x, foot.z);
		const rise = v.high * 0.92 * (1 - 0.45 * t - 0.55 * step) * (0.85 + 0.3 * chance(v.salt, Math.floor(t * 7), 674 + side)) - 0.25 * t;
		const top = Math.max(foot.y - 0.3, Math.min(v.foot + v.high, foot.y + rise));
		for (let j = 0; j <= rows; j++) {
			const h = foot.y - 0.8 + (j / rows) * (top - foot.y + 0.8);
			const p = put(u, lead + 1.5 * crag(v, u, h - v.foot) - 0.14 * Math.max(0, h - foot.y));
			at.push(p.setY(h));
		}
		const rim = at[at.length - 1];
		const end = put(u, lead - into);
		end.y = Math.min(top + 0.25, height(end.x, end.z) - 0.25);
		for (let j = 1; j <= cap; j++) {
			const p = rim.clone().lerp(end, j / cap);
			p.y += j < cap ? 0.6 * crag(v, u, j * 0.4 + 3) : 0;
			at.push(p);
		}
	}
	const normals = at.map(() => new Vector3());
	const faces: [number, number, number][] = [];
	for (let i = 0; i < cols; i++)
		for (let j = 0; j < wide - 1; j++) {
			const [a, b, c, d] = [i * wide + j, (i + 1) * wide + j, (i + 1) * wide + j + 1, i * wide + j + 1];
			faces.push(...((side > 0 ? [[a, b, c], [a, c, d]] : [[a, c, b], [a, d, c]]) as [number, number, number][]));
		}
	for (const f of faces) {
		const n = at[f[1]].clone().sub(at[f[0]]).cross(at[f[2]].clone().sub(at[f[0]]));
		for (const k of f) normals[k].add(n);
	}
	normals.forEach((n) => n.normalize());
	for (const f of faces)
		for (const k of f) {
			position.push(...at[k].toArray());
			facing.push(...normals[k].toArray());
			own.push(from, to, v.foot, self);
			stains.push(...stain(v, at[k]));
		}
}

/** The stones that have come off the outcrops and lie half sunk about them. */
export function litter(veins: readonly Vein[]): BufferGeometry {
	const [position, facing, own, stains]: number[][] = [[], [], [], []];
	const shapes = [0, 1, 2, 3, 4].map((n) => broken(n, 1).toNonIndexed().getAttribute('position'));
	for (const v of veins) {
		const { right, out } = axes(v);
		const [from, to] = owned(1, v).array;
		if (v.walled) for (const side of [-1, 1] as const) ledge(v, side, position, facing, own, stains);
		for (let n = 0; n < LOOSE.many + (v.fallen ? BROKEN.many : 0); n++) {
			const [some, first] = n < LOOSE.many ? [LOOSE, 0] : [BROKEN, LOOSE.many];
			const roll = (k: number) => chance(v.salt, n, 640 + k);
			const way = first ? 1.35 + ((n - first + 0.8 * roll(0)) / some.many) * (Math.PI * 2 - 2.7) : ((n + 0.8 * roll(0)) / some.many) * Math.PI * 2;
			const [s, c] = [Math.sin(way), Math.cos(way)];
			const size = Math.min(c > 0.45 ? UNDERFOOT : 1, some.size[0] + (some.size[1] - some.size[0]) * roll(1) ** 1.6);
			const rim = 1 / Math.max(Math.abs(s) / (v.w / 2), Math.abs(c) / (v.d / 2));
			const far = rim + size * 0.3 + some.off[0] + (some.off[1] - some.off[0]) * roll(2);
			const at = new Vector3(v.x, 0, v.z).addScaledVector(right, s * far).addScaledVector(out, c * far);
			at.y = height(at.x, at.z) + size * 0.12;
			const [turn, flat] = [roll(3) * 6.3, 0.62 + 0.3 * roll(4)];
			const shape = shapes[Math.floor(roll(5) * shapes.length)];
			const corner = (i: number) => new Vector3().fromBufferAttribute(shape, i).multiply(new Vector3(1.15, flat, 0.95)).applyAxisAngle(UP, turn).multiplyScalar(size);
			for (let i = 0; i < shape.count; i += 3) {
				const three = [corner(i), corner(i + 1), corner(i + 2)];
				const normal = three[1].clone().sub(three[0]).cross(three[2].clone().sub(three[0])).normalize();
				for (const p of three) {
					position.push(...p.add(at).toArray());
					facing.push(...normal.toArray());
					own.push(from, to, at.y, roll(6));
					stains.push(...stain(v, p));
				}
			}
		}
	}
	return new BufferGeometry()
		.setAttribute('position', new BufferAttribute(new Float32Array(position), 3))
		.setAttribute('normal', new BufferAttribute(new Float32Array(facing), 3))
		.setAttribute('aOwn', new BufferAttribute(new Float32Array(own), 4))
		.setAttribute('aStain', new BufferAttribute(new Float32Array(stains), 4));
}

const UP = new Vector3(0, 1, 0);
