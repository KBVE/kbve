import { isSigil } from './sigil';
import { describe, expect, it } from 'vitest';
import { GEAR, arrayed, bag, sworded, type Gear } from './ally';
import { Life } from './health';
import { CELL, SLOTS, act, click, layout, offer, over, point, toggle } from './menu';
import { BOW, Pack, kind, slot, type Ref } from './pack';
import { itemdb } from './rows';

const open = (...refs: Ref[]) => {
	const game = { pack: new Pack(), life: new Life(), menu: null as Parameters<typeof toggle>[0]['menu'], stage: { canvas: { width: 640, height: 480 } } };
	for (const ref of refs) game.pack.add(ref);
	const { kept } = game.pack;
	const [theirs, worn] = [bag(kept, 'ally 0'), arrayed(kept, 'ally 0')];
	const on = (at: Gear) => worn[GEAR.indexOf(at)].grid.placed[0]?.item.item_ref;
	let told = 0;
	toggle(game, { pack: theirs, name: 'Ally', e: 1, slots: GEAR.map((at, i) => ({ on: at, name: at, pack: worn[i] })), after: () => told++ });
	const at = layout(640, 480, game.pack.grid, theirs.grid, GEAR);
	const to = (x: number, y: number) => point(game, x - game.menu!.x, y - game.menu!.y);
	return {
		game, theirs, on, at,
		told: () => told,
		place: (of: Gear) => to(at.tack(of).x + CELL, at.tack(of).y + CELL),
		mine: (ref: Ref) => {
			const l = game.pack.grid.placed.find((p) => p.item.item_ref === ref)!;
			to(at.grid.x + (l.x + 0.5) * CELL, at.grid.y + (l.y + 0.5) * CELL);
		},
		yours: (x: number, y: number) => to(at.other.x + (x + 0.5) * CELL, at.other.y + (y + 0.5) * CELL),
	};
};

describe('seeing to what an ally wears', () => {
	it.each([6, 8])('has room for every place and the bag in the narrowest picture, under a pack of %i rows', (height) => {
		const at = layout(640, 480, { width: 10, height }, { width: 4, height: 3 }, GEAR);
		const boxes = [...GEAR.map((on) => at.tack(on)).map((b) => [b.x, b.y, b.w * CELL, b.h * CELL]), [at.other.x, at.other.y, 4 * CELL, 3 * CELL], ...Object.values(SLOTS).map(([x, y, w, h]) => [at.worn.x + x * CELL, at.worn.y + y * CELL, w * CELL, h * CELL])];
		for (const [i, [x, y, w, h]] of boxes.entries()) {
			expect(x >= at.x && y >= at.y && x + w <= at.x + at.w && y + h <= at.y + at.h).toBe(true);
			for (const [ox, oy, ow, oh] of boxes.slice(i + 1)) expect(x < ox + ow && ox < x + w && y < oy + oh && oy < y + h).toBe(false);
		}
		expect(at.x >= 0 && at.y >= 0 && at.x + at.w <= 640 && at.y + at.h <= 480).toBe(true);
	});

	it('puts on them by a right click what they have a place for, and gives back what they wore', () => {
		const { game, mine, on, told } = open('vanguard-helm');
		const was = on('head') as Ref;
		mine('vanguard-helm');
		expect(offer(game)).toBe('Put on them');
		act(game);
		expect([on('head'), game.pack.count('vanguard-helm'), game.pack.count(was), told()]).toEqual(['vanguard-helm', 0, 1, 1]);
	});

	it('takes off them by a right click or by hand', () => {
		const { game, place, on } = open();
		const [head, chest] = [on('head') as Ref, on('chest') as Ref];
		place('head');
		expect(offer(game)).toBe('Take off');
		act(game);
		expect([on('head'), game.pack.count(head)]).toEqual([undefined, 1]);
		place('chest');
		click(game);
		expect([on('chest'), game.pack.hand?.item.item_ref]).toEqual([undefined, chest]);
		place('head');
		click(game);
		expect([on('head'), game.pack.hand?.item.item_ref]).toEqual([undefined, chest]);
	});

	it('leaves them a sword unless it is for another, and never a bow', () => {
		const { game, mine, place, on } = open('crystal-sword');
		place('main_hand');
		expect(offer(game)).toBeNull();
		click(game);
		act(game);
		expect([on('main_hand'), game.pack.hand]).toEqual(['iron-sword', null]);
		mine('crystal-sword');
		act(game);
		expect([sworded(game.pack.kept, 'ally 0'), game.pack.count('iron-sword')]).toEqual(['crystal-sword', 1]);
		game.pack.add(BOW);
		mine(BOW);
		expect(offer(game)).toBe('Give');
		click(game);
		place('main_hand');
		click(game);
		expect([on('main_hand'), game.pack.hand?.item.item_ref]).toEqual(['crystal-sword', BOW]);
	});

	it('lets a spare of what they wear go in the bag', () => {
		const { game, mine, on, theirs } = open();
		const head = on('head') as Ref;
		game.pack.add(head);
		mine(head);
		expect(offer(game)).toBe('Give');
		act(game);
		expect([on('head'), theirs.count(head)]).toEqual([head, 1]);
	});

	it('changes nothing when there is no room for what comes off', () => {
		const { game, on, theirs, yours } = open();
		theirs.add('vanguard-gauntlets');
		while (theirs.fits('potion')) theirs.add('potion');
		const was = on('hands');
		expect(was && kind(was)).toBeTruthy();
		const l = theirs.grid.placed.find((p) => p.item.item_ref === 'vanguard-gauntlets')!;
		yours(l.x, l.y);
		expect(over(game)).toHaveProperty('theirs');
		act(game);
		// Two cells came free and two were wanted.
		expect([on('hands'), theirs.count(was as Ref)]).toEqual(['vanguard-gauntlets', 1]);
		const big = open();
		big.game.pack.grid.width = 2;
		big.game.pack.grid.height = 1;
		big.game.pack.grid.placed = [{ item: { item_ref: 'vanguard-gauntlets', count: 1, wear: 3, tier: 0 }, x: 0, y: 0, turned: false }];
		const worn = arrayed(big.game.pack.kept, 'ally 0')[GEAR.indexOf('hands')];
		worn.grid.placed = [{ item: { item_ref: 'chain-gauntlets', count: 1, wear: 0, tier: 0 }, x: 0, y: 0, turned: false }];
		expect(big.game.pack.swap(big.game.pack.grid.placed[0], worn)).toBe(false);
		expect([big.game.pack.count('vanguard-gauntlets'), worn.grid.placed[0].item.item_ref]).toEqual([1, 'chain-gauntlets']);
	});

	it('has a place for all that shows on a body', () => {
		for (const ref of Object.keys(itemdb) as Ref[]) {
			const to = slot(ref);
			if (kind(ref).equipment && !isSigil(ref) && !['off_hand', 'torch', 'pack', 'neck', 'ring'].includes(to!)) expect(GEAR).toContain(to);
		}
	});
});
