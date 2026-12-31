/** What tells one person from another: the one head we have, bent and painted anew. */
import { BufferAttribute, CanvasTexture, type BufferGeometry, type Texture } from 'three';
import { dice } from './dungeon';
import type { Anatomy } from './sever';

type Colour = readonly [number, number, number];

export const HAIRS = { chestnut: [74, 38, 31], black: [30, 26, 26], brown: [86, 60, 40], fair: [168, 126, 74], red: [142, 60, 26], grey: [134, 130, 124] } as const satisfies Record<string, Colour>;
/** How much of each colour a skin keeps. */
export const SKINS = { pale: [1.06, 1.07, 1.08], fair: [1, 1, 1], ruddy: [0.99, 0.92, 0.88], olive: [0.84, 0.8, 0.72], brown: [0.62, 0.53, 0.47], dark: [0.42, 0.34, 0.3] } as const satisfies Record<string, Colour>;
/** How hair is cut and beards are, as `hair.glb` names them. */
export type Cut = 'bun' | 'updo' | 'braids' | 'tail' | 'bob' | 'long' | 'shaggy' | 'swept' | 'cropped';
export type Beard = 'curly' | 'full' | 'goatee' | 'moustache';

/** What of a face can be more or less than it is, mostly from -1 to 1. */
export interface Face {
	jaw?: number;
	chin?: number;
	nose?: number;
	/** How wide the nose is. */
	nostrils?: number;
	cheeks?: number;
	brow?: number;
	mouth?: number;
}

export interface Look {
	hair: keyof typeof HAIRS;
	cut: Cut;
	skin: keyof typeof SKINS;
	/** How much of a beard is on the skin, 0 to 1: a third is stubble. */
	beard?: number;
	/** The beard that stands off it. */
	grows?: Beard;
	/** How red the lips are, 0 to 1. */
	lips?: number;
	face: Face;
	/** How tall they are, and how broad for it, to the one body we have. */
	tall?: number;
	broad?: number;
}

/** One pull on the head as it stands at rest, in metres: how far what is at `at` goes, and how far off that is no longer felt. */
type Pull = { at: Colour; reach: number; to: Colour };
const PULLS: Record<keyof Face, readonly Pull[]> = {
	jaw: [{ at: [0.055, 1.128, -0.035], reach: 0.036, to: [0.009, -0.002, 0] }],
	chin: [{ at: [0, 1.108, 0.012], reach: 0.028, to: [0, -0.009, 0.005] }],
	nose: [{ at: [0, 1.207, 0.044], reach: 0.017, to: [0, -0.004, 0.009] }],
	nostrils: [{ at: [0.012, 1.2, 0.03], reach: 0.012, to: [0.005, 0, 0] }],
	cheeks: [{ at: [0.056, 1.19, 0], reach: 0.03, to: [0.008, 0, 0.003] }],
	brow: [{ at: [0.034, 1.281, 0.014], reach: 0.022, to: [0, -0.003, 0.006] }],
	mouth: [{ at: [0.026, 1.164, 0.008], reach: 0.014, to: [0.006, 0, 0] }],
};
/** Lower than this is no head, and further out an arm. */
const NECK = 1.04;
const SIDE = 0.15;
/** Where on the page, 1024 by 512, each part of the head is painted. */
export const CELLS = { face: [0, 256, 256, 256], skull: [512, 256, 256, 256], eye: [256, 448, 64, 64] } as const;
const within = ([x, y, w, h]: readonly [number, number, number, number], u: number, v: number) => u >= x && u < x + w && v >= y && v < y + h;
/** How finely `hair.glb` says how thick hair stands over the face's cell and then the skull's, on a side. */
const FELT = 64;
/** The part of the head's picture that the face's cell shows. */
const FACE = { u: [0.27, 0.73], v: [0.17, 0.76] } as const;

const smooth = (a: number, b: number, v: number) => {
	const t = Math.min(1, Math.max(0, (v - a) / (b - a)));
	return t * t * (3 - 2 * t);
};
const luma = (r: number, g: number, b: number) => 0.3 * r + 0.59 * g + 0.11 * b;

/** Where the corners of a head, or of what grows on it, are once it has this look. */
export function shaped(g: BufferGeometry, look: Look): BufferAttribute {
	const from = g.getAttribute('position');
	const out = Float32Array.from({ length: from.count * 3 }, (_, i) => from.getComponent(Math.floor(i / 3), i % 3));
	const pulls = (Object.entries(look.face) as [keyof Face, number][]).flatMap(([name, much]) => PULLS[name].map((p) => ({ ...p, much })));
	for (let i = 0; i < out.length; i += 3) {
		const [px, py, pz] = [out[i], out[i + 1], out[i + 2]];
		if (py < NECK || Math.abs(px) > SIDE) continue;
		for (const { at, reach, to, much } of pulls) {
			for (const side of at[0] ? [1, -1] : [1]) {
				const near = ((px - at[0] * side) ** 2 + (py - at[1]) ** 2 + (pz - at[2]) ** 2) / reach ** 2;
				if (near > 6) continue;
				const k = Math.exp(-near) * much;
				out[i] += to[0] * side * k;
				out[i + 1] += to[1] * k;
				out[i + 2] += to[2] * k;
			}
		}
	}
	return new BufferAttribute(out, 3);
}

/** How thick a beard grows at a place on the head's picture, 0 to 1. */
export function bearded(u: number, v: number): number {
	const aside = Math.abs(u - 0.497);
	if ((aside / 0.09) ** 2 + ((v - 0.587) / 0.034) ** 2 < 1) return 0;
	const lip = smooth(0.09, 0.07, aside) * smooth(0.528, 0.545, v) * smooth(0.6, 0.57, v);
	// Its upper edge runs from the corner of the mouth to before the ear.
	const top = 0.6 - 0.42 * Math.max(0, aside - 0.07);
	const cheek = smooth(top - 0.015, top + 0.03, v) * smooth(0.74, 0.67, v + aside * 0.18) * smooth(0.36, 0.31, aside);
	return Math.max(lip, cheek);
}

/** The page of the body's picture, `data` of it 1024 by 512, painted for this look; `roots` is how thick what grows on it stands over the head, each a byte to a spot. */
export function painted(data: Uint8ClampedArray, look: Look, width = 1024, roots: readonly Uint8Array[] = []): void {
	const [hair, skin] = [HAIRS[look.hair], SKINS[look.skin]];
	const { beard = 0, lips = 0.35 } = look;
	let seed = 7;
	for (let i = 0; i < data.length; i += 4) {
		const [x, y] = [(i / 4) % width, Math.floor(i / 4 / width)];
		let [r, g, b] = [data[i], data[i + 1], data[i + 2]];
		if (within(CELLS.eye, x, y) || (x >= 768 && y >= 256) || !data[i + 3]) continue;
		const [inFace, inSkull] = [within(CELLS.face, x, y), within(CELLS.skull, x, y)];
		const [most, least] = [Math.max(r, g, b), Math.min(r, g, b)];
		// All that is grey is cloth, and all that is blue.
		if (!inFace && (most - least <= most * 0.13 || b > r)) continue;
		const [u, v] = inFace ? [FACE.u[0] + ((x + 0.5) / 256) * (FACE.u[1] - FACE.u[0]), FACE.v[0] + ((y - 255.5) / 256) * (FACE.v[1] - FACE.v[0])] : [(x - 511.5) / 256, (y - 255.5) / 256];
		let grown = 0;
		const light = luma(r, g, b);
		if (inFace || inSkull) {
			// Brows are painted on, over the eyes, and are the only dark there.
			if (v < 0.355 && !(inSkull && v < 0.1 && Math.abs(u - 0.5) > 0.36)) grown = smooth(145, 75, light);
			// Lips are redder than they are green, beyond what skin is.
			const red = smooth(1.5, 1.95, r / g) * smooth(0.12, 0.1, Math.abs(u - 0.497)) * smooth(0.53, 0.56, v) * smooth(0.64, 0.62, v);
			const pale = red * (1 - lips);
			[r, g, b] = [r + (light * 1.32 - r) * pale, g + (light * 0.9 - g) * pale, b + (light * 0.8 - b) * pale];
		}
		let under = 0;
		if (inFace || inSkull) {
			const spot = Math.floor(((y - 256) / 256) * FELT) * FELT + Math.floor(((x - (inFace ? 0 : 512)) / 256) * FELT) + (inFace ? 0 : FELT * FELT);
			for (const r of roots) under = Math.max(under, r[spot] / 255);
		}
		seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
		const grain = seed / 2 ** 32;
		const own = [r * skin[0], g * skin[1], b * skin[2]];
		const full = Math.max(under * 0.85, beard && (inFace || inSkull) ? bearded(u, v) * Math.min(1, beard * (0.75 + grain * 0.5)) : 0);
		for (let j = 0; j < 3; j++) {
			const root = own[j] + (hair[j] * 0.85 - own[j]) * grown;
			data[i + j] = root + (hair[j] * (0.6 + grain * 0.5) - root) * full;
		}
	}
}

/** The skin's picture for this look. */
export function page(skin: Texture, look: Look, roots: readonly Uint8Array[] = []): Texture {
	const image = skin.image as ImageBitmap;
	const canvas = document.createElement('canvas');
	[canvas.width, canvas.height] = [image.width, image.height];
	const g = canvas.getContext('2d', { willReadFrequently: true })!;
	g.drawImage(image, 0, 0);
	const all = g.getImageData(0, 0, image.width, image.height);
	painted(all.data, look, image.width, roots);
	g.putImageData(all, 0, 0);
	const out = new CanvasTexture(canvas);
	out.flipY = skin.flipY;
	[out.wrapS, out.wrapT] = [skin.wrapS, skin.wrapT];
	return out;
}

/** Someone's own skin, and their body and its shadow, cut as everyone's are. */
export interface Seeming {
	/** How many times as broad, tall and deep as the one body. */
	size?: Colour;
	skin: Texture;
	body: Anatomy;
	look?: Look;
	outline: Anatomy;
}

export function sized({ tall = 1, broad = 1 }: Look): Colour {
	return [tall * broad, tall, tall * broad];
}

export function seeming(of: Seeming, look: Look, roots: readonly Uint8Array[]): Seeming {
	return { size: sized(look), skin: page(of.skin, look, roots), body: of.body.reshaped((g) => shaped(g, look)), look, outline: of.outline.reshaped((g) => shaped(g, look)) };
}

/** How many faces strangers have between them, and those who are the player's friends. */
export const STRANGERS = 8;
export const FRIENDS = 4;

/** Hair and skin that go together. */
const PAIRS = [['black', 'brown'], ['brown', 'fair'], ['chestnut', 'olive'], ['red', 'pale'], ['black', 'dark'], ['grey', 'ruddy'], ['fair', 'fair']] as const satisfies [keyof typeof HAIRS, keyof typeof SKINS][];

/** The `n`th of those looks, each unlike the ones beside it. */
export function stranger(n: number): Look {
	const roll = dice(n * 7919 + 17);
	const pick = <T>(from: readonly T[]) => from[n % from.length];
	const [hair, skin] = pick(PAIRS);
	const some = (most: number) => (roll(201) / 100 - 1) * most;
	const man = pick([true, false, true, false, true]);
	const cut = man ? (['swept', 'cropped', 'shaggy'] as const)[roll(3)] : (['bun', 'long', 'bob', 'tail', 'braids', 'updo'] as const)[roll(6)];
	const face: Face = { jaw: some(1.2), chin: some(1), nose: some(1.2), nostrils: some(1), cheeks: some(1.2), brow: some(1), mouth: some(1) };
	return {
		hair,
		cut,
		skin,
		beard: man ? pick([0.6, 0, 0.35, 0.5]) : 0,
		grows: man ? pick<Beard | undefined>(['curly', 'goatee', undefined, 'full']) : undefined,
		lips: man ? 0.1 : 0.5,
		face,
		tall: (man ? 1.035 : 0.975) + some(0.035),
		broad: 1.01 + some(0.045),
	};
}

/** Which of `many` looks someone has: the same whenever and wherever they are met. */
export function lookOf(id: string, many: number): number {
	let seed = 0x9e3779b9;
	for (const c of id) seed = Math.imul(seed ^ c.charCodeAt(0), 0x01000193);
	return dice(seed)(many);
}
