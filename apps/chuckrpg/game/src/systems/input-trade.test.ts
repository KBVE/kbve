import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Game } from '../game';
import { Pack } from '../pack';
import { input } from './input';

/** What is about that E is for, by who tells of it. */
const near = vi.hoisted(() => ({ on: '' as string, asked: 0 }));
const is = vi.hoisted(() => (name: string, yes: unknown = {}, no: unknown = null) => () => (near.on === name ? yes : no));
vi.mock('./sword', () => ({ shed: is('sword'), spent: is('arrows', [1], []) }));
vi.mock('./spoils', () => ({ spoils: is('body') }));
vi.mock('./necromancy', () => ({ rite: is('rite', { gives: true }) }));
vi.mock('./portraits', () => ({ hung: is('portrait') }));
vi.mock('./torch', () => ({ hanging: is('hanging torch'), lying: is('torch') }));
vi.mock('./carry', () => ({ before: is('limb') }));
vi.mock('./surface', () => ({ kneeling: is('altar', true, false) }));
vi.mock('./folk', () => ({ met: is('villager', 1) }));
vi.mock('./allies', () => ({ spoken: is('ally', 1) }));
vi.mock('./fixtures', () => ({ at: is('bench') }));
vi.mock('./clerk', () => ({ served: is('clerk', true, false) }));
vi.mock('./barter', () => ({ proposes: () => (near.on !== 'nobody' && near.asked++, near.on !== 'nobody') }));
vi.mock('../game', async (all) => ({ ...(await all<object>()), entry: is('door') }));

const canvas = Object.assign(new EventTarget(), { width: 854, height: 480, clientWidth: 854, clientHeight: 480, style: {} });
let win: EventTarget;
const key = (code: string) => win.dispatchEvent(Object.assign(new Event('keydown'), { code, repeat: false }));

function play(more: object = {}) {
	const barter = { asks: true, accepts: vi.fn(() => barter.asks) };
	const game = {
		awake: true, map: null, book: null, menu: null, trades: [], aims: {}, hands: {}, me: {}, feet: {}, keys: new Set<string>(), stage: { canvas }, pack: new Pack(), life: { dead: null }, realm: { in: false }, outside: true, dig: { at: null, out: false }, smith: {}, altar: { talk: null }, desk: {}, speaks: {}, torch: {}, thing: null, web: null, wild: null, carries: null, rest: {}, warren: { ahead: is('shrine') }, barter, ...more,
	} as unknown as Game;
	input(game, Object.assign(() => {}, { now() {} }) as unknown as Parameters<typeof input>[1]);
	return { barter, game };
}

describe('E beside another player', () => {
	beforeEach(() => {
		win = new EventTarget();
		vi.stubGlobal('document', Object.assign(new EventTarget(), { pointerLockElement: canvas, hasFocus: () => false, hidden: false }));
		vi.stubGlobal('addEventListener', win.addEventListener.bind(win));
		Object.assign(near, { on: '', asked: 0 });
	});
	afterEach(() => vi.unstubAllGlobals());

	it('asks them to trade, out in the valley and below, and does not throw the torch', () => {
		for (const outside of [true, false]) {
			near.asked = 0;
			const { game } = play({ outside });
			key('KeyE');
			expect([near.asked, game.torch.asked]).toEqual([1, undefined]);
			win = new EventTarget();
			vi.stubGlobal('addEventListener', win.addEventListener.bind(win));
		}
	});

	it('goes to all that is nearer first', () => {
		const both = ['sword', 'arrows', 'body', 'rite', 'portrait', 'torch', 'limb', 'altar', 'door', 'ally'];
		const wheres: [boolean, string[]][] = [[true, [...both, 'villager']], [false, [...both, 'hanging torch', 'bench', 'clerk', 'shrine']]];
		for (const [outside, all] of wheres)
			for (const on of all) {
				win = new EventTarget();
				vi.stubGlobal('addEventListener', win.addEventListener.bind(win));
				Object.assign(near, { on, asked: 0 });
				play({ outside });
				key('KeyE');
				expect(near.asked, `${on} ${outside}`).toBe(0);
			}
	});

	it('throws the torch where there is nobody', () => {
		near.on = 'nobody';
		const { game } = play();
		key('KeyE');
		expect(game.torch.asked).toBe(true);
	});
});

describe('Y', () => {
	beforeEach(() => {
		win = new EventTarget();
		vi.stubGlobal('document', Object.assign(new EventTarget(), { pointerLockElement: canvas, hasFocus: () => false, hidden: false }));
		vi.stubGlobal('addEventListener', win.addEventListener.bind(win));
	});
	afterEach(() => vi.unstubAllGlobals());

	it('says yes to who asks, and agrees at the table', () => {
		const { barter, game } = play();
		key('KeyY');
		expect(barter.accepts).toHaveBeenCalledTimes(1);
		const agrees = vi.fn();
		game.menu = { x: 0, y: 0, with: { pack: new Pack(), name: '', e: -1, table: { agrees } } } as unknown as Game['menu'];
		key('KeyY');
		expect([agrees.mock.calls.length, barter.accepts.mock.calls.length]).toEqual([1, 1]);
	});

	it('is nothing to a guest', () => {
		const { game } = play({ barter: null });
		key('KeyY');
		expect(game.menu).toBeNull();
	});
});
