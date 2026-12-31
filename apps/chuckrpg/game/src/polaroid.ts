import { CanvasTexture } from 'three';
import { address, fetched } from './unsplash';

/** The photographs there are, by their names at Unsplash: places and things, and nobody who could be known. */
export const PRINTS = [
	'photo-1476370648495-3533f64427a2',
	'photo-1448375240586-882707db888b',
	'photo-1505672678657-cc7037095e60',
	'photo-1538439907460-1596cafd4eff',
	'photo-1590880449155-b54f958ce314',
	'photo-1610429559733-a222e865f34a',
	'photo-1685110191139-eb2caaac220d',
	'photo-1692095296815-943c0e214cd0',
	'photo-1689890076926-afb4add0bc86',
] as const;

/** A print's size in texels, and where its picture is: as far from the top as from the sides. */
export const CARD = { w: 176, h: 212, edge: 13, side: 150 };
/** How long after a picture could not be had it is asked for again, in milliseconds. */
const AGAIN = 10_000;
/** How many rows of one are worked out a frame, for it is too much for a single one. */
const ROWS = 16;

function speck(x: number, y: number, seed: number): number {
	let h = Math.imul(x, 0x9e3779b1) ^ Math.imul(y, 0x85ebca6b) ^ Math.imul(seed, 0xc2b2ae35);
	h = Math.imul(h ^ (h >>> 15), 0x2c1b3c6d);
	h = Math.imul(h ^ (h >>> 12), 0x297a2d39);
	return ((h ^ (h >>> 15)) >>> 0) / 2 ** 32;
}

/** Smooth noise from 0 to 1. */
function blot(x: number, y: number, seed: number): number {
	const i = Math.floor(x);
	const j = Math.floor(y);
	const u = (x - i) ** 2 * (3 - 2 * (x - i));
	const v = (y - j) ** 2 * (3 - 2 * (y - j));
	return (speck(i, j, seed) * (1 - u) + speck(i + 1, j, seed) * u) * (1 - v) + (speck(i, j + 1, seed) * (1 - u) + speck(i + 1, j + 1, seed) * u) * v;
}

const ramp = (from: number, to: number, x: number) => Math.min(1, Math.max(0, (x - from) / (to - from)));

/** Blots of about `wide` texels with ragged edges. Its layers lie askew to each other, or they would look square. */
const ragged = (x: number, y: number, wide: number, seed: number) =>
	blot(x / wide, y / wide, seed) * 0.5 + blot((x * 0.8 + y * 0.6) / (wide * 0.47), (y * 0.8 - x * 0.6) / (wide * 0.47), seed + 1) * 0.32 + blot((x * 0.6 - y * 0.8) / (wide * 0.2), (y * 0.6 + x * 0.8) / (wide * 0.2), seed + 2) * 0.18;

/** An old print as RGBA: `photo`, the picture's own, gone black and white and faded in stained paper. One without a picture never came out. */
export function develop(photo: ArrayLike<number> | null, print: number): Uint8ClampedArray<ArrayBuffer> {
	const work = rows(photo, print);
	for (;;) {
		const { done, value } = work.next();
		if (done) return value;
	}
}

/** The same, some rows at a time. */
function* rows(photo: ArrayLike<number> | null, print: number): Generator<void, Uint8ClampedArray<ArrayBuffer>> {
	const { w, h, edge, side } = CARD;
	const out = new Uint8ClampedArray(w * h * 4);
	const seed = print * 16 + 1;
	const scratch = 20 + speck(1, 2, seed) * (side - 40);
	for (let y = 0; y < h; y++) {
		if (y % ROWS === ROWS - 1) yield;
		for (let x = 0; x < w; x++) {
			const [px, py] = [x - edge, y - edge];
			const stain = ragged(x, y, 40, seed);
			const grain = speck(x, y, seed + 3) - 0.5;
			let ink: number[];
			if (px >= 0 && py >= 0 && px < side && py < side) {
				const at = (py * side + px) * 4;
				const seen = photo ? ramp(12, 235, photo[at] * 0.3 + photo[at + 1] * 0.59 + photo[at + 2] * 0.11) : 0.05 + stain * 0.12;
				const off = Math.hypot(px / side - 0.5, py / side - 0.5);
				let light = seen * (1.08 - off * 0.55) * (0.78 + stain * 0.4) + grain * 0.09;
				// It has come off along a scratch, and faded where damp got in.
				if (Math.abs(px - scratch - Math.sin(py * 0.07) * 2) < 0.7 && blot(1, py / 16, seed + 4) > 0.5) light += 0.22;
				light += ramp(0.66, 0.85, stain) * 0.2;
				ink = [30 + light * 182, 27 + light * 172, 24 + light * 150];
			} else {
				const rim = Math.min(x, y, w - 1 - x, h - 1 - y);
				const worn = (0.84 + stain * 0.26 + grain * 0.07) * (0.72 + 0.28 * ramp(0, 5, rim + stain * 3));
				const fox = ramp(0.56, 0.74, ragged(x + 90, y, 22, seed + 5)) * 0.45;
				ink = [214 * worn, 203 * worn * (1 - fox * 0.3), 178 * worn * (1 - fox * 0.7)];
			}
			const to = (y * w + x) * 4;
			out[to] = ink[0];
			out[to + 1] = ink[1];
			out[to + 2] = ink[2];
			out[to + 3] = 255;
		}
	}
	return out;
}

interface Sheet {
	canvas: HTMLCanvasElement;
	map: CanvasTexture;
	/** How many times it has been drawn, for what must know that it changed. */
	drawn: number;
	/** When to ask for its picture, or never once it has it. */
	asks: number;
}

/** The prints that have been found: each is dark until its picture is here, and stays so where there is no network. */
export class Polaroids {
	private readonly sheets = new Map<number, Sheet>();
	/** One that never came out, made once, and what is seen of each that this page has no photograph for. */
	private readonly blank = develop(null, 0);
	private none: Sheet | null = null;

	of(print: number): Sheet {
		let sheet = this.sheets.get(print);
		if (!Object.hasOwn(PRINTS, print)) return (this.none ??= this.sheet());
		if (!sheet) this.sheets.set(print, (sheet = this.sheet()));
		if (performance.now() >= sheet.asks) void this.ask(sheet, print);
		return sheet;
	}

	/** Lets go of one that is seen no more. It is made anew if it is asked for again. */
	frees(print: number): void {
		this.sheets.get(print)?.map.dispose();
		this.sheets.delete(print);
	}

	private sheet(): Sheet {
		const canvas = document.createElement('canvas');
		[canvas.width, canvas.height] = [CARD.w, CARD.h];
		const sheet = { canvas, map: new CanvasTexture(canvas), drawn: 0, asks: 0 };
		this.draw(sheet, this.blank);
		return sheet;
	}

	private async ask(sheet: Sheet, print: number): Promise<void> {
		sheet.asks = Infinity;
		try {
			const work = rows(await fetched(address(PRINTS[print], CARD.side, CARD.side, location.hostname), CARD.side, CARD.side), print);
			for (;;) {
				const { done, value } = work.next();
				if (done) return this.draw(sheet, value);
				await new Promise(requestAnimationFrame);
			}
		} catch {
			sheet.asks = performance.now() + AGAIN;
		}
	}

	private draw(sheet: Sheet, made: Uint8ClampedArray<ArrayBuffer>): void {
		sheet.canvas.getContext('2d')!.putImageData(new ImageData(made, CARD.w, CARD.h), 0, 0);
		sheet.map.needsUpdate = true;
		sheet.drawn++;
	}
}
