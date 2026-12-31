// Ported from Small Magic 2.2.1 src/shape.js (MIT, © 2026 Patch); see apps/chuckrpg/THIRD-PARTY.md.
import { BufferGeometry, CatmullRomCurve3, Float32BufferAttribute, Vector3 } from 'three';

const TAU = Math.PI * 2;

const perm = new Uint8Array(512);
{
	let s = 20261110;
	const p = Array.from({ length: 256 }, (_, i) => i);
	for (let i = 255; i > 0; i--) {
		s = (Math.imul(s, 1664525) + 1013904223) >>> 0;
		const j = s % (i + 1);
		[p[i], p[j]] = [p[j], p[i]];
	}
	for (let i = 0; i < 512; i++) perm[i] = p[i & 255];
}
const fade = (t: number) => t * t * t * (t * (t * 6 - 15) + 10);
const grad = (h: number, x: number, y: number) => (h & 1 ? -x : x) + (h & 2 ? -y : y);

/** Perlin noise, about -1 to 1. */
export function noise(x: number, y: number): number {
	const [X, Y] = [Math.floor(x) & 255, Math.floor(y) & 255];
	x -= Math.floor(x);
	y -= Math.floor(y);
	const [u, v] = [fade(x), fade(y)];
	const a = perm[X] + Y;
	const b = perm[X + 1] + Y;
	const l = (p: number, q: number, t: number) => p + (q - p) * t;
	return l(l(grad(perm[a], x, y), grad(perm[b], x - 1, y), u), l(grad(perm[a + 1], x, y - 1), grad(perm[b + 1], x - 1, y - 1), u), v) * 1.4;
}
const lumps = (x: number, y: number, z: number, s: number) => 0.6 * noise(x + s, y + z * 0.71) + 0.6 * noise(z - s * 1.3, x * 0.83 - y * 0.57 + 5);

interface Roll {
	/** How many sides it has, and how far apart its rings are along the curve, in metres. */
	around?: number;
	every?: number;
	/** How far it is pushed out of true, in metres, and in how many lumps to the metre. */
	rough?: number;
	grain?: number;
	/** How far it is wrung, in turns a metre, and how flat what is wrung is, 0 to 1. */
	twist?: number;
	flat?: number;
}

/** A coil through `points`, `radius` thick, or as thick as that has it so far along, 0 to 1; its ends are shut. */
export function roll(points: Vector3[], radius: number | ((t: number) => number), { around = 6, every = 0.05, rough = 0, grain = 30, twist = 0, flat = 0 }: Roll = {}): BufferGeometry {
	const curve = new CatmullRomCurve3(points, false, 'centripetal');
	const long = curve.getLength();
	const thick = typeof radius === 'function' ? radius : () => radius;
	const n = Math.max(2, Math.round(long / every));
	const stops = [0, ...Array.from({ length: n + 1 }, (_, i) => i / n), 1];
	const [p, t, out, side] = [new Vector3(), new Vector3(), new Vector3(0, 1, 0), new Vector3()];
	curve.getTangentAt(0, t);
	if (Math.abs(t.y) > 0.9) out.set(1, 0, 0);
	const rings = stops.map((u, i) => {
		curve.getPointAt(u, p);
		curve.getTangentAt(u, t);
		out.addScaledVector(t, -out.dot(t)).normalize();
		side.crossVectors(t, out);
		const shut = i === 0 || i === stops.length - 1;
		return Array.from({ length: around }, (_, k) => {
			const a = (k / around) * TAU;
			const on = a + u * long * twist * TAU;
			const r = shut ? 0 : thick(u) * (1 + flat * Math.cos(a * 2));
			const at = p.clone().addScaledVector(out, Math.cos(on) * r).addScaledVector(side, Math.sin(on) * r);
			return rough && !shut ? at.addScaledVector(out, Math.cos(on) * rough * lumps(at.x * grain, at.y * grain, at.z * grain, 3)).addScaledVector(side, Math.sin(on) * rough * lumps(at.x * grain, at.y * grain, at.z * grain, 7)) : at;
		});
	});
	const [position, uv]: number[][] = [[], []];
	for (let i = 0; i + 1 < rings.length; i++)
		for (let k = 0; k < around; k++) {
			const j = (k + 1) % around;
			const corners = [rings[i][k], rings[i][j], rings[i + 1][j], rings[i + 1][k]];
			const over = [[k, i], [k + 1, i], [k + 1, i + 1], [k, i + 1]];
			for (const c of [0, 1, 2, 0, 2, 3]) {
				position.push(...corners[c].toArray());
				uv.push(over[c][0] / around, over[c][1] % 2);
			}
		}
	const g = new BufferGeometry();
	g.setAttribute('position', new Float32BufferAttribute(position, 3));
	g.setAttribute('normal', new Float32BufferAttribute(new Float32Array(position.length), 3));
	g.setAttribute('uv', new Float32BufferAttribute(uv, 2));
	return g;
}
