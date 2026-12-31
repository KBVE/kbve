import { addComponent, addEntity, createWorld, removeEntity } from 'bitecs';
import { Object3D, PerspectiveCamera, Scene, Vector3 } from 'three';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { Body, Enemy, Hunts, In, Side, type Game } from '../game';
import { SETS_OUT, chance } from '../raid';
import { settings } from '../settings';
import { turns } from '../search';
import { ZoneRefusalKind } from '../rows';
import { home } from '../systems/foes';
import { raids } from '../systems/raids';
import { robs } from '../systems/spoils';
import { belongings } from '../belongings';
import type { Ref } from '../pack';
import { online } from './online';

interface Line {
	readyState: number;
	send: () => void;
	close: () => void;
	onopen: () => void;
	onmessage: (of: { data: ArrayBuffer }) => void;
	onclose: () => void;
}

/** What the zone says: the numbers of a frame, what is told of foes, and who of them there is. */
const zone = vi.hoisted(() => ({ hears: [] as number[][], fights: [] as string[], foes: [] as { id: string; x: number; z: number }[] }));
vi.mock('./zone', async (real) => {
	const none = () => new Uint8Array();
	const said: Record<string, () => unknown> = {
		hear: () => Float64Array.from(zone.hears.shift()!),
		fights: () => zone.fights.splice(0),
		foe_names: () => zone.foes.map(({ id }) => `${id}\tbandit\t0`),
		foes: () => Float64Array.from(zone.foes.flatMap(({ x, z }) => [x, 0, z, ...Array(9).fill(0)])),
		me: () => new Float32Array(16), changes: () => 0, swung: () => 0, corrections: () => 0,
	};
	for (const none of ['things', 'lies', 'marks', 'members', 'owns']) said[none] = () => [];
	for (const none of ['others', 'creatures', 'bites']) said[none] = () => new Float64Array();
	const client = new Proxy({}, { get: (_, name: string) => (name === 'then' ? undefined : (said[name] ?? none)) });
	return { ...(await real<typeof import('./zone')>()), DEV: true, SERVER: 'ws://zone', offers: true, fetches: async () => {}, zone: async () => client };
});
vi.mock('../account', async (real) => ({ ...(await real<typeof import('../account')>()), known: null, token: async () => null }));
vi.mock('../systems/foes', async (real) => {
	const none = () => {};
	const homes: string[] = [];
	return {
		...(await real<typeof import('../systems/foes')>()),
		arm: none, home: (e: number) => homes[e] ?? '', send: (_: Game, e: number) => void (In[e] = 'valley'),
		remove: (game: Game, e: number) => {
			const { x, z } = Enemy[e].at;
			removeEntity(game.ecs, e);
			for (const of of [Enemy, Body, Side, In, Hunts]) delete of[e];
			return { id: homes[e], kind: 'bandit', at: { x, z }, yaw: 0, gone: 0 };
		},
		dwells: (game: Game, who: { id: string; at: { x: number; z: number } }) => {
			const e = addEntity(game.ecs);
			for (const c of [Enemy, Body, Side, In]) addComponent(game.ecs, e, c);
			const figure = new Object3D();
			figure.position.set(who.at.x, 0, who.at.z);
			const body = { figure, at: figure.position, fallen: null, limbs: [], gone: 0, kind: 'bandit', struck: 0, shots: 0, hits: 0, by: null, way: null as Vector3 | null, walk: (way: Vector3 | null, pace: number) => void (body.way = way && way.clone().multiplyScalar(pace)), raise: none };
			[homes[e], Enemy[e], Body[e], Side[e], In[e]] = [who.id, body as never, {} as never, 'foe', 'dungeon'];
			return e;
		},
	};
});

const sockets: Line[] = [];
beforeEach(() => {
	vi.useFakeTimers();
	vi.stubGlobal('document', { addEventListener: () => {}, createElement: () => ({ getContext: () => null }), hidden: false });
	vi.stubGlobal('location', { search: '' });
	vi.stubGlobal('WebSocket', function () {
		const line = { readyState: 1, send: () => {}, close: () => {} } as Line;
		sockets.push(line);
		return line;
	});
	settings.alone = false;
	vi.spyOn(console, 'error');
});
afterEach(() => {
	expect(console.error).not.toHaveBeenCalled();
	vi.restoreAllMocks();
	vi.useRealTimers();
	vi.unstubAllGlobals();
	for (const of of [Enemy, Body, Side, In, Hunts]) of.length = 0;
	for (const of of [sockets, zone.hears, zone.fights, zone.foes]) of.length = 0;
});

const NIGHT = 48 + SETS_OUT[0] + chance(2) * (SETS_OUT[1] - SETS_OUT[0]) + 0.01;
const DT = 1 / 30;
function make() {
	const none = () => {};
	const flown = { mesh: new Object3D(), list: [], update: none, take: none, loose: none };
	const lies = { arrows: { elsewhere: () => flown }, ground: {}, gore: { forget: none }, brands: {} };
	const game = {
		ecs: createWorld(), hours: 48, feet: new Vector3(20, 0, 75), eyes: [], marches: new Set(), outside: true, slot: null, seed: 7, realm: { in: false }, kinds: { bandit: {} }, rising: new Set(), hounds: [], minions: [], herd: [], keys: new Set(), entrances: new Map(),
		pack: { news: [] as string[], worn: { by_slot: {} }, kept: {}, regains: () => {} }, gore: { near: () => null }, stage: { camera: new PerspectiveCamera(), world: new Scene(), canvas: {} }, lies: { valley: lies, dungeon: lies }, warren: { marks: () => [], swung: () => 0, swing: none },
		energy: {}, mana: {}, me: { yaw: 0, pitch: 0 }, hands: { move: null, touch: null, works: null, left: {}, armed: false }, legs: { kick: null }, dig: {}, rolls: null, spell: 'spark', life: { now: 100, dead: null }, aims: { archer: { phase: '', shows: 0 } }, lying: { on: null, hears: none, parts: none, landed: [], heaps: new Map() },
		arbiter: null, ledger: null, host: null, flock: null, haunts: null, fray: null, lairs: new Map(), fellows: [], others: [],
	} as unknown as Game;
	const [line, raid] = [online(game, new Scene()), raids(game, new Scene())];
	/** Goes on for `seconds`. */
	const plays = async (seconds: number, each = () => {}) => {
		for (let k = 0; k < seconds / DT; k++) {
			turns.frame();
			line.pass(DT);
			raid(DT, 0);
			for (const { at, way } of Enemy.filter(Boolean) as unknown as { at: Vector3; way: Vector3 | null }[]) if (way) at.addScaledVector(way, DT);
			await vi.advanceTimersByTimeAsync(DT * 1000);
			each();
		}
	};
	const raiders = () => Object.keys(Enemy).map(Number).filter((e) => home(e).startsWith('raid '));
	return { game, plays, raiders };
}
/** Those who came with the raid, once all three have a body. */
async function raided({ game, plays, raiders }: ReturnType<typeof make>) {
	await plays(11);
	game.hours = NIGHT;
	for (let k = 0; k < 90 && raiders().length < 3; k++) await plays(1);
	expect(raiders()).toHaveLength(3);
	return raiders().map((e) => Enemy[e]);
}
const places = () => Object.values(Enemy).map(({ at }) => at.toArray());
const last = () => sockets.at(-1)!;
function says(...frame: number[]): void {
	zone.hears.push(frame);
	last().onmessage({ data: new ArrayBuffer(1) });
}
const [WELCOME, SNAPSHOT, REFUSAL] = [1, 2, 3];

/** What becomes of each try to reach the zone. */
const FAILS: [string, (line: Line) => void][] = [
	['is not there at all', (line) => line.onclose()],
	['lets go of the line before it has said anything', (line) => (line.onopen(), line.onclose())],
	['has no room', (line) => (line.onopen(), zone.hears.push([REFUSAL, ZoneRefusalKind.full]), line.onmessage({ data: new ArrayBuffer(1) }))],
];

it.each(FAILS)('a raid goes on as on a page that plays alone while the zone %s', async (_, fails) => {
	settings.alone = true;
	const alone = make();
	await raided(alone);
	await alone.plays(40);
	const want = places();
	expect(sockets).toHaveLength(0);
	for (const of of [Enemy, Body, Side, In, Hunts]) of.length = 0;

	settings.alone = false;
	const page = make();
	let tries = 0;
	const each = () => {
		for (; tries < sockets.length; tries++) fails(sockets[tries]);
	};
	const { plays } = page;
	page.plays = (seconds) => plays(seconds, each);
	const came = await raided(page);
	const before = tries;
	await page.plays(40);
	expect(tries, 'tries during the raid').toBeGreaterThan(before);
	const are = page.raiders().map((e) => Enemy[e]);
	expect(are.length === 3 && are.every((foe, i) => foe === came[i]), 'the same bodies, as hurt as they were').toBe(true);
	places().forEach((at, i) => expect(Math.hypot(...at.map((v, k) => v - want[i][k]))).toBeLessThan(0.1));
});

it('raiders are the zone\'s once it answers, and are there once', async () => {
	const page = make();
	const came = await raided(page);
	last().onopen();
	zone.fights.push('anew');
	says(WELCOME, 4, 0);
	await page.plays(1);
	expect(page.raiders(), 'before it has told where its own are').toEqual([]);
	zone.foes.push(...[0, 1, 2].map((n) => ({ id: `raid 2 ${n}`, x: 20 + n, z: 80 })));
	says(SNAPSHOT, 0, 30);
	await page.plays(1);
	expect(page.raiders().map(home).sort()).toEqual(['raid 2 0', 'raid 2 1', 'raid 2 2']);
	for (const e of page.raiders()) expect(came).not.toContain(Enemy[e]);
});

it('a raid the zone has answered for does not come back when the line falls', async () => {
	const page = make();
	await raided(page);
	last().onopen();
	zone.fights.push('anew');
	says(WELCOME, 4, 0);
	await page.plays(1);
	last().onclose();
	await page.plays(20);
	expect(page.raiders()).toEqual([]);
});

it('raiders nobody has seen yet are the zone\'s too once it answers', async () => {
	const page = make();
	await page.plays(11);
	page.game.hours = NIGHT;
	await page.plays(1);
	expect(page.raiders()).toEqual([]);
	last().onopen();
	zone.fights.push('anew');
	says(WELCOME, 4, 0);
	await page.plays(90);
	expect(page.raiders()).toEqual([]);
});

it('one of the zone\'s that was after the player when the line fell goes once it gives up', async () => {
	const page = make();
	page.game.hours = NIGHT;
	await page.plays(1);
	last().onopen();
	zone.fights.push('anew');
	says(WELCOME, 4, 0);
	zone.foes.push({ id: 'raid 2 0', x: 20, z: 80 });
	says(SNAPSHOT, 0, 30);
	await page.plays(1);
	const [e] = page.raiders();
	Hunts[e] = 1 as never;
	last().onclose();
	expect(page.raiders()).toEqual([e]);
	delete Hunts[e];
	const tries = sockets.length;
	await page.plays(3);
	expect(sockets.length).toBeGreaterThan(tries);
	last().onclose();
	expect(page.raiders()).toEqual([]);
});

it('a raider searched without a line has no more on it when the zone has one of the same name', () => {
	const id = 'raid 2 0';
	const has = () => belongings('bandit', id, { arrows: 0, bow: false, worn: 0 });
	const refs = (pack: ReturnType<typeof has>) => pack.grid.placed.map(({ item }) => `${item.item_ref} ${item.count}`).sort();
	const game = { host: null, robbed: new Map() } as unknown as Pick<Game, 'host' | 'robbed'>;
	const own = has();
	robs(game, id, own);
	expect(refs(own)).toEqual(refs(has()));
	const [{ item }] = own.grid.placed;
	while (own.take(item.item_ref as Ref));
	game.host = {} as Game['host'];
	const theirs = has();
	robs(game, id, theirs);
	expect(refs(theirs)).toEqual(refs(own));
	expect(refs(theirs)).not.toEqual(refs(has()));
	const other = has();
	robs(game, 'raid 2 1', other);
	expect(refs(other)).toEqual(refs(has()));
});
