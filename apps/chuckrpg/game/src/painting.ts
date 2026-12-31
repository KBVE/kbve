import { Vector3, type BufferGeometry, type CanvasTexture } from 'three';
import { Builder, TILE, Tile } from './room';
import { address, fetched } from './unsplash';

/** The paintings there are, by their names at Unsplash, where the museums that have them put them. */
export const PAINTINGS = [
	'photo-1784292204840-6ba8ca964349',
	'photo-1782853711262-a0e7b5d0ad8d',
	'photo-1783766400132-0b64fcda43a6',
	'photo-1712687948458-e8080f3d42a1',
	'photo-1749755417161-4144b9335a7b',
	'photo-1700141376866-203507473cc5',
] as const;
/** A painting's size in texels, and how they lie on their tile: so many across, each in a cell of its own. */
export const ART = { w: 84, h: 126, across: 3, cell: { w: 85, h: 128 } };
/** How large one hangs, as a share of the largest. */
export const SCALES = [1, 0.7] as const;
export const HUNG = PAINTINGS.length * SCALES.length;
/** The largest's frame, and its wood's width and depth at its outer edge and its inner, in metres. */
export const FRAME = { w: 0.56, h: 0.8, rim: 0.055, deep: 0.045, inner: 0.018 };
/** How long after one could not be had it is asked for again, in milliseconds. */
const AGAIN = 10_000;

export const scaled = (which: number) => SCALES[Math.floor(which / PAINTINGS.length) % SCALES.length];
const place = (n: number) => [(n % ART.across) * ART.cell.w, Math.floor(n / ART.across) * ART.cell.h];

function speck(x: number, y: number, seed: number): number {
	let h = Math.imul(x, 0x9e3779b1) ^ Math.imul(y, 0x85ebca6b) ^ Math.imul(seed, 0xc2b2ae35);
	h = Math.imul(h ^ (h >>> 15), 0x2c1b3c6d);
	return ((h ^ (h >>> 13)) >>> 0) / 2 ** 32;
}

/** How far a texel is from a crack in the paint, in texels: the edges between scattered points. */
function crack(x: number, y: number, seed: number): number {
	const wide = 11;
	const [i, j] = [Math.floor(x / wide), Math.floor(y / wide)];
	let [first, second] = [Infinity, Infinity];
	for (let b = j - 1; b <= j + 1; b++)
		for (let a = i - 1; a <= i + 1; a++) {
			const far = Math.hypot((a + speck(a, b, seed)) * wide - x, (b + speck(a, b, seed + 1)) * wide - y);
			if (far < first) [first, second] = [far, first];
			else if (far < second) second = far;
		}
	return second - first;
}

/** An old painting as RGBA: `picture` under brown varnish, cracked, and dark toward its edges. One without a picture is all varnish. */
export function aged(picture: ArrayLike<number> | null, n: number): Uint8ClampedArray<ArrayBuffer> {
	const { w, h } = ART;
	const out = new Uint8ClampedArray(w * h * 4);
	for (let y = 0; y < h; y++)
		for (let x = 0; x < w; x++) {
			const at = (y * w + x) * 4;
			const rim = Math.min(x, y, w - 1 - x, h - 1 - y);
			const split = crack(x, y, n * 4 + 1) < 0.7 && speck(x >> 3, y >> 3, n + 9) > 0.45 ? 0.62 : 1;
			const worn = (0.62 + 0.38 * Math.min(1, rim / 12)) * split * (0.94 + speck(x, y, n + 5) * 0.12);
			const ink = picture ? [0, 1, 2].map((k) => picture[at + k]) : [34, 26, 17];
			[232, 206, 158].forEach((tint, k) => (out[at + k] = (9 + ink[k] * (tint / 255) * 1.12) * worn));
			out[at + 3] = 255;
		}
	return out;
}

/** How often the page's paintings have changed. */
let changes = 0;

/** Paints one on its place on the page. */
function paint(map: CanvasTexture, made: Uint8ClampedArray<ArrayBuffer>, n: number): void {
	const [x, y] = place(n);
	(map.image as HTMLCanvasElement).getContext('2d')!.putImageData(new ImageData(made, ART.w, ART.h), Tile.art * TILE + x, y);
	changes++;
}

/** Fills the page's paintings: each is dark until its picture is here, and stays so where there is no network. */
export function exhibit(map: CanvasTexture): void {
	PAINTINGS.forEach((name, n) => {
		paint(map, aged(null, n), n);
		void hang(map, name, n);
	});
	map.needsUpdate = true;
}

async function hang(map: CanvasTexture, name: string, n: number): Promise<void> {
	for (;;) {
		try {
			const picture = await fetched(address(name, ART.w, ART.h, location.hostname), ART.w, ART.h);
			paint(map, aged(picture, n), n);
			map.needsUpdate = true;
			return;
		} catch {
			await new Promise((go) => setTimeout(go, AGAIN));
		}
	}
}

const held = new Map<number, { canvas: HTMLCanvasElement; drawn: number }>();

/** One by itself, to be looked at closely. */
export function closely(map: CanvasTexture, which: number): { canvas: HTMLCanvasElement; drawn: number } {
	const n = which % PAINTINGS.length;
	let one = held.get(n);
	if (!one) {
		const canvas = document.createElement('canvas');
		[canvas.width, canvas.height] = [ART.w * 2, ART.h * 2];
		held.set(n, (one = { canvas, drawn: -1 }));
	}
	if (one.drawn !== changes) {
		const g = one.canvas.getContext('2d')!;
		const [x, y] = place(n);
		g.imageSmoothingEnabled = false;
		g.drawImage(map.image as HTMLCanvasElement, Tile.art * TILE + x, y, ART.w, ART.h, 0, 0, ART.w * 2, ART.h * 2);
		one.drawn = changes;
	}
	return one;
}

const v = (x: number, y: number, z: number) => new Vector3(x, y, z);

/** The painted side of a canvas about the origin, facing +z. */
function face(b: Builder, which: number, w: number, h: number, z: number): void {
	const [x, y] = place(which % PAINTINGS.length);
	const [along, rise] = [v((w * TILE) / ART.w, 0, 0), v(0, (h * TILE) / ART.h, 0)];
	const from = v(-w / 2, -h / 2, z).addScaledVector(along, -x / TILE).addScaledVector(rise, (y + ART.h) / TILE - 1);
	b.face([v(-w / 2, -h / 2, z), v(w / 2, -h / 2, z), v(w / 2, h / 2, z), v(-w / 2, h / 2, z)], v(0, 0, 1), from, along, rise, Tile.art);
}

/** The size of one's frame and of what is seen of its canvas. */
export function sizes(which: number): { w: number; h: number; rim: number; cw: number; ch: number } {
	const k = scaled(which);
	const [w, h, rim] = [FRAME.w * k, FRAME.h * k, FRAME.rim * (0.4 + 0.6 * k)];
	return { w, h, rim, cw: w - rim * 2, ch: h - rim * 2 };
}

/** A painting in its frame, which stands at the origin with its back at `-FRAME.deep / 2` and looks along +z. */
export function painting(which: number): BufferGeometry {
	const { w, h, cw, ch } = sizes(which);
	const b = new Builder();
	const back = -FRAME.deep / 2;
	const [out, lip, sunk] = [back + FRAME.deep, back + FRAME.inner, back + FRAME.inner * 0.6];
	/** Four corners of a rectangle about the middle, from the low left round. */
	const ring = (x: number, y: number, z: number) => [v(-x / 2, -y / 2, z), v(x / 2, -y / 2, z), v(x / 2, y / 2, z), v(-x / 2, y / 2, z)];
	const rings = [ring(w, h, back), ring(w, h, out), ring(cw, ch, lip), ring(cw, ch, sunk)];
	for (let side = 0; side < 4; side++) {
		const next = (side + 1) % 4;
		const along = rings[0][next].clone().sub(rings[0][side]).normalize();
		for (let i = 0; i + 1 < rings.length; i++) {
			const [p, q, r, s] = [rings[i][side], rings[i][next], rings[i + 1][next], rings[i + 1][side]];
			const across = s.clone().sub(p).addScaledVector(along, -s.clone().sub(p).dot(along)).normalize();
			const facing = along.clone().cross(across);
			// Each from a board of its own, its grain along it.
			const from = p.clone().addScaledVector(across, -0.12 * (side + i * 4) - 0.02).addScaledVector(along, -0.06);
			b.face([p, q, r, s], facing, from, across.clone().multiplyScalar(1.6), along.clone().multiplyScalar(1.6), Tile.timber);
		}
	}
	face(b, which, cw, ch, sunk);
	return b.build().translate(0, h / 2, 0);
}

/** A canvas out of its frame, about its middle, with a bare back. */
export function canvas(which: number): { shape: BufferGeometry; half: Vector3 } {
	const { cw, ch } = sizes(which);
	const b = new Builder();
	const half = v(cw / 2, ch / 2, 0.006);
	face(b, which, cw, ch, half.z);
	const [X, Y, Z] = [v(cw, 0, 0), v(0, ch, 0), v(0, 0, half.z * 2)];
	const low = half.clone().negate();
	const quad = (at: Vector3, along: Vector3, rise: Vector3, facing: Vector3) => b.face([at, at.clone().add(along), at.clone().add(along).add(rise), at.clone().add(rise)], facing, at, v(2, 0, 0).applyAxisAngle(v(0, 1, 0), along === Z ? -Math.PI / 2 : 0), rise.clone().setLength(2), Tile.timber);
	quad(low, X, Y, v(0, 0, -1));
	for (const x of [-1, 1]) quad(v((x * cw) / 2, low.y, low.z), Z, Y, v(x, 0, 0));
	for (const y of [-1, 1]) quad(v(low.x, (y * ch) / 2, low.z), X, Z, v(0, y, 0));
	return { shape: b.build(), half };
}
