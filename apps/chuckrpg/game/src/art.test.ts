import { join } from 'node:path';
import sharp from 'sharp';
import { describe, expect, it } from 'vitest';
import { ACROSS, DOTS, DRAWN, LANK, TILE, isLong, tile } from './art';
import { CELL } from './menu';
import { size, type Ref } from './pack';
import { itemdb } from './rows';
import { FINE } from './screens';

const raw = (file: string) => sharp(file).ensureAlpha().raw().toBuffer({ resolveWithObject: true });

/** The picture that is drawn in the pack. */
const own = (ref: Ref) => raw(join(import.meta.dirname, '../../../kbve/web/public', isLong(ref) ? itemdb[ref].img.replace(/\.png$/, '.pack.png') : itemdb[ref].img));

describe('the pictures of items', () => {
	it('lie on the sheet as their rows have them, with no half-clear dots', async () => {
		const sheet = await raw(join(import.meta.dirname, '../public/textures/items.png'));
		const long = DRAWN.filter(isLong).length;
		expect([sheet.info.width, sheet.info.height]).toEqual([ACROSS * TILE, Math.ceil((DRAWN.length - long) / ACROSS) * TILE + Math.ceil(long / ACROSS) * LANK]);
		// What a dot that is clear has for a colour is nobody's business.
		const ink = (data: Buffer, at: number) => (data[at * 4 + 3] ? data.readUInt32BE(at * 4) : 0);
		for (const ref of DRAWN) {
			const { data, info: { width, height } } = await own(ref);
			expect([width, height], ref).toEqual(isLong(ref) ? size(ref).map((n) => n * DOTS) : [TILE, TILE]);
			const dots = Array.from({ length: width * height }, (_, i) => i);
			expect(dots.every((i) => data[i * 4 + 3] % 255 === 0), ref).toBe(true);
			const [left, top] = tile(ref);
			expect(dots.map((i) => ink(sheet.data, (top + Math.floor(i / width)) * sheet.info.width + left + (i % width))), `${ref}: run chuckrpg-game:bake-items`).toEqual(dots.map((i) => ink(data, i)));
		}
	});

	it('have a dot of the canvas for each of theirs, but for those in a single cell, which have half', () => {
		expect([CELL * FINE, CELL * FINE * 2]).toEqual([DOTS, TILE]);
		for (const ref of DRAWN) expect(Math.min(...size(ref)), ref).toBeLessThanOrEqual(2);
	});

	it('of a variant are the other one in the colours its row gives', async () => {
		const inks = async (ref: Ref) => {
			const { data } = await own(ref);
			return Array.from({ length: data.length / 4 }, (_, i) => (data[i * 4 + 3] ? `#${data.toString('hex', i * 4, i * 4 + 3)}` : ''));
		};
		const variants = DRAWN.flatMap((ref) => {
			const row = itemdb[ref];
			return 'variant' in row ? [{ ref, ...row.variant }] : [];
		});
		expect(variants.length).toBeGreaterThan(0);
		for (const { ref, of_ref, recolours } of variants) {
			const to = new Map<string, string>(recolours.map((c) => [c.from, c.to]));
			expect(await inks(ref), `${ref}: run item-art:export`).toEqual((await inks(of_ref)).map((ink) => to.get(ink) ?? ink));
		}
	});
});
