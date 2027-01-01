import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { Game } from '../game';
import { Pack } from '../pack';
import { autosave, kept, owing, pends, sync } from '../roster';
import { belongs, read, type Save } from '../save';
import { Skills } from '../skill';
import { PAGE, tally } from '../tally';
import { online } from './online';
import { KNOWS } from './zone';

/** Has whatever is asked of it, and does nothing. */
const all = new Proxy(function () {}, { get: (_, name) => (name === Symbol.toPrimitive ? () => 0 : name === Symbol.iterator ? () => [].values() : name === 'then' ? undefined : all), apply: () => all, construct: () => all, set: () => true }) as unknown as Record<PropertyKey, never> & never;

/** The zone: its sheet of the character, the saves it keeps, and who has a line to it. */
const zone = vi.hoisted(() => ({ up: true, coins: 3, ack: 0, applied: [] as number[], joins: [] as { x: number; z: number }[], lines: [] as string[], heard: [] as number[][], revision: 1, save: null as object | null, puts: 0, sockets: [] as { readyState: number; onopen: () => void; onmessage: (e: object) => void; onclose: (() => void) | null }[] }));
const sheet = () => `${PAGE}\t${zone.ack}\t\t${zone.ack}\t1\tcoin:${zone.coins},iron-sword:1\t`;
const speaks = {
	knows: () => KNOWS,
	hear: () => new Float64Array(zone.heard.shift()!),
	plays: () => {},
	part: () => {},
	join: (_name: string, _token: string, x: number, _y: number, z: number) => (zone.joins.push({ x, z }), new Uint8Array(1)),
	owns: () => zone.lines.splice(0),
	deed: (_page: number, seq: number, _kind: number, _by: string, _refs: string[], changes: Int32Array) => {
		if (seq > zone.ack) {
			zone.applied.push(seq);
			[zone.ack, zone.coins] = [seq, zone.coins + changes[0]];
		}
		return new Uint8Array(1);
	},
	vitals: () => new Uint8Array(0),
};
vi.mock('./zone', async (was) => ({ ...(await was<object>()), offers: true, SERVER: 'wss://x/ws', fetches: async () => {}, zone: async () => new Proxy(speaks, { get: (of, name) => (name in of ? of[name as keyof typeof of] : all[name]) }) }));
vi.mock('../account', async (was) => ({ ...(await was<object>()), token: async () => 'x.y.z', holder: () => 'ann', known: 'ann' }));
const now = vi.hoisted(() => ({ keeps: (): object => ({}) }));
vi.mock('../save', async (was) => ({ ...(await was<object>()), keep: () => now.keeps() }));
vi.mock('./acts', async (was) => ({ ...(await was<object>()), acts: () => () => ({}) }));
vi.mock('./band', () => ({ band: () => [], goes: () => [], looks: () => [], pack: () => [] }));
vi.mock('./barter');
vi.mock('./cage');
vi.mock('./foes');
vi.mock('./gates');
vi.mock('./herd');
vi.mock('./marks');
vi.mock('./own');

const made = (coins: number, x: number): Save => {
	const pack = new Pack();
	pack.add('coin', coins);
	return { version: 1, seed: 3, when: Date.now(), at: { x: 1, z: 2 }, health: 50, kept: pack.kept, skills: {}, allies: [], outside: { drops: [], at: { x, z: 2, yaw: 1 } } } as unknown as Save;
};
const holds = (s: object | null) => {
	const save = s as Save;
	return [new Pack(structuredClone(save.kept)).count('coin'), save.outside!.at!.x];
};

beforeEach(() => {
	vi.useFakeTimers({ now: 1e12 });
	const storage = new Map<string, string>();
	vi.stubGlobal('localStorage', { getItem: (k: string) => storage.get(k) ?? null, setItem: (k: string, v: string) => void storage.set(k, v), removeItem: (k: string) => void storage.delete(k) });
	vi.stubGlobal('document', all);
	vi.stubGlobal('fetch', async (url: string, { method = 'GET', body }: { method?: string; body?: string } = {}) => {
		if (!zone.up) throw new TypeError('no answer');
		if (method === 'GET') return new Response(JSON.stringify({ saves: [{ slot: 0, revision: zone.revision, save: zone.save }] }));
		if (Number(/revision=(\d+)/.exec(url)![1]) !== zone.revision) return new Response(JSON.stringify({ revision: zone.revision }), { status: 409 });
		[zone.save, zone.puts] = [JSON.parse(body!), zone.puts + 1];
		return new Response(JSON.stringify({ revision: ++zone.revision }));
	});
	vi.stubGlobal('WebSocket', class {
		readyState = 1;
		onopen = () => {};
		onmessage = () => {};
		onclose: (() => void) | null = null;
		constructor() {
			zone.sockets.push(this);
		}
		send() {}
		close() {}
	});
});
afterEach(() => {
	vi.useRealTimers();
	vi.unstubAllGlobals();
});

it.each([['of 2 s', 2], ['of 5 min', 300]])('a break %s leaves the goods, the save and the place as they were, and what was owed is sent once', async (_, seconds) => {
	Object.assign(zone, { up: true, coins: 3, ack: 0, applied: [], joins: [], lines: [], heard: [], revision: 1, puts: 0, sockets: [], save: made(3, 20) });
	Object.assign(kept, { parts: null, halted: null, ended: false, stale: false, line: null, turns: false, again: vi.fn(), changed: () => {} });
	belongs('ann');
	await sync();
	const pack = new Pack(structuredClone(read(0)!.kept));
	const feet = { x: 20, y: 3, z: 2, grounded: true };
	const parts = { awake: true, slot: 0, feet, due: null, outside: true, seed: 3, me: { yaw: 1, pitch: 0 }, life: { dead: null, now: 5, most: 5 }, realm: { in: false }, led: null, rolls: null, flies: null, rides: null, pack, skills: new Skills(), dig: {}, smith: {}, trades: [], warren: { marks: () => [] }, lies: { valley: all, dungeon: all } };
	const game = new Proxy(parts, { get: (of, name) => (name in of ? of[name as keyof typeof of] : all), set: (of, name, to) => ((of as Record<PropertyKey, unknown>)[name] = to, true) }) as unknown as Game;
	now.keeps = () => made(pack.count('coin'), feet.x);
	tally.opens(game, owing(0));
	const [saving, others] = [autosave(game, read(0)!), online(game, all)];
	let played = 0;

	/** The zone's side of a frame: it seats whoever calls and answers what was said. */
	const answers = () => {
		const socket = zone.sockets.at(-1);
		if (!zone.up || !socket?.onclose) return;
		const says = (...what: number[]) => (zone.heard.push(what), socket.onmessage({ data: new ArrayBuffer(1) }));
		if (zone.joins.length < zone.sockets.length) {
			socket.onopen();
			says(1, 4);
			zone.lines.push(sheet());
			says(5);
		}
		says(2, 0, 8);
		zone.lines.push(`${PAGE}\t${zone.ack}\t\t${zone.ack}\t1`);
		says(5);
	};
	/** As the loop of src/main.ts goes, with a player who walks on and finds a coin a second for as long as they are let. */
	const goes = async (time: number, until = () => false) => {
		for (let t = 0; t < time && !until(); t += 0.05) {
			await vi.advanceTimersByTimeAsync(50);
			answers();
			others.pass(0.05);
			const dt = pends() ? 0 : 0.05;
			played += dt;
			feet.x += dt;
			if (dt && Math.floor(played) > Math.floor(played - dt)) pack.add('coin', 1);
			tally.tick(0.05);
			others.tell();
			if (!pends()) saving.tick();
		}
	};

	await goes(20);
	expect([pends(), kept.halted, zone.coins]).toEqual([false, null, pack.count('coin')]);
	expect(zone.puts).toBeGreaterThan(0);

	// The line goes with something done that never went.
	zone.up = false;
	pack.add('coin', 7);
	tally.tick(1);
	zone.sockets.at(-1)!.onclose!();
	others.pass(0.05);
	saving.now();
	const was = { coins: pack.count('coin'), x: feet.x, played, sockets: zone.sockets.length };
	expect([pends(), zone.coins < was.coins, owing(0).length > 0]).toEqual([true, true, true]);
	expect(holds(read(0))).toEqual([was.coins, was.x]);

	await goes(seconds);
	expect({ coins: pack.count('coin'), x: feet.x, played }).toEqual({ coins: was.coins, x: was.x, played: was.played });
	expect(kept.parts).toBe(seconds < 30 ? 'rejoins' : 'long');

	zone.up = true;
	const from = Date.now();
	await goes(10, () => !pends());
	expect([pends(), kept.halted, vi.mocked(kept.again).mock.calls.length]).toEqual([false, null, 0]);
	expect(Date.now() - from, 'the player waits no longer than for the next try').toBeLessThanOrEqual(3100);
	expect(zone.joins.at(-1)!.x).toBeCloseTo(was.x);
	await goes(0.5);
	expect([zone.coins, owing(0)]).toEqual([pack.count('coin'), expect.anything()]);
	await goes(15);
	expect(zone.coins).toBe(pack.count('coin'));
	expect(zone.applied).toEqual([...new Set(zone.applied)]);
	expect(pack.count('coin')).toBe(was.coins + Math.floor(played) - Math.floor(was.played));

	saving.now();
	await vi.advanceTimersByTimeAsync(100);
	expect(holds(zone.save)).toEqual([pack.count('coin'), feet.x]);
	expect(feet.x).toBeGreaterThan(was.x);
});
