import { join } from 'node:path';
import sharp from 'sharp';
import { describe, expect, it } from 'vitest';
import { Life } from './health';
import { CELL, SLOTS, click, layout, point, shows, toggle } from './menu';
import { Pack, type Ref } from './pack';
import { FRAME, POINTERS } from './pointers';
import { shopOf, stock } from './shop';
import type { Other } from './trade';

const open = (mine: Ref[], other?: Omit<Other, 'name' | 'e'>) => {
	const game = { pack: new Pack(), life: new Life(), menu: null as Parameters<typeof toggle>[0]['menu'], stage: { canvas: { width: 854, height: 480 } } };
	for (const ref of mine) game.pack.add(ref);
	toggle(game, other && { name: 'them', e: 1, ...other });
	const at = layout(854, 480, game.pack.grid, other?.pack.grid, other?.slots?.map(({ on }) => on));
	const to = (x: number, y: number) => {
		point(game, x - game.menu!.x, y - game.menu!.y);
		return shows(game);
	};
	const cell = (from: { x: number; y: number }) => (x: number, y: number) => to(from.x + (x + 0.5) * CELL, from.y + (y + 0.5) * CELL);
	const lies = (pack: Pack, ref: Ref) => pack.grid.placed.find((p) => p.item.item_ref === ref)!;
	const own = (ref: Ref) => cell(at.grid)(lies(game.pack, ref).x, lies(game.pack, ref).y);
	const theirs = (ref: Ref) => cell(at.other)(lies(other!.pack, ref).x, lies(other!.pack, ref).y);
	const worn = (slot: string) => to(at.worn.x + (SLOTS[slot][0] + 0.5) * CELL, at.worn.y + (SLOTS[slot][1] + 0.5) * CELL);
	return { game, at, to, cell, own, theirs, worn };
};
const holds = (...refs: Ref[]) => {
	const pack = new Pack();
	for (const ref of refs) pack.add(ref);
	return pack;
};

describe('the pointer', () => {
	it('has a frame on the sheet for each thing it shows, a badge only beside the hand, and no two the same', async () => {
		const { data, info } = await sharp(join(import.meta.dirname, '../public/textures/pointers.png')).ensureAlpha().raw().toBuffer({ resolveWithObject: true });
		expect([info.width, info.height]).toEqual([POINTERS.length * FRAME.w, FRAME.h]);
		const frame = (i: number) => Buffer.concat(Array.from({ length: FRAME.h }, (_, y) => data.subarray((y * info.width + i * FRAME.w) * 4, (y * info.width + (i + 1) * FRAME.w) * 4)));
		const all = POINTERS.map((_, i) => frame(i));
		expect(new Set(all.map((f) => f.toString('base64'))).size).toBe(POINTERS.length);
		for (const [i, f] of all.entries()) {
			expect(f[(FRAME.w + 1) * 4 + 3], POINTERS[i]).toBeGreaterThan(0);
			const badged = f.some((v, at) => at % 4 === 3 && v > 0 && ((at - 3) / 4) % FRAME.w >= 29);
			expect(badged, POINTERS[i]).toBe(!['normal', 'click'].includes(POINTERS[i]));
		}
	});

	it('shows what the right button would do with what is under it', () => {
		const { game, at, to, own, worn } = open(['chain-mail', 'rations', 'old-polaroid']);
		expect(to(at.shut.x + 1, at.shut.y + 1)).toBe('click');
		expect(to(at.tabs!.map.x + 1, at.tabs!.map.y + 1)).toBe('click');
		expect(to(1, 1)).toBe('normal');
		expect(own('chain-mail')).toBe('equip');
		expect(own('old-polaroid')).toBe('look');
		expect(own('rations')).toBe('look');
		game.life.hurt(20);
		expect(own('rations')).toBe('use');
		expect(worn('chest')).toBe('normal');
		expect(worn('main_hand')).toBe('look');
	});

	it('says no where what is in the hand cannot go, and only there', () => {
		const { game, own, worn } = open(['chain-mail']);
		own('chain-mail');
		click(game);
		expect(worn('head')).toBe('no');
		expect(worn('chest')).toBe('normal');
		click(game);
		expect(worn('chest')).toBe('take');
	});

	it('tells the dead, the living and a shop apart', () => {
		const dead = open(['rations'], { pack: holds('chain-mail'), dead: true });
		expect([dead.theirs('chain-mail'), dead.own('rations')]).toEqual(['body', 'take']);
		expect(open([], { pack: holds('rations') }).theirs('rations')).toBe('take');
		const worn = open(['chain-mail'], { pack: holds('rations'), slots: [{ on: 'chest', name: 'Chest', pack: new Pack() }] });
		expect(worn.own('chain-mail')).toBe('equip');
		const shop = shopOf('smith');
		const pack = stock(shop);
		const buys = open([shop.buys[0], 'old-polaroid'], { pack, shop });
		expect(buys.theirs(pack.grid.placed[0].item.item_ref as Ref)).toBe('trade');
		expect(buys.own('old-polaroid')).toBe('look');
		click(buys.game);
		expect(buys.theirs(pack.grid.placed[0].item.item_ref as Ref)).toBe('no');
		buys.game.pack.hand = null;
		expect(buys.own(shop.buys[0])).toBe('trade');
		click(buys.game);
		expect(buys.theirs(pack.grid.placed[0].item.item_ref as Ref)).toBe('trade');
	});
});
