// Ported from Small Magic 2.2.1 src/meadow/world.js (MIT, © 2026 Patch); see apps/chuckrpg/THIRD-PARTY.md.
import { DataTexture, LinearFilter, RedFormat } from 'three';

/** How many runes there are across and down the sheet, and how many pixels one is. */
export const RUNES = { across: 8, down: 4, cell: 64 } as const;
const [W, H] = [RUNES.across * RUNES.cell, RUNES.down * RUNES.cell];
/** Half a stroke's width and a dot's, in pixels. */
const STROKE = 2.25;
const DOT = 3.2;

function lcg(seed: number): () => number {
	let s = seed >>> 0;
	return () => (s = (Math.imul(s, 1664525) + 1013904223) >>> 0) / 4294967296;
}

type Stroke = [ax: number, ay: number, bx: number, by: number, half: number];

/** The strokes of the 32 runes: each a stave with strokes off it, and sometimes a dot. */
export function strokes(seed = 77): Stroke[] {
	const r = lcg(seed);
	const out: Stroke[] = [];
	for (let k = 0; k < RUNES.across * RUNES.down; k++) {
		const [ox, oy] = [(k % RUNES.across) * RUNES.cell, Math.floor(k / RUNES.across) * RUNES.cell];
		const p = (c: number, row: number): [number, number] => [ox + 20 + c * 12, oy + 10 + row * 11];
		const line = (a: [number, number], b: [number, number]) => out.push([...a, ...b, STROKE]);
		const stave = Math.floor(r() * 3);
		if (r() < 0.85) line(p(stave, 0), p(stave, 4));
		for (let s = 2 + Math.floor(r() * 2); s > 0; s--) {
			const r0 = Math.floor(r() * 4);
			const c1 = (stave + 1 + Math.floor(r() * 2)) % 3;
			const r1 = Math.min(4, Math.max(0, r0 + (r() < 0.5 ? 1 : -1) * (1 + Math.floor(r() * 2))));
			line(p(stave, r0), p(c1, r1));
			if (r() < 0.35) line(p(c1, r1), p(stave, Math.min(4, r1 + 1)));
		}
		if (r() < 0.3) {
			const at = p(Math.floor(r() * 3), Math.floor(r() * 5));
			out.push([...at, ...at, DOT]);
		}
	}
	return out;
}

let inked: Uint8Array | null = null;
/** The runes white on black, a byte a pixel, the first row at the bottom as a texture has it: rune `k` is in column k % 8, row 3 - floor(k / 8). */
export function runes(): Uint8Array {
	if (inked) return inked;
	const px = new Uint8Array(W * H);
	for (const [ax, ay, bx, by, half] of strokes()) {
		const [dx, dy] = [bx - ax, by - ay];
		const long = dx * dx + dy * dy;
		for (let y = Math.max(0, Math.floor(Math.min(ay, by) - half - 1)); y <= Math.min(H - 1, Math.ceil(Math.max(ay, by) + half + 1)); y++)
			for (let x = Math.max(0, Math.floor(Math.min(ax, bx) - half - 1)); x <= Math.min(W - 1, Math.ceil(Math.max(ax, bx) + half + 1)); x++) {
				const [qx, qy] = [x + 0.5 - ax, y + 0.5 - ay];
				const t = long ? Math.min(1, Math.max(0, (qx * dx + qy * dy) / long)) : 0;
				const i = (H - 1 - y) * W + x;
				px[i] = Math.max(px[i], 255 * Math.min(1, Math.max(0, half + 0.5 - Math.hypot(qx - t * dx, qy - t * dy))));
			}
	}
	return (inked = px);
}

/** The same with `cell` pixels to a rune: how much of each is inked, 0 to 1. */
export function drawn(cell: number): Float32Array {
	const [ink, finer, across] = [runes(), RUNES.cell / cell, RUNES.across * cell];
	const out = new Float32Array(across * RUNES.down * cell);
	for (let i = 0; i < ink.length; i++) out[Math.floor(Math.floor(i / W) / finer) * across + Math.floor((i % W) / finer)] += ink[i] / (255 * finer * finer);
	return out;
}

/** As many pixels as a rune of a circle has on the ground: finer strokes would fall between them. */
const COARSE = 16;
let sheet: DataTexture | null = null;
/** The one sheet of them that every circle reads. */
export function runeSheet(): DataTexture {
	if (sheet) return sheet;
	sheet = new DataTexture(Uint8Array.from(drawn(COARSE), (v) => 255 * Math.min(1, v * 2)), RUNES.across * COARSE, RUNES.down * COARSE, RedFormat);
	sheet.minFilter = sheet.magFilter = LinearFilter;
	sheet.needsUpdate = true;
	return sheet;
}
