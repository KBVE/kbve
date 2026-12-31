import { describe, expect, it } from 'vitest';
import { Life } from './health';
import { CELL, act, click, layout, over, point, toggle } from './menu';
import { Pack } from './pack';
import { SADDLE, fits, saddlebag, stock, tack, wears } from './saddle';

const open = () => {
	const game = { pack: new Pack(), life: new Life(), menu: null as Parameters<typeof toggle>[0]['menu'], stage: { canvas: { width: 640, height: 480 } } };
	stock(game.pack.kept, 0);
	const bag = saddlebag(game.pack.kept, 0);
	const saddle = tack(game.pack.kept, 0, 'saddle');
	toggle(game, { pack: bag, name: 'Horse', e: 1, slots: [{ on: 'saddle', name: 'Saddle', pack: saddle }] });
	const at = layout(640, 480, game.pack.grid, bag.grid, ['saddle']);
	const to = (x: number, y: number) => point(game, x - game.menu!.x, y - game.menu!.y);
	const slot = () => to(at.tack('saddle').x + CELL, at.tack('saddle').y + CELL);
	const mine = (x: number, y: number) => to(at.grid.x + (x + 0.5) * CELL, at.grid.y + (y + 0.5) * CELL);
	return { game, saddle, slot, mine, at };
};

describe('what a horse wears', () => {
	it('starts saddled, and the saddle goes only where a saddle goes', () => {
		const { game } = open();
		expect(wears(game.pack.kept, 0, 'saddle')).toBe(true);
		expect([fits(SADDLE, 'saddle'), fits('leather-vest', 'saddle')]).toEqual([true, false]);
	});

	it('is shown over its bag, across from what the player wears, within the picture', () => {
		const { at } = open();
		const b = at.tack('saddle');
		expect([b.x, b.y]).toEqual([at.other.x, at.worn.y]);
		expect(b.y + b.h * CELL).toBeLessThan(at.other.y);
		expect(at.other.y).toBe(at.grid.y);
	});

	it('comes off into the pack, and goes back on by hand or by a right click', () => {
		const { game, saddle, slot, mine } = open();
		slot();
		expect(over(game)).toEqual({ tack: 0 });
		act(game);
		expect([saddle.grid.placed.length, game.pack.count(SADDLE)]).toEqual([0, 1]);
		const laid = game.pack.grid.placed.find((p) => p.item.item_ref === SADDLE)!;
		mine(laid.x, laid.y);
		act(game);
		expect([saddle.grid.placed.length, game.pack.count(SADDLE)]).toEqual([1, 0]);
		slot();
		click(game);
		expect(game.pack.hand?.item.item_ref).toBe(SADDLE);
		click(game);
		expect([saddle.grid.placed.length, game.pack.hand]).toEqual([1, null]);
	});

	it('takes nothing that is not a saddle', () => {
		const { game, saddle, slot, mine } = open();
		game.pack.add('leather-vest');
		const v = game.pack.grid.placed.find((p) => p.item.item_ref === 'leather-vest')!;
		mine(v.x, v.y);
		click(game);
		act(game);
		slot();
		click(game);
		expect([saddle.grid.placed[0].item.item_ref, game.pack.hand?.item.item_ref]).toEqual([SADDLE, 'leather-vest']);
	});
});
