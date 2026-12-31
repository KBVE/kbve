import { describe, expect, it, vi } from 'vitest';
import { haul } from './loot';
import { Pack, PHOTO, printed } from './pack';
import { CARD, PRINTS, Polaroids, develop } from './polaroid';
import { address } from './unsplash';
import { Warren } from './warren';

const { w, h, edge, side } = CARD;
/** Half black and half a strong red. */
const photo = Uint8ClampedArray.from({ length: side * side * 4 }, (_, i) => (i % 4 === 3 ? 255 : (i >> 2) % side < side / 2 ? 0 : i % 4 ? 40 : 250));
const mean = (of: Uint8ClampedArray, x0: number, x1: number, k: number) => {
	let [sum, n] = [0, 0];
	for (let y = edge + 20; y < edge + side - 20; y++) for (let x = x0; x < x1; x++, n++) sum += of[(y * w + x) * 4 + k];
	return sum / n;
};

describe('an old print', () => {
	it('is black and white whatever colours its picture has, in paler paper', () => {
		const out = develop(photo, 0);
		expect(out).toHaveLength(w * h * 4);
		const [dark, light] = [edge + 10, edge + side / 2 + 10].map((x) => [0, 1, 2].map((k) => mean(out, x, x + 50, k)));
		expect(light[0]).toBeGreaterThan(dark[0] + 25);
		for (const ink of [dark, light]) expect(Math.max(...ink) - Math.min(...ink)).toBeLessThan(40);
		expect(mean(out, 4, edge - 3, 0)).toBeGreaterThan(light[0] + 20);
	});

	it('never came out if its picture cannot be had', () => {
		const out = develop(null, 3);
		expect(mean(out, edge, edge + side, 0)).toBeLessThan(80);
		expect(mean(out, 4, edge - 3, 0)).toBeGreaterThan(120);
	});

	it('is had through what the app maps inside Discord, and straight from Unsplash elsewhere', () => {
		expect(address(PRINTS[0], 150, 150, '123.discordsays.com')).toMatch(/^\/\.proxy\/unsplash-images\/photo-/);
		for (const host of ['127.0.0.1', 'kbve.com', 'evildiscordsays.com']) expect(address(PRINTS[1], 150, 150, host)).toMatch(/^https:\/\/images\.unsplash\.com\/photo-/);
		expect(new Set(PRINTS).size).toBe(PRINTS.length);
	});

	it('makes and asks for nothing if this page has no photograph for it, and is made anew once it was let go of', () => {
		const canvas = () => ({ getContext: () => ({ putImageData: () => {} }) });
		const makes = vi.fn(canvas);
		const asks = vi.fn();
		vi.stubGlobal('document', { createElement: makes });
		vi.stubGlobal('ImageData', class {});
		vi.stubGlobal('location', { hostname: 'kbve.com' });
		vi.stubGlobal('Image', class {
			constructor() {
				asks();
			}
			decode = () => new Promise(() => {});
		});
		const polaroids = new Polaroids();
		const none = polaroids.of(PRINTS.length);
		for (const print of [PRINTS.length + 1, 65_535, -1, 0.5, NaN]) expect(polaroids.of(print)).toBe(none);
		expect([makes.mock.calls.length, asks.mock.calls.length]).toEqual([1, 0]);
		const first = polaroids.of(0);
		expect(polaroids.of(0)).toBe(first);
		const lets = vi.spyOn(first.map, 'dispose');
		polaroids.frees(0);
		polaroids.frees(PRINTS.length);
		expect([lets.mock.calls.length, polaroids.of(0) === first, polaroids.of(PRINTS.length) === none]).toEqual([1, false, true]);
		expect([makes.mock.calls.length, asks.mock.calls.length]).toEqual([3, 2]);
		vi.unstubAllGlobals();
	});

	it('is found here and there, every one of them, and stays the same one when it is thrown down and taken up', () => {
		const all = new Set<number>();
		let chests = 0;
		for (let seed = 0; seed < 60; seed++) {
			const warren = new Warren(seed);
			for (const p of [[0, 0], [1, 0], [0, 1], [1, 1]].flatMap(([x, z]) => warren.block(x, z).props)) {
				if (p.kind === 'chest') chests++;
				for (const { ref, print } of haul(p)) if (ref === PHOTO) all.add(print!);
			}
		}
		expect(chests).toBeGreaterThan(20);
		expect(all.size).toBe(PRINTS.length);

		const pack = new Pack();
		pack.add(PHOTO, 1, 2);
		pack.add(PHOTO, 1, 5);
		expect(pack.grid.placed.map((p) => printed(p.item))).toEqual([2, 5]);
		pack.click(pack.grid.placed[1].x + 0.5, pack.grid.placed[1].y + 0.5);
		pack.throw();
		expect(pack.thrown).toEqual([{ ref: PHOTO, count: 1, print: 5 }]);
	});
});
