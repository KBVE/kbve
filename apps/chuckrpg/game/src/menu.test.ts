import { describe, expect, it } from 'vitest';
import { Life } from './health';
import { CELL, SLOTS, act, click, drink, layout, lit, offer, over, point, toggle } from './menu';
import { Pack, type Ref } from './pack';

const start = (...refs: Ref[]) => {
	const game = { pack: new Pack(), life: new Life(), menu: null as { x: number; y: number } | null, stage: { canvas: { width: 854, height: 480 } } };
	for (const r of refs) game.pack.add(r);
	toggle(game);
	const at = layout(854, 480, game.pack.grid);
	const to = (x: number, y: number) => point(game, x - game.menu!.x, y - game.menu!.y);
	const cell = (x: number, y: number) => to(at.grid.x + (x + 0.5) * CELL, at.grid.y + (y + 0.5) * CELL);
	const on = (ref: Ref) => {
		const l = game.pack.grid.placed.find((p) => p.item.item_ref === ref)!;
		cell(l.x, l.y);
	};
	const worn = (slot: string) => to(at.worn.x + (SLOTS[slot][0] + 1) * CELL, at.worn.y + (SLOTS[slot][1] + 1) * CELL);
	return { game, to, cell, on, worn };
};

describe('the menu', () => {
	it('fits on the narrowest picture, with no two slots over each other', () => {
		const at = layout(640, 480, { width: 10, height: 6 });
		expect(at.x > 4 && at.y > 4).toBe(true);
		const all = Object.values(SLOTS);
		for (const [i, [x, y, w, h]] of all.entries()) for (const [ox, oy, ow, oh] of all.slice(i + 1)) expect(x < ox + ow && ox < x + w && y < oy + oh && oy < y + h).toBe(false);
	});

	it('has its headings and its foot in the picture with a full pack over a shop', () => {
		const at = layout(854, 480, { width: 10, height: 8 }, { width: 10, height: 5 });
		expect(at.grid.y - 13).toBeGreaterThanOrEqual(12);
		expect(at.foot).toBeLessThan(478);
		expect(at.side.x).toBeGreaterThan(at.grid.x + 10 * CELL);
		expect(at.pane.x).toBeGreaterThan(at.other.x + 10 * CELL);
	});

	it('keeps the pointer in the picture', () => {
		const { game } = start();
		point(game, -9999, 9999);
		expect(game.menu).toEqual({ x: 0, y: 479 });
		expect(over(game)).toBe('outside');
	});

	it.each(['old-polaroid', 'old-portrait'] as const)('holds up an %s until anything else is pressed, and keeps it', (ref) => {
		const { game, on } = start(ref);
		const looks = game as typeof game & { photo?: { of: Ref; print: number } | null };
		for (const stop of [act, click, toggle]) {
			if (!game.menu) toggle(game);
			on(ref);
			expect(offer(game)).toBe('Look at');
			act(looks);
			expect(looks.photo).toEqual({ of: ref, print: 0 });
			stop(looks);
			expect(looks.photo).toBeNull();
			expect(game.pack.count(ref)).toBe(1);
			expect(game.pack.hand).toBeNull();
		}
	});

	it('wears by the right button and by hand, and takes off the same ways', () => {
		const { game, on, worn, cell } = start('chain-mail', 'ranger-hood');
		on('chain-mail');
		expect(offer(game)).toBe('Put on');
		act(game);
		expect([game.life.most, game.pack.total('armor')]).toEqual([50, 4]);
		on('ranger-hood');
		click(game);
		worn('chest');
		click(game);
		expect(game.pack.hand?.item.item_ref).toBe('ranger-hood');
		worn('head');
		click(game);
		expect([game.pack.hand, game.pack.total('armor')]).toEqual([null, 6]);
		worn('chest');
		expect(offer(game)).toBe('Take off');
		act(game);
		worn('head');
		click(game);
		cell(8, 4);
		click(game);
		expect([game.life.most, game.pack.total('armor'), game.pack.grid.placed.length]).toEqual([45, 0, 2]);
		worn('main_hand');
		expect(offer(game)).toBeNull();
	});

	it('lights the same thing wherever on it the pointer is, and another once it is off it', () => {
		const { game, to, worn } = start('chain-mail');
		const { shut, grid } = layout(854, 480, game.pack.grid);
		to(grid.x + 2, grid.y + 2);
		const on = lit(game);
		expect(on).toBe('mine 0 0');
		to(grid.x + CELL + 3, grid.y + CELL + 3);
		expect(lit(game)).toBe(on);
		to(grid.x + 9.5 * CELL, grid.y + 5.5 * CELL);
		expect(lit(game)).toBeNull();
		worn('chest');
		expect(lit(game)).toBe('slot chest');
		to(shut.x + 1, shut.y + 1);
		expect(lit(game)).toBe('shut');
	});

	it('uses food only when it would help', () => {
		const { game, on } = start('rations');
		on('rations');
		expect(offer(game)).toBeNull();
		act(game);
		expect(game.pack.count('rations')).toBe(1);
		game.life.hurt(20);
		expect(offer(game)).toBe('Use');
		act(game);
		expect([game.life.now, game.pack.count('rations')]).toEqual([33, 0]);
	});

	it('throws down what is let go outside, and puts away what is held when shut', () => {
		const { game, on, to } = start('potion', 'chain-mail');
		on('chain-mail');
		click(game);
		to(2, 2);
		click(game);
		expect([game.pack.thrown, game.pack.hand]).toEqual([[{ ref: 'chain-mail', count: 1 }], null]);
		on('potion');
		click(game);
		toggle(game);
		expect([game.menu, game.pack.hand, game.pack.count('potion')]).toEqual([null, null, 1]);
	});

	it('is shut by a click on its corner, with what is held put away and nothing thrown', () => {
		const { game, on, to } = start('chain-mail');
		on('chain-mail');
		click(game);
		const { shut } = layout(854, 480, game.pack.grid);
		to(shut.x + 1, shut.y + 1);
		expect(over(game)).toBe('shut');
		act(game);
		expect(game.menu).not.toBeNull();
		click(game);
		expect([game.menu, game.pack.hand, game.pack.thrown, game.pack.count('chain-mail')]).toEqual([null, null, [], 1]);
	});

	it.each([[480, 360], [640, 480], [854, 480]])('has room in a picture of %i by %i for what is told, clear of the grid', (width, height) => {
		const at = layout(width, height, { width: 10, height: 8 });
		expect(at.x - 7 >= 0 && at.x + at.w + 7 <= width && at.y - 7 >= 0 && at.y + at.h + 7 <= height).toBe(true);
		expect(at.pane.x).toBeGreaterThan(at.grid.x + 10 * CELL);
		expect(at.pane.w).toBeGreaterThan(110);
		expect(at.pane.x + at.pane.w).toBeLessThan(at.x + at.w);
	});

	it('has a ring put on each hand, small as their places are', () => {
		const { game, on, to } = start('silver-ring', 'iron-band');
		const at = layout(854, 480, game.pack.grid);
		for (const [ref, place] of [['silver-ring', 'ring_2'], ['iron-band', 'ring']] as const) {
			on(ref);
			click(game);
			to(at.worn.x + (SLOTS[place][0] + 0.5) * CELL, at.worn.y + (SLOTS[place][1] + 0.5) * CELL);
			click(game);
			expect([game.pack.worn.by_slot[place]?.item_ref, game.pack.hand]).toEqual([ref, null]);
		}
	});

	it('drinks the plain potion before the better one', () => {
		const { game } = start('vitality-potion', 'potion');
		game.life.hurt(44);
		drink(game);
		expect([game.life.now, game.pack.count('potion'), game.pack.count('vitality-potion')]).toEqual([16, 0, 1]);
		drink(game);
		expect([game.life.now, game.pack.count('vitality-potion')]).toEqual([41, 0]);
	});
});
