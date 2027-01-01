import { beforeEach, expect, it, vi } from 'vitest';
import type { Game } from '../game';
import { kept } from '../roster';
import { paused, Picker } from '../screens';
import { input } from './input';

/** Has whatever is asked of it, and does nothing. */
const all: never = new Proxy(function () {}, { get: (_, name) => (name === Symbol.toPrimitive ? () => 0 : name === Symbol.iterator ? () => [].values() : name === 'then' ? undefined : all), apply: () => all, construct: () => all, set: () => true }) as never;

beforeEach(() => void Object.assign(kept, { parts: null, halted: null, stale: false, changed: () => {} }));

function plays({ held = true, awake = true } = {}) {
	const hears = new Map<string, (e: object) => void>();
	const canvas = new Proxy({}, { get: (_, name) => (name === 'width' || name === 'clientWidth' ? 480 : name === 'addEventListener' ? (on: string, does: () => void) => hears.set(on, does) : all) });
	const page = { pointerLockElement: held ? canvas : null, hidden: false, hasFocus: () => true, exitPointerLock: vi.fn(), addEventListener: (on: string, does: () => void) => hears.set(on, does), querySelector: () => all, body: all, documentElement: all, createElement: () => all };
	vi.stubGlobal('document', page);
	vi.stubGlobal('addEventListener', (on: string, does: () => void) => hears.set(on, does));
	const saving = { tick: () => {}, now: vi.fn() };
	const keys = new Set<string>();
	const of = { awake, rest: new Picker(paused()), menu: null as object | null, map: null, book: null, realm: { in: false }, life: { dead: null }, keys, kick: false, stage: { canvas }, slot: null, blocking: false, me: { yaw: 1, pitch: 0 } };
	input(new Proxy(of, { get: (o, name) => (name in o ? o[name as keyof typeof o] : all), set: (o, name, now) => ((o as Record<PropertyKey, unknown>)[name] = now, true) }) as unknown as Game, saving);
	const says = (parts: typeof kept.parts) => {
		kept.parts = parts;
		kept.changed();
	};
	const presses = (code: string) => hears.get('keydown')!({ code, repeat: false, preventDefault: () => {} });
	const moves = (x: number, y: number) => hears.get('pointermove')!({ movementX: x, movementY: y, clientX: 0, clientY: 0 });
	return { game: of, page, presses, moves, saving, says };
}
const shown = (game: { rest: Picker }) => game.rest.screen.rows.map((r) => r.does);

it('nothing is done in a moment without a line, and play goes on by itself after it', () => {
	const { game, page, presses, saving, says } = plays();
	game.keys.add('KeyW');
	says('blink');
	expect([game.awake, game.keys.size, saving.now.mock.calls.length]).toEqual([true, 0, 1]);
	for (const code of ['KeyW', 'KeyF', 'Tab']) presses(code);
	expect([game.keys.size, game.kick, game.menu]).toEqual([0, false, null]);
	says(null);
	presses('KeyW');
	expect([game.awake, game.keys.has('KeyW'), page.exitPointerLock.mock.calls.length]).toEqual([true, true, 0]);
});

it('a longer one has a screen of its own, which is asked before it is left and goes by itself', () => {
	const { game, presses, says } = plays();
	says('blink');
	says('rejoins');
	expect([game.awake, shown(game)]).toEqual([false, ['leave']]);
	presses('Space');
	expect(shown(game), 'whoever was fighting has not left by that').toEqual(['back', 'quit']);
	presses('Space');
	expect(shown(game)).toEqual(['leave']);
	says('long');
	expect(shown(game)).toEqual(['leave']);
	says(null);
	expect(game.awake).toBe(true);
});

it('the mouse turns no view without a line, and turns it from there as play goes on', () => {
	const { game, moves, says } = plays();
	for (const why of ['blink', 'rejoins', 'long'] as const) {
		says(why);
		moves(40, 15);
		expect(game.me, why).toEqual({ yaw: 1, pitch: 0 });
	}
	says(null);
	expect(game.me).toEqual({ yaw: 1, pitch: 0 });
	moves(40, 15);
	const once = { yaw: 1 - game.me.yaw, pitch: -game.me.pitch };
	expect(once.yaw).toBeGreaterThan(0);
	const other = plays();
	other.moves(40, 15);
	expect(once, 'no more than by the same move without a break').toEqual({ yaw: 1 - other.game.me.yaw, pitch: -other.game.me.pitch });
});

it('nor does it move the pointer of a pack, a map or a book that was open', () => {
	const at = () => ({ x: 100, y: 100 });
	for (const open of ['menu', 'map', 'book'] as const) {
		const { game, moves, says } = plays();
		const up = at();
		Object.assign(game, { [open]: up });
		says('blink');
		moves(40, 15);
		expect([game[open], up], open).toEqual([up, at()]);
	}
});

it('whoever had paused, or has let go of the pointer since, is paused after it', () => {
	for (const awake of [true, false]) {
		const { game, page, says } = plays({ awake });
		says('rejoins');
		if (awake) page.pointerLockElement = null;
		says(null);
		expect([game.awake, shown(game)[0]]).toEqual([false, 'resume']);
	}
	const { game, says } = plays({ held: false });
	says('joins');
	says(null);
	expect(game.awake, 'who never had the pointer plays on without').toBe(true);
});
