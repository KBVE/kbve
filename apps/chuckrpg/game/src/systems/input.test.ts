import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Game } from '../game';
import { Life } from '../health';
import { CELL, layout } from '../menu';
import { Pack } from '../pack';
import { kept } from '../roster';
import { paused, type Screen } from '../screens';
import { shopOf, stock } from '../shop';
import { input } from './input';

const canvas = Object.assign(new EventTarget(), { width: 854, height: 480, clientWidth: 854, clientHeight: 480, style: {} });
let page: EventTarget & { pointerLockElement: unknown };
let win: EventTarget;

/** A shop that is open, with the pointer on its first ware, and what the player has paid. */
function open() {
	const pack = new Pack();
	pack.add('coin', 500);
	const had = pack.count('coin');
	const shop = shopOf('smith');
	const wares = stock(shop);
	const game = {
		awake: true, map: null, book: null, photo: null, trades: [], aims: {}, hands: {}, feet: {}, me: {}, warren: {}, keys: new Set(), stage: { canvas }, pack, life: new Life(), rest: { show() {}, screen: { rows: [] } },
		menu: { x: 0, y: 0, with: { pack: wares, name: '', e: -1, shop } },
	} as unknown as Game;
	const at = layout(canvas.width, canvas.height, pack.grid, wares.grid);
	const [ware] = wares.grid.placed;
	const to = (x: number, y: number) => Object.assign(game.menu!, { x, y });
	const theirs = () => to(at.other.x + (ware.x + 0.5) * CELL, at.other.y + (ware.y + 0.5) * CELL);
	input(game, Object.assign(() => {}, { now() {} }) as unknown as Parameters<typeof input>[1]);
	theirs();
	return { game, theirs, mine: () => to(at.grid.x + 9.5 * CELL, at.grid.y + 0.5 * CELL), paid: () => had - pack.count('coin') };
}
const mouse = (what: 'mousedown' | 'mouseup', button = 0) => (what === 'mousedown' ? canvas : win).dispatchEvent(Object.assign(new Event(what), { button }));

describe('a button on a ware', () => {
	beforeEach(() => {
		// The page looks 120 ms after the pointer is given back, when its document is gone here.
		vi.useFakeTimers();
		win = new EventTarget();
		page = Object.assign(new EventTarget(), { pointerLockElement: canvas as unknown, hasFocus: () => false, hidden: false });
		vi.stubGlobal('document', page);
		vi.stubGlobal('addEventListener', win.addEventListener.bind(win));
	});
	afterEach(() => {
		vi.useRealTimers();
		vi.unstubAllGlobals();
	});

	it('buys it once it is let go', () => {
		const { paid } = open();
		mouse('mousedown');
		expect(paid()).toBe(0);
		mouse('mouseup');
		expect(paid()).toBeGreaterThan(0);
	});

	it.each([
		['another window is looked at', () => win.dispatchEvent(new Event('blur'))],
		[
			'the pointer is given back',
			() => {
				page.pointerLockElement = null;
				page.dispatchEvent(new Event('pointerlockchange'));
				page.pointerLockElement = canvas;
			},
		],
	])('buys nothing any more once %s', (_, looks) => {
		const { game, theirs, mine, paid } = open();
		mouse('mousedown');
		looks();
		mouse('mouseup');
		expect([paid(), game.menu!.ware]).toEqual([0, undefined]);
		mine();
		mouse('mousedown');
		mouse('mouseup');
		theirs();
		mouse('mouseup');
		expect(paid()).toBe(0);
	});

	it('is the left one', () => {
		const { game, mine, paid } = open();
		mouse('mousedown', 1);
		mouse('mouseup', 1);
		expect(game.menu!.ware).toBeUndefined();
		mine();
		mouse('mousedown');
		mouse('mouseup');
		expect(paid()).toBe(0);
	});
});

describe('a page of another release', () => {
	beforeEach(() => {
		win = new EventTarget();
		page = Object.assign(new EventTarget(), { pointerLockElement: null as unknown, hasFocus: () => false, hidden: false, exitPointerLock() {} });
		vi.stubGlobal('document', page);
		vi.stubGlobal('addEventListener', win.addEventListener.bind(win));
	});
	afterEach(() => {
		kept.lacks = false;
		kept.parts = null;
		vi.unstubAllGlobals();
	});

	it('is saved and stands still until it is loaded again, and keeps what is open', () => {
		const { game } = open();
		const shown: string[][] = [];
		Object.assign(game.rest, { show: (s: Screen) => shown.push(s.rows.map((r) => r.does)) });
		kept.changed();
		expect([game.awake, shown]).toEqual([true, []]);
		kept.parts = 'old';
		kept.changed();
		expect([game.awake, game.menu === null, shown]).toEqual([false, false, [['again', 'leave']]]);
		kept.changed();
		expect([game.awake, shown.length]).toEqual([false, 1]);
	});

	it('that lacks a file alone is not stopped, and can be loaded again from the menu', () => {
		const { game } = open();
		const shown: string[][] = [];
		Object.assign(game.rest, { screen: paused(), show: (s: Screen) => shown.push(s.rows.map((r) => r.does)) });
		kept.lacks = true;
		kept.changed();
		expect([game.awake, shown]).toEqual([true, []]);
		game.awake = false;
		kept.changed();
		expect(shown).toHaveLength(1);
		expect(shown[0].slice(0, 2)).toEqual(['resume', 'again']);
	});
});
