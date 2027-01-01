import { PerspectiveCamera, Vector3 } from 'three';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { Game } from '../game';
import { Pack } from '../pack';
import { kept, owing, pends, sync } from '../roster';
import { belongs } from '../save';
import { Skills } from '../skill';
import { tally } from '../tally';
import { online } from './online';
import { KNOWS } from './zone';

/** Has whatever is asked of it, and does nothing. */
const all = new Proxy(function () {}, { get: (_, name) => (name === Symbol.toPrimitive ? () => 0 : name === Symbol.iterator ? () => [].values() : name === 'then' ? undefined : all), apply: () => all, construct: () => all, set: () => true }) as unknown as Record<PropertyKey, never> & never;

type Socket = { readyState: number; onopen: () => void; onmessage: (e: object) => void; onclose: (() => void) | null };
interface One {
	id: number;
	name: string;
	x: number;
	blows?: number;
	/** Whether they are far off, and only where they are is told. */
	dot?: boolean;
}
const zone = vi.hoisted(() => ({ up: true, tick: 0, there: [] as object[], changes: 1, heard: [] as number[][], sockets: [] as unknown[] }));
const there = () => zone.there as One[];
const speaks = {
	knows: () => KNOWS,
	hear: () => new Float64Array(zone.heard.shift()!),
	plays: () => {},
	part: () => {},
	join: () => new Uint8Array(1),
	vitals: () => new Uint8Array(0),
	owns: () => [],
	changes: () => zone.changes,
	members: () => there().map(({ id, name }) => [id, 0, name, '', 0, 'iron-sword', 'rags'].join('\t')),
	others: () => there().flatMap(({ id, x, blows = 0, dot }) => [id, 0, x, 0, 0, 0, 0, 0, 0, dot ? 0 : blows, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, dot ? 0 : 1]),
};
vi.mock('./zone', async (was) => ({ ...(await was<object>()), offers: true, SERVER: 'wss://x/ws', fetches: async () => {}, zone: async () => new Proxy(speaks, { get: (of, name) => (name in of ? of[name as keyof typeof of] : all[name]) }) }));
vi.mock('../account', async (was) => ({ ...(await was<object>()), token: async () => 'x.y.z', holder: () => 'ann', known: 'ann' }));
vi.mock('./acts', async (was) => ({ ...(await was<object>()), acts: () => () => ({}) }));
vi.mock('./band', () => ({ band: () => [], goes: () => [], looks: () => [], pack: () => [] }));
vi.mock('./barter');
vi.mock('./cage');
vi.mock('./foes');
vi.mock('./gates');
vi.mock('./herd');
vi.mock('./marks');
vi.mock('./own');

/** The bodies of others that are there, and all the blows each was seen to have struck. */
const bodies = vi.hoisted(() => new Map<string, { name: string; held: string; blows: Set<number> }>());
vi.mock('./fellow', () => ({
	Fellow: class {
		at = new Vector3();
		over = new Vector3();
		eyes = new Vector3();
		visible = true;
		risen = null;
		constructor(_: unknown, __: unknown, private readonly id: string, name: string, ___: unknown, look: { held: string }) {
			bodies.set(id, { name, held: look.held, blows: new Set() });
		}
		update(_: number, { seen }: { seen: { x: number; blows: number } }) {
			this.at.x = seen.x;
			bodies.get(this.id)!.blows.add(seen.blows);
		}
		dispose() {
			bodies.delete(this.id);
		}
	},
}));

beforeEach(() => {
	vi.useFakeTimers({ now: 1e12 });
	bodies.clear();
	Object.assign(zone, { up: true, tick: 0, heard: [], sockets: [] });
	Object.assign(kept, { parts: null, halted: null, ended: false, stale: false, line: null, turns: false, again: vi.fn(), changed: () => {} });
	const storage = new Map<string, string>();
	vi.stubGlobal('localStorage', { getItem: (k: string) => storage.get(k) ?? null, setItem: (k: string, v: string) => void storage.set(k, v), removeItem: (k: string) => void storage.delete(k) });
	vi.stubGlobal('document', all);
	vi.stubGlobal('ImageData', class {
		data = { set() {} };
	});
	vi.stubGlobal('fetch', async () => new Response(JSON.stringify({ saves: [] })));
	vi.stubGlobal('WebSocket', class {
		readyState = 1;
		onopen = () => {};
		onmessage = () => {};
		onclose = null;
		constructor() {
			zone.sockets.push(this);
		}
		send() {}
		close() {}
	});
	vi.spyOn(console, 'error').mockImplementation((_, e) => {
		throw e;
	});
});
afterEach(() => {
	tally.tells = null;
	vi.useRealTimers();
	vi.restoreAllMocks();
	vi.unstubAllGlobals();
});

it.each([['of 2 s', 2], ['of 5 min', 300]])('after a break %s who is near has a body at once, who is far is on the map, and who left is gone', async (_, seconds) => {
	belongs('ann');
	await sync();
	const parts = { awake: true, slot: 0, feet: { x: 0, y: 0, z: 0, grounded: true }, due: null, outside: true, seed: 3, me: { yaw: 1, pitch: 0 }, life: { dead: null, now: 5, most: 5 }, realm: { in: false }, led: null, rolls: null, flies: null, rides: null, pack: new Pack(), skills: new Skills(), dig: {}, smith: {}, trades: [], fellows: [], trains: [], others: [], eyes: [], stops: null, warren: { marks: () => [] }, stage: { canvas: { width: 640, clientWidth: 640, clientHeight: 480 }, camera: new PerspectiveCamera(), world: all }, lies: { valley: all, dungeon: all }, lying: { hears: () => {}, parts: () => {}, on: null, landed: [] } };
	const game = new Proxy(parts, { get: (of, name) => (name in of ? of[name as keyof typeof of] : all), set: (of, name, to) => ((of as Record<PropertyKey, unknown>)[name] = to, true) }) as unknown as Game;
	tally.opens(game, owing(0));
	const others = online(game, all);
	const joined = new Set<unknown>();
	const goes = async (time: number, until = () => false) => {
		for (let t = 0; t < time && !until(); t += 0.05) {
			await vi.advanceTimersByTimeAsync(50);
			const socket = zone.sockets.at(-1) as Socket | undefined;
			const says = (...what: number[]) => (zone.heard.push(what), socket!.onmessage({ data: new ArrayBuffer(1) }));
			if (zone.up && socket?.onclose) {
				if (!joined.has(socket)) {
					joined.add(socket);
					socket.onopen();
					says(1, 4);
				}
				says(2, 0, (zone.tick += 2));
			}
			others.pass(0.05);
			others.tell();
		}
	};
	const map = () => game.others.map(({ name, x }) => [name, x]);
	const seen = () => [...bodies.values()].map(({ name, held, blows }) => [name, held, [...blows]]).sort();

	zone.there = [{ id: 2, name: 'bob', x: 3, blows: 5 }, { id: 3, name: 'cid', x: 300, blows: 37, dot: true }, { id: 4, name: 'dan', x: -4 }, { id: 5, name: 'eve', x: 9, blows: 2 }] satisfies One[];
	await goes(3);
	expect(pends()).toBe(false);
	expect(map()).toEqual([['bob', 3], ['cid', 300], ['dan', -4], ['eve', 9]]);
	expect(seen()).toEqual([['bob', 'iron-sword', [5]], ['dan', 'iron-sword', [0]], ['eve', 'iron-sword', [2]]]);

	zone.up = false;
	(zone.sockets.at(-1) as Socket).onclose!();
	expect([map(), seen()]).toEqual([[], []]);
	zone.there = [{ id: 2, name: 'bob', x: 5, blows: 8 }, { id: 3, name: 'cid', x: 100, blows: 41 }, { id: 5, name: 'eve', x: 400, dot: true }, { id: 7, name: 'fay', x: 6, blows: 1 }] satisfies One[];
	await goes(seconds);
	expect([pends(), map(), seen()]).toEqual([true, [], []]);

	zone.up = true;
	await goes(10, () => !pends());
	expect(map()).toEqual([['bob', 5], ['cid', 100], ['eve', 400], ['fay', 6]]);
	// One a frame is made, and who is further off is moved in every fourth.
	await goes(0.1);
	expect([...bodies.keys()].sort()).toEqual(['2/0', '3/0', '7/0']);
	await goes(0.2);
	expect(seen()).toEqual([['bob', 'iron-sword', [8]], ['cid', 'iron-sword', [41]], ['fay', 'iron-sword', [1]]]);
});
