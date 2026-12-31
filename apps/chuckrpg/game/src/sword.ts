import { BufferAttribute, BufferGeometry, CanvasTexture, Vector3 } from 'three';

/** Half the thickness of the handle. */
export const HANDLE = 0.016;
/** How far the blade leans from the thumb toward the knuckles: a handle lies across the palm at a slant, so the wrist stays straight. */
export const SLANT = 0.42;
/** How far up its handle the hand is, so that the first finger is under the bar, in metres. */
export const CHOKE = 0.014;
/** Where the blade starts and ends along +Y. */
export const EDGE = [0.066, 0.69];
const PAGE = 128;

interface Patch {
	x: number;
	y: number;
	w: number;
	h: number;
}
const BLADE: Patch = { x: 0, y: 0, w: 32, h: 128 };
const LEATHER: Patch = { x: 32, y: 0, w: 64, h: 64 };
const BRASS: Patch = { x: 32, y: 64, w: 64, h: 64 };

export function swordPage(): CanvasTexture {
	const canvas = document.createElement('canvas');
	canvas.width = canvas.height = PAGE;
	const g = canvas.getContext('2d')!;
	let seed = 11;
	const random = () => (seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0) / 2 ** 32;
	const dot = (x: number, y: number, rgb: number[], k: number) => {
		g.fillStyle = `rgb(${rgb.map((v) => Math.max(0, Math.min(255, v * k)) | 0).join()})`;
		g.fillRect(x, y, 1, 1);
	};
	for (let y = 0; y < BLADE.h; y++)
		for (let x = 0; x < BLADE.w; x++) {
			const off = Math.abs(x + 0.5 - BLADE.w / 2) / (BLADE.w / 2);
			// Ground edges are bright, the groove down the middle is dark with a lit lip.
			const groove = y > 34 && off < 0.22;
			const k = off > 0.78 ? 1.25 : groove ? 0.62 : off < 0.3 && y > 34 ? 1.15 : 0.95;
			dot(BLADE.x + x, BLADE.y + y, [168, 176, 190], k * (0.95 + random() * 0.1));
		}
	for (let i = 0; i < 14; i++) {
		const x = random() < 0.5 ? (random() * 3) | 0 : BLADE.w - 1 - ((random() * 3) | 0);
		dot(BLADE.x + x, (random() * BLADE.h) | 0, [90, 92, 100], 1);
	}
	for (let y = 0; y < LEATHER.h; y++)
		for (let x = 0; x < LEATHER.w; x++) {
			const strap = (y + x / 4) % 16;
			dot(LEATHER.x + x, LEATHER.y + y, [96, 56, 34], (strap < 2 ? 0.4 : strap < 4 ? 1.3 : 1) * (0.88 + random() * 0.24));
		}
	for (let y = 0; y < BRASS.h; y++) for (let x = 0; x < BRASS.w; x++) dot(BRASS.x + x, BRASS.y + y, [158, 122, 66], 0.85 + random() * 0.25);
	return new CanvasTexture(canvas);
}

/** Skins rings of points into flat-shaded faces. Each ring runs the same way round, seen from its far end. */
class Loft {
	private position: number[] = [];
	private normal: number[] = [];
	private uv: number[] = [];

	private face(corners: Vector3[], uvs: [number, number][], patch: Patch): void {
		const [a, b, c, d] = corners;
		const n = c.clone().sub(a).cross(d.clone().sub(b)).normalize();
		for (const i of [0, 1, 2, 0, 2, 3]) {
			this.position.push(...corners[i].toArray());
			this.normal.push(n.x, n.y, n.z);
			const [u, v] = uvs[i].map((t) => Math.min(1, Math.max(0, t)));
			this.uv.push((patch.x + 0.5 + u * (patch.w - 1)) / PAGE, 1 - (patch.y + 0.5 + (1 - v) * (patch.h - 1)) / PAGE);
		}
	}

	/** `across` gives a corner's place over the patch; left out, the patch wraps round the ring. */
	rings(rings: Vector3[][], patch: Patch, across?: (p: Vector3, ring: number) => number): this {
		const sides = rings[0].length;
		for (let r = 0; r + 1 < rings.length; r++)
			for (let i = 0; i < sides; i++) {
				const j = (i + 1) % sides;
				const at = [rings[r][i], rings[r][j], rings[r + 1][j], rings[r + 1][i]];
				const u = across ? [across(at[0], r), across(at[1], r), across(at[2], r + 1), across(at[3], r + 1)] : [i, i + 1, i + 1, i].map((k) => k / sides);
				const v = [r, r, r + 1, r + 1].map((k) => k / (rings.length - 1));
				this.face(at, u.map((e, k) => [e, v[k]]), patch);
			}
		return this;
	}

	build(): BufferGeometry {
		const g = new BufferGeometry();
		g.setAttribute('position', new BufferAttribute(Float32Array.from(this.position), 3));
		g.setAttribute('normal', new BufferAttribute(Float32Array.from(this.normal), 3));
		g.setAttribute('uv', new BufferAttribute(Float32Array.from(this.uv), 2));
		return g;
	}
}

/** A round of `sides` at height `y`. */
const round = (y: number, r: number, sides = 8, flat = 1) =>
	Array.from({ length: sides }, (_, i) => {
		const a = (-(i + 0.5) / sides) * Math.PI * 2;
		return new Vector3(Math.cos(a) * r * flat, y, Math.sin(a) * r);
	});

/** A sword with its grip's middle at the origin, the blade up +Y and its edges along Z. */
export function sword(): BufferGeometry {
	const blade = (y: number, half: number, thick: number) =>
		[[0, 1], [1, 0.45], [1, -0.45], [0, -1], [-1, -0.45], [-1, 0.45]].map(([x, z]) => new Vector3(x * thick, y, z * half));
	const widths = [0.027, 0.0264, 0.0258, 0.0252, 0.0246, 0.024, 0.0232, 0.0224, 0.019, 0.0005];
	const heights = [0.066, 0.135, 0.205, 0.275, 0.345, 0.415, 0.485, 0.555, 0.62, 0.69];
	const bar = (z: number, x: number, y: number) => [[-1, -1], [1, -1], [1, 1], [-1, 1]].map(([i, j]) => new Vector3(i * x, 0.06 + j * y, z));
	const caps = (rings: Vector3[][]) => {
		const middle = (ring: Vector3[]) => ring.map(() => ring.reduce((s, p) => s.add(p), new Vector3()).divideScalar(ring.length));
		return [middle(rings[0]), ...rings, middle(rings[rings.length - 1])];
	};
	return new Loft()
		.rings(heights.map((y, i) => blade(y, widths[i], i > 7 ? 0.0025 : 0.004)), BLADE, (p, r) => 0.5 + p.z / widths[r] / 2)
		.rings([-0.06, -0.03, 0, 0.03, 0.054].map((y, i) => round(y, HANDLE * [0.92, 1.04, 1.08, 1, 0.92][i])), LEATHER)
		.rings(caps([round(-0.104, 0.011), round(-0.097, 0.02), round(-0.081, 0.024), round(-0.067, 0.02), round(-0.058, 0.0155)]), BRASS)
		.rings(caps([bar(-0.092, 0.009, 0.0095), bar(-0.08, 0.0085, 0.0085), bar(-0.068, 0.0055, 0.0055), bar(-0.026, 0.01, 0.0075), bar(0, 0.0165, 0.0095), bar(0.026, 0.01, 0.0075), bar(0.068, 0.0055, 0.0055), bar(0.08, 0.0085, 0.0085), bar(0.092, 0.009, 0.0095)]), BRASS)
		.build();
}
