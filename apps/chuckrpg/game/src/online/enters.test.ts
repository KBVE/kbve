import { expect, it, vi } from 'vitest';
import type { Game } from '../game';
import { settings } from '../settings';
import { online } from './online';
import { Own } from './own';

/** Has whatever is asked of it, and does nothing. */
const all: never = new Proxy(function () {}, { get: (_, name) => (name === Symbol.toPrimitive ? () => 0 : name === Symbol.iterator ? () => [].values() : name === 'then' ? undefined : all), apply: () => all, construct: () => all, set: () => true }) as never;
const { entered } = vi.hoisted(() => ({ entered: [] as (() => { x: number; y: number; z: number })[] }));
vi.mock('./link', () => ({ Link: class { on = false; leave() {} send() {} waits() {} wakes() {} enter(from: (typeof entered)[number]) { entered.push(from); } } }));
vi.mock('./zone', async (was) => ({ ...(await was<object>()), offers: true, fetches: async () => {}, zone: async () => all }));
vi.mock('../account', async (was) => ({ ...(await was<object>()), token: async () => 'theirs' }));
vi.mock('./acts', async (was) => ({ ...(await was<object>()), acts: () => () => ({}) }));
vi.mock('./band');
vi.mock('./cage');
vi.mock('./foes');
vi.mock('./gates');
vi.mock('./herd');
vi.mock('./marks');
vi.mock('./own');
vi.mock('./teller');
vi.stubGlobal('document', all);

it('one who waits for the floors of a house comes in as high as they were, and else as they stand', async () => {
	settings.alone = false;
	const feet = { x: 1, y: 3, z: 2 };
	const parts = { feet, due: { x: 1, y: 6.5, z: 2 } as Game['due'], outside: true, realm: { in: false }, slot: null, seed: 3, flies: null };
	const game = new Proxy(parts, { get: (of, name) => (name in of ? of[name as keyof typeof of] : all) }) as unknown as Game;
	const { pass } = online(game, all);
	pass(0.1);
	await vi.waitFor(() => {
		pass(0.1);
		expect(entered).toHaveLength(1);
	});
	const [from] = entered;
	expect(from()).toMatchObject({ x: 1, y: 6.5, z: 2 });
	expect(vi.mocked(Own.prototype.asks)).toHaveBeenCalledWith(expect.objectContaining({ x: 1, z: 2 }));
	parts.due = null;
	expect(from()).toMatchObject({ x: 1, y: 3, z: 2 });
});
