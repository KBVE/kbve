import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { bag } from './ally';
import type { Game } from './game';
import { Life } from './health';
import { CELL, halve, lay, layout, toggle } from './menu';
import { Pack, type Ref } from './pack';
import { keep } from './save';
import { price, shopOf, stock } from './shop';
import { Skills } from './skill';
import { input } from './systems/input';
import { tally, totals, type Deed } from './tally';
import type { Other } from './trade';
import { HINTS } from './ui';

const empty = () => new Pack({ grids: { pack: { width: 10, height: 6, placed: [] } }, worn: { by_slot: {} } });
const piles = (pack: Pack) => pack.grid.placed.map(({ item, x, y }) => [item.item_ref, item.count, x, y]);
const put = (pack: Pack, ref: Ref, count: number, x: number, y: number, more: object = {}) => void pack.grid.placed.push({ item: { item_ref: ref, count, wear: 0, tier: 0, ...more }, x, y, turned: false });
const sum = (pack: Pack, ref: Ref) => totals(pack).get(ref) ?? 0;

let canvas: EventTarget & { width: number; height: number };
let win: EventTarget;
const mouse = (what: 'mousedown' | 'mouseup', button = 0, shiftKey = false) => (what === 'mousedown' ? canvas : win).dispatchEvent(Object.assign(new Event(what), { button, shiftKey }));

/** An open window, whose deeds are told. */
function open(pack: Pack, other?: Partial<Other> & { pack: Pack }) {
	const game = { awake: true, map: null, book: null, photo: null, trades: [], aims: {}, hands: {}, feet: {}, me: {}, warren: {}, keys: new Set(), stage: { canvas }, pack, life: new Life(), rest: {}, menu: null } as unknown as Game;
	toggle(game, other && { name: '', e: -1, ...other });
	const deeds: Deed[] = [];
	tally.opens({ pack, skills: new Skills() });
	tally.tells = (d) => deeds.push(d);
	const at = () => layout(canvas.width, canvas.height, pack.grid, other?.pack.grid);
	const to = (on: 'grid' | 'other', x: number, y: number) => void Object.assign(game.menu!, { x: at()[on].x + (x + 0.5) * CELL, y: at()[on].y + (y + 0.5) * CELL });
	return { game, to, told: () => (tally.hurries(), deeds.splice(0).map(({ kind, changes }) => [kind, ...changes.flat()])) };
}

beforeEach(() => {
	canvas = Object.assign(new EventTarget(), { width: 854, height: 480, clientWidth: 854, clientHeight: 480, style: {} });
	win = new EventTarget();
	vi.stubGlobal('document', Object.assign(new EventTarget(), { pointerLockElement: canvas, hasFocus: () => false, hidden: false }));
	vi.stubGlobal('addEventListener', win.addEventListener.bind(win));
});
afterEach(() => vi.unstubAllGlobals());

describe('one of a pile in the hand', () => {
	const held = (count = 5) => {
		const pack = empty();
		pack.hand = { item: { item_ref: 'coin', count, wear: 0, tier: 0 }, turned: false };
		return pack;
	};

	it('is laid on a free cell and on a like pile with room, and nowhere else', () => {
		const pack = held();
		put(pack, 'coin', 49, 1, 0);
		put(pack, 'apple', 1, 2, 0);
		put(pack, 'coin', 3, 3, 0, { sigil: 'sigil-of-the-edge' });
		const { game, to, told } = open(pack);
		const had = sum(pack, 'coin');
		const lays = (x: number) => (to('grid', x, 0), lay(game));
		expect([lays(0), lays(0), lays(1), lays(1), lays(2), lays(3)]).toEqual([true, true, true, false, false, false]);
		expect(piles(pack)).toEqual([['coin', 50, 1, 0], ['apple', 1, 2, 0], ['coin', 3, 3, 0], ['coin', 2, 0, 0]]);
		expect([pack.hand?.item.count, sum(pack, 'coin'), told()]).toEqual([2, had, []]);
	});

	it('is the last, and leaves the hand empty', () => {
		const pack = held(1);
		const { game, to } = open(pack);
		to('grid', 4, 4);
		expect([lay(game), pack.hand, lay(game), piles(pack)]).toEqual([true, null, false, [['coin', 1, 4, 4]]]);
	});

	it('goes nowhere past the window’s cells', () => {
		const pack = held();
		const { game } = open(pack);
		Object.assign(game.menu!, { x: 0, y: 0 });
		expect([lay(game), pack.hand?.item.count, pack.thrown]).toEqual([false, 5, []]);
	});

	it('goes to an ally and the dead as well, which is told as what is put there is', () => {
		const pack = held();
		const theirs = bag(pack.kept, 'ally 0');
		const ally = open(pack, { pack: theirs });
		ally.to('other', 0, 0);
		expect([lay(ally.game), lay(ally.game), theirs.count('coin'), theirs.hand, pack.hand?.item.count]).toEqual([true, true, 2, null, 3]);
		expect(ally.told()).toEqual([['moved', 'coin', 2]]);
		const body = empty();
		const dead = open(pack, { pack: body, dead: true });
		dead.to('other', 0, 0);
		expect([lay(dead.game), body.count('coin'), sum(pack, 'coin')]).toEqual([true, 1, 2]);
	});

	it('is in a save with the rest that the hand holds', () => {
		const pack = held(9);
		const { game, to } = open(pack);
		to('grid', 0, 0);
		lay(game);
		Object.assign(game, { lairs: [], warren: { start: {}, keep: () => ({}) }, outside: true, energy: {}, mana: {}, quick: [], tipped: {}, skills: { xp: {} }, found: [], walked: {}, trod: {}, pins: {}, lies: { dungeon: { dropped: [] }, valley: { dropped: [] } }, keeps: [] });
		const { kept, over } = keep(game);
		expect([sum(new Pack(kept), 'coin'), over]).toEqual([9, undefined]);
	});
});

describe('half of a pile', () => {
	it.each([[1, 1], [2, 1], [5, 3], [50, 25]])('of %i is %i, and the rest stays', (count, half) => {
		const pack = empty();
		put(pack, 'coin', count, 2, 2);
		const { game, to, told } = open(pack);
		to('grid', 2, 2);
		halve(game);
		expect([pack.hand?.item.count, piles(pack), sum(pack, 'coin'), told()]).toEqual([half, count > half ? [['coin', count - half, 2, 2]] : [], count, []]);
	});

	it('is put down as any click does where the hand is full', () => {
		const pack = empty();
		put(pack, 'coin', 4, 0, 0);
		const { game, to } = open(pack);
		to('grid', 0, 0);
		halve(game);
		to('grid', 5, 0);
		halve(game);
		expect([pack.hand, piles(pack)]).toEqual([null, [['coin', 2, 0, 0], ['coin', 2, 5, 0]]]);
	});

	it('comes from an ally too', () => {
		const pack = empty();
		const theirs = bag(pack.kept, 'ally 0');
		theirs.add('potion', 3);
		const { game, to } = open(pack, { pack: theirs });
		to('other', 0, 0);
		halve(game);
		expect([pack.hand?.item.count, theirs.count('potion'), theirs.hand]).toEqual([2, 1, null]);
	});
});

describe('the buttons', () => {
	beforeEach(() => void vi.useFakeTimers());
	afterEach(() => void vi.useRealTimers());
	const plays = (game: Game) => input(game, Object.assign(() => {}, { now() {} }) as unknown as Parameters<typeof input>[1]);

	it.each([
		['let go', () => mouse('mouseup', 2)],
		['looked away from', () => win.dispatchEvent(new Event('blur'))],
	])('lay one with a press and go on while held, sooner and sooner, until %s', (_, ends) => {
		const pack = empty();
		put(pack, 'coin', 50, 0, 0);
		const { game, to, told } = open(pack);
		plays(game);
		to('grid', 0, 0);
		mouse('mousedown', 0);
		mouse('mouseup', 0);
		to('grid', 4, 4);
		mouse('mousedown', 2);
		expect([pack.count('coin'), game.menu!.lays]).toEqual([1, true]);
		vi.advanceTimersByTime(390);
		expect(pack.count('coin')).toBe(1);
		vi.advanceTimersByTime(610);
		const second = pack.count('coin');
		vi.advanceTimersByTime(2000);
		const third = pack.count('coin');
		expect([second > 2 && second < 6, third >= 30, third - second > second * 4]).toEqual([true, true, true]);
		ends();
		vi.advanceTimersByTime(2000);
		expect([pack.count('coin'), game.menu!.lays, sum(pack, 'coin'), told()]).toEqual([third, false, 50, []]);
	});

	it('stop as the hand is empty, and give nothing away then', () => {
		const pack = empty();
		put(pack, 'coin', 3, 0, 0);
		const theirs = bag(pack.kept, 'ally 0');
		const { game, to } = open(pack, { pack: theirs });
		plays(game);
		to('grid', 0, 0);
		mouse('mousedown', 0, true);
		expect(pack.hand?.item.count).toBe(2);
		mouse('mouseup', 0);
		to('grid', 5, 5);
		mouse('mousedown', 2);
		vi.advanceTimersByTime(5000);
		expect([pack.hand, piles(pack), theirs.count('coin'), game.menu!.lays]).toEqual([null, [['coin', 1, 0, 0], ['coin', 2, 5, 5]], 0, false]);
		mouse('mouseup', 2);
		mouse('mousedown', 2);
		expect(theirs.count('coin')).toBe(2);
	});

	it('neither buy nor sell by surprise at a shop', () => {
		const pack = empty();
		put(pack, 'coin', 50, 0, 0);
		put(pack, 'wolf-pelt', 4, 4, 0);
		const shop = shopOf('smith');
		const wares = stock(shop);
		const [ware] = wares.grid.placed;
		const { game, to } = open(pack, { pack: wares, shop });
		plays(game);
		const [had, stocked] = [has(pack), has(wares)];
		to('other', ware.x, ware.y);
		mouse('mousedown', 0, true);
		mouse('mouseup', 0);
		to('grid', 0, 0);
		mouse('mousedown', 0, true);
		mouse('mouseup', 0);
		to('other', ware.x, ware.y);
		mouse('mousedown', 2);
		vi.advanceTimersByTime(3000);
		mouse('mouseup', 2);
		expect([has(pack), has(wares), pack.hand?.item.count]).toEqual([had, stocked, 25]);
		to('grid', 0, 0);
		mouse('mousedown', 0);
		mouse('mouseup', 0);
		pack.add('coin', 500);
		const purse = sum(pack, 'coin');
		to('other', ware.x, ware.y);
		mouse('mousedown', 2);
		expect(purse - sum(pack, 'coin')).toBe(price(ware.item.item_ref as Ref) * ware.item.count);
	});
});

const has = (pack: Pack) => Object.fromEntries([...totals(pack)].sort());

describe('what is told of the buttons', () => {
	it('names both, in every window, within its height', () => {
		for (const [trades, sells] of [[false, false], [true, false], [true, true]]) {
			const all = HINTS(trades, sells).map(([, does]) => does);
			expect(all).toEqual(expect.arrayContaining(['half of a pile', 'one of the pile in hand, held: more']));
			const { pane } = layout(640, 480, { width: 10, height: 6 }, trades ? { width: 10, height: 6 } : undefined);
			expect(25 + (all.length - 1) * 30).toBeLessThan(pane.h);
		}
	});
});
