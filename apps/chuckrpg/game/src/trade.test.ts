import { describe, expect, it } from 'vitest';
import { bag } from './ally';
import { belongings } from './belongings';
import { CELL, act, click, drop, layout, over, point, takeAll, toggle } from './menu';
import { Life } from './health';
import { ARROW, BOW, Pack, type Ref } from './pack';
import { price, shopOf, stock } from './shop';
import { all, across, type Other } from './trade';

const open = (theirs: Pack, more: Partial<Other> = {}) => {
	const game = { pack: new Pack(), life: new Life(), menu: null as { x: number; y: number; with?: Other } | null, stage: { canvas: { width: 640, height: 480 } } };
	toggle(game, { pack: theirs, name: 'them', e: 1, ...more });
	const at = layout(640, 480, game.pack.grid, theirs.grid);
	const to = (x: number, y: number) => point(game, x - game.menu!.x, y - game.menu!.y);
	const mine = (x: number, y: number) => to(at.grid.x + (x + 0.5) * CELL, at.grid.y + (y + 0.5) * CELL);
	const yours = (x: number, y: number) => to(at.other.x + (x + 0.5) * CELL, at.other.y + (y + 0.5) * CELL);
	return { game, at, mine, yours, to };
};

describe('trading', () => {
	it('lays someone else’s things beside the player’s own, within the narrowest picture', () => {
		const { at } = open(belongings('bandit', 'b 1'));
		expect(at.y).toBeGreaterThan(0);
		expect(at.y + at.h).toBeLessThan(480);
		expect(at.x + at.w).toBeLessThan(640);
		expect(at.other.x).toBeGreaterThan(at.grid.x + 10 * CELL);
	});

	it('lets go of what is dragged where the pointer is, and keeps in the hand what was only clicked on', () => {
		const theirs = bag(new Pack().kept, 'ally 0');
		theirs.add('potion', 2);
		const { game, at, mine, yours, to } = open(theirs);
		const lift = () => {
			yours(0, 0);
			click(game);
			return { x: game.menu!.x, y: game.menu!.y };
		};
		const from = lift();
		drop(game, from);
		expect(game.pack.hand?.item.item_ref).toBe('potion');
		to(at.side.x - 4, at.worn.y);
		drop(game, from);
		expect(game.pack.hand?.item.item_ref).toBe('potion');
		to(at.shut.x + 1, at.shut.y + 1);
		drop(game, from);
		expect([game.menu === null, game.pack.hand?.item.item_ref]).toEqual([false, 'potion']);
		mine(3, 3);
		drop(game, from);
		expect([game.pack.count('potion'), theirs.count('potion'), game.pack.hand]).toEqual([2, 0, null]);
	});

	it('carries a thing across in the hand, and back', () => {
		const theirs = bag(new Pack().kept, 'ally 0');
		theirs.add('potion', 2);
		const { game, mine, yours } = open(theirs);
		yours(0, 0);
		expect(over(game)).toEqual({ theirs: [0.5, 0.5] });
		click(game);
		expect(game.pack.hand?.item.count).toBe(2);
		mine(3, 3);
		click(game);
		expect([game.pack.count('potion'), theirs.count('potion'), game.pack.hand]).toEqual([2, 0, null]);
		act(game);
		expect([game.pack.count('potion'), theirs.count('potion')]).toEqual([0, 2]);
	});

	it('buys a ware only where it lies or on the player’s own side, once the button is let go', () => {
		const shop = shopOf('smith');
		const { game, at, mine, yours, to } = open(stock(shop), { shop });
		game.pack.add('coin', 500);
		const ware = game.menu!.with!.pack.grid.placed[0];
		const ref = ware.item.item_ref as Ref;
		const had = game.pack.count(ref);
		const press = () => {
			yours(ware.x, ware.y);
			click(game);
		};
		const left = () => [game.pack.count('coin'), game.pack.count(ref) - had, game.pack.hand];
		press();
		expect(left()).toEqual([500, 0, null]);
		to(at.side.x - 4, at.worn.y);
		drop(game, null);
		press();
		to(1, 1);
		drop(game, null);
		press();
		const other = game.menu!.with!.pack.grid.placed.find((p) => p !== ware)!;
		yours(other.x, other.y);
		drop(game, null);
		expect(left()).toEqual([500, 0, null]);
		drop(game, null);
		expect(left()).toEqual([500, 0, null]);
		const cost = price(ref) * ware.item.count;
		press();
		drop(game, null);
		expect(left()).toEqual([500 - cost, ware.item.count, null]);
		press();
		mine(9, 5);
		drop(game, null);
		expect(left()).toEqual([500 - cost * 2, ware.item.count * 2, null]);
	});

	it('takes all there is room for, and leaves the rest', () => {
		const theirs = new Pack({ grids: { pack: { width: 5, height: 4, placed: [] } }, worn: { by_slot: {} } });
		theirs.add('coin', 7);
		theirs.add('chain-mail');
		const { game } = open(theirs);
		game.pack.grid.width = game.pack.grid.height = 1;
		takeAll(game);
		expect([game.pack.count('coin'), theirs.count('coin'), theirs.count('chain-mail')]).toEqual([7, 0, 1]);
	});

	it('keeps what is moved as it was', () => {
		const [from, to] = [new Pack(), new Pack()];
		from.add('old-polaroid', 1, 3);
		from.add(BOW, 1, undefined, 9);
		expect(all(from, to)).toEqual([{ ref: 'old-polaroid', count: 1 }, { ref: BOW, count: 1 }]);
		expect(to.grid.placed.map(({ item }) => item)).toEqual([expect.objectContaining({ item_ref: 'old-polaroid', print: 3 }), expect.objectContaining({ item_ref: BOW, wear: 9 })]);
		to.hand = null;
		across(from, to, 0, 0);
		expect(from.hand?.item.item_ref).toBe('old-polaroid');
	});
});

describe('what the dead had on them', () => {
	it('is the same each time for the same one, and holds an archer’s arrows and bow', () => {
		const look = (p: Pack) => p.grid.placed.map(({ item, x, y }) => [item.item_ref, item.count, x, y]);
		expect(look(belongings('bandit', 'b 4'))).toEqual(look(belongings('bandit', 'b 4')));
		const archer = belongings('skeleton', 's 2', { arrows: 9, bow: true, worn: 5 });
		expect([archer.count(ARROW), archer.count(BOW), archer.news]).toEqual([9, 1, []]);
		const many = Array.from({ length: 40 }, (_, i) => belongings('bandit', `b ${i}`));
		expect(many.every((p) => p.count('coin') >= 2)).toBe(true);
		expect(new Set(many.flatMap((p) => p.grid.placed.map(({ item }) => item.item_ref))).size).toBeGreaterThan(4);
	});

	it('is what it was when a save was made', () => {
		const has = (...who: Parameters<typeof belongings>) => belongings(...who).grid.placed.map(({ item }) => `${item.item_ref} ${item.count}`).join(', ');
		expect(has('bandit', '4')).toBe('yellow-trousers 1, blue-jacket 1, leather-shoes 1, coin 8, rations 1, potion 1');
		expect(has('bandit', '6')).toBe('red-trousers 1, yellow-jacket 1, coin 2, rations 1, bandage 1');
		expect(['2', '3', '6'].map((id) => has('skeleton', id))).toEqual(['coin 3', '', 'coin 3, old-polaroid 1']);
		expect(['1', '2', '3'].map((id) => has('timber-wolf', id))).toEqual([3, 1, 2].map((n) => `wolf-pelt 1, wolf-fang ${n}`));
	});
});
