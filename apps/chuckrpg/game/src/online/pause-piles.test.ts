import { readFileSync } from 'node:fs';
import { addComponent, addEntity, createWorld } from 'bitecs';
import { Object3D } from 'three';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Carries, type Game } from '../game';
import { Drops, LIES } from '../loot';
import { Lying, strewn, strews } from '../lying';
import { across } from '../trade';
import { Pack, own, type Ref, type Some } from '../pack';
import { autosave, kept, owing, pends, sync } from '../roster';
import { belongs, read, type Save } from '../save';
import { Skills } from '../skill';
import { strays } from '../strays';
import { falls } from '../systems/loot';
import { DEEDS, PAGE, lays, lifted, tally, takes, type Deed, type Own, type Where } from '../tally';
import { ZoneRefusalKind } from '../rows';
import { Held } from '../zone.fixture';
import { DOES, STANDS, read as one, type Barter } from './barter';
import { online } from './online';
import { pile } from './teller';
import { KNOWS } from './zone';

/** Has whatever is asked of it, and does nothing. */
const all = new Proxy(function () {}, { get: (_, name) => (name === Symbol.toPrimitive ? () => 0 : name === Symbol.iterator ? () => [].values() : name === 'then' ? undefined : all), apply: () => all, construct: () => all, set: () => true }) as unknown as Record<PropertyKey, never> & never;

type Socket = { readyState: number; onopen: () => void; onmessage: (e: object) => void; onclose: (() => void) | null };
const far = vi.hoisted(() => ({ speaks: {} as Record<PropertyKey, unknown>, sockets: [] as unknown[], keeps: { revision: 1, save: null as unknown, sheet: (): unknown => null, down: false } }));
vi.mock('./zone', async (was) => ({ ...(await was<object>()), offers: true, SERVER: 'wss://x/ws', fetches: async () => {}, zone: async () => new Proxy({}, { get: (_, name) => (name in far.speaks ? far.speaks[name] : all[name]) }) }));
vi.mock('../account', async (was) => ({ ...(await was<object>()), token: async () => 'x.y.z', holder: () => 'ann', known: 'ann' }));
vi.mock('../talk', () => ({ chat: { typing: null } }));
vi.mock('./acts', async (was) => ({ ...(await was<object>()), acts: () => () => ({}) }));
vi.mock('./band', () => ({ band: () => [], goes: () => [], looks: () => [], pack: () => [] }));
vi.mock('./cage');
vi.mock('./foes');
vi.mock('./gates');
vi.mock('./herd');
vi.mock('./marks');
vi.mock('./own');

const [POTION, COIN, SWORD, PELT] = ['potion', 'coin', 'bronze-sword', 'wolf-pelt'] as Ref[];
const EDGE = 'sigil-of-the-edge' as Ref;
const edged: Some = { ref: SWORD, count: 1, sigil: EDGE };
const flat = { struck: () => null, ground: () => 0, collide: () => {} } as never;
const AWAY = { x: 7, z: 8 };

const counts = (of: Record<string, number>) => Object.entries(of).map((some) => some.join(':')).join();
const heap = (items: readonly { item: string; count: number; wear?: number; print?: number; sigil?: string }[]) => items.map(({ item, ...of }) => pile({ ref: item as Ref, ...of })).join(';');
/** One answer as `ZoneClient.owns` has it. */
const line = ({ page, ack, refused, kept, kept_ms, sheet }: Own): string =>
	[page, ack, refused.join(), kept, kept_ms, ...(sheet ? [counts(sheet.have), '', '', Object.entries(sheet.bags!).map(([name, has]) => `${name}=${counts(has)}`).join(';'), '', (sheet.deals ?? []).map(({ table, gave, got }) => [table, heap(gave), heap(got)].join('>')).join('|'), sheet.piles!.map(({ page, number, items }) => `${page}.${number}>${heap(items)}`).join('|')] : [])].join('\t');

function where(at: string): Where | undefined {
	const [kind, id, page, seq, number] = at.split('\t');
	if (kind === 'bag') return { kind, id };
	if (kind === 'source') return { kind: 'foe', id: page };
	return kind === 'lying' ? { kind, id: id === '0' ? '' : id, page: Number(page), seq: Number(seq), number: Number(number) } : undefined;
}
/** A deed as the zone reads it off the line. */
function weighed(...[page, seq, kind, by, refs, changes, , , from, to, lain, piles]: [number, number, number, string, string[], Int32Array, string[], Uint32Array, string, string, string, string]): Deed {
	const [below, x, y, z, items] = lain.split('\t');
	const [does] = Object.entries(DEEDS).find(([, n]) => n === kind)! as [Deed['kind'], number];
	const parts = piles.split('|').filter(Boolean).flatMap((of) => {
		const [name, on] = of.split('>');
		return on.split(';').map(one).map(({ ref, count, ...look }): [string, string, number, object] => [name, ref, count, look]);
	});
	return { page: page || PAGE, seq, kind: does, by, changes: refs.map((ref, i) => [ref, changes[i]]), learnt: [], from: where(from), ...(lain ? { heap: { below: below === '1', at: [Number(x), Number(y), Number(z)], items: items.split(';').map(one) } } : { to: where(to) }), ...(parts.length && { [{ laid: 'lain', found: 'again' }[does as string] ?? 'gone']: parts }) };
}

const sum = (all: Iterable<{ ref: string; count: number }>) => {
	const by: Record<string, number> = {};
	for (const { ref, count } of all) by[ref] = (by[ref] ?? 0) + count;
	return by;
};
const items = (of: Pack) => of.grid.placed.map(({ item }) => ({ ref: item.item_ref, count: item.count }));

/** One who plays an account's character by the page's own line, teller, tally, trade and ground, and the zone at the other end. */
async function plays(...has: Some[]) {
	return begins(has);
}
/** The same, of a save and a zone that something was done to `before`. */
async function begins(has: Some[], before: (save: Save, zone: Held) => void = () => {}) {
	const pack = new Pack({ grids: { pack: { width: 10, height: 6, placed: [] } }, worn: { by_slot: {} } });
	for (const { ref, count, print, wear, sigil } of has) pack.add(ref, count, print, wear, sigil);
	const zone = new Held(sum(has));
	const none = { arrows: { list: [], elsewhere: () => ({ mesh: all, list: [], update: () => {}, take: () => {} }) }, brands: { all: [] }, dropped: [], ground: flat };
	const [valley, dungeon] = [0, 1].map(() => ({ ...none, drops: new Drops(flat) }));
	const bodies: Pack[] = [];
	const feet = { x: 0, y: 0, z: 0, grounded: true, level: flat };
	const parts = {
		...valley, lies: { valley, dungeon }, ecs: createWorld(), awake: true, slot: 0, seed: 3, outside: true, hours: 1, north: 0, quick: [], tipped: { of: 'poison', arrows: 0 }, found: [], pins: {}, lairs: [], walked: { kept: {} }, trod: { kept: '' }, trades: [], dig: {}, smith: {}, led: null, rolls: null, others: [], aside: null,
		pack, skills: new Skills(), life: { now: 80, most: 100, dead: null, bolster: () => {} }, energy: { now: 50, bolster: () => {} }, mana: { now: 20, bolster: () => {} }, me: { yaw: 1, pitch: 0 }, feet, due: null, realm: { in: false }, flies: null, rides: null, menu: null, map: null, book: null, keys: new Set(), aims: { archer: { phase: 'rest', shows: null } }, hands: { move: null, armed: false }, blocking: false, photo: null, stage: { canvas: { width: 640, height: 480 }, camera: new Object3D(), world: all },
		warren: { start: { x: 3, z: 4 }, keep: () => ({}), marks: () => [], open: () => true, seed: 3 }, keeps: [(s: Save) => void s.outside!.drops.push(...strewn(valley as never, true))], barter: null, lying: null, called: undefined, spell: undefined,
	};
	const game = new Proxy(parts, { get: (of, name) => (name in of ? of[name as keyof typeof of] : all), set: (of, name, to) => ((of as Record<PropertyKey, unknown>)[name] = to, true) }) as unknown as Game;
	Object.assign(game, { lying: new Lying(game) });

	const net = { up: true, deaf: false, mute: false, turned: false };
	let [wire, owns]: [Deed[], string[]] = [[], []];
	let lies: string[] = [];
	/** The heaps that were there when it last told of any. */
	let lay = new Set<number>();
	const heard: number[][] = [];
	const table = { number: 1, line: '', mine: [] as string[], theirs: '', strikes: true };
	const refused: Deed[] = [];
	const tables = (stands: keyof typeof STANDS) => (table.line = [STANDS[stands], 7, table.number, 0, 0, table.mine.join(';'), table.theirs].join('\t'));
	/** The other says yes too, and the zone has it. */
	const strikes = () => {
		const [gave, got] = [table.mine.map(one), table.theirs.split(';').map(one)];
		for (const [all, by] of [[gave, -1], [got, 1]] as const) for (const { ref, count } of all) if (!(zone.have[ref] = (zone.have[ref] ?? 0) + count * by)) delete zone.have[ref];
		zone.deals = [{ table: table.number, gave: gave.map(({ ref: item, ...of }) => ({ item, ...of })), got: got.map(({ ref: item, ...of }) => ({ item, ...of })) }];
		tables('done');
	};
	const frame = () => new Uint8Array(1);
	const joined = new Set<Socket>();
	far.sockets.length = 0;
	far.speaks = {
		knows: () => KNOWS, hear: () => new Float64Array(heard.shift()!), plays: () => {}, part: () => {}, vitals: () => new Uint8Array(0),
		join: (_: string, __: string, x: number, y: number, z: number) => ((zone.at = { x, y, z, below: false }), frame()),
		owns: () => owns.splice(0), lies: () => lies.splice(0), table: () => table.line,
		deed: (...of: Parameters<typeof weighed>) => (wire.push(weighed(...of)), frame()),
		trade: (does: number, _: number, items: string) => {
			if (does === DOES.offer) [table.mine, table.number] = [items.split(';').filter(Boolean), table.number + 1];
			if (does === DOES.agree && !net.deaf && table.strikes) strikes();
			else if (does !== DOES.leave) tables('open');
			return frame();
		},
	};
	/** The zone's side of a frame. */
	const answers = () => {
		const socket = far.sockets.at(-1) as Socket | undefined;
		const sent = wire.splice(0);
		if (!socket?.onclose) return;
		const says = (...what: number[]) => {
			if (net.mute) return;
			heard.push(what);
			socket.onmessage({ data: new ArrayBuffer(1) });
		};
		const tells = (all: readonly Own[]) => {
			if (net.mute) return void zone.lies.splice(0);
			lies.push(...zone.lies.splice(0));
			if (lies.length) says(4);
			owns.push(...all.map(line));
			if (all.length) says(5);
		};
		if (!joined.has(socket)) {
			if (!net.up) return;
			joined.add(socket);
			socket.onopen();
			if (net.turned) return says(3, ZoneRefusalKind.elsewhere);
			zone.lies = [];
			lies = zone.joins();
			lay = new Set();
			says(1, 4);
			tells(zone.meets());
		}
		if (!net.up) return;
		Object.assign(zone.at!, { x: feet.x, y: feet.y, z: feet.z });
		const lie = new Set(zone.ground.all().map(({ id }) => id));
		for (const id of lay) if (!lie.has(id)) zone.lies.push(zone.ground.line(id, zone));
		lay = lie;
		if (!net.deaf) {
			const own = zone.answers(sent, true);
			refused.push(...sent.filter((d) => own.some(({ page, refused }) => page === d.page && refused.includes(d.seq))));
			tells(own);
		}
		if (table.line) says(6);
		table.line = '';
		says(2, 0, 8);
	};

	far.keeps.save = JSON.parse(JSON.stringify({ version: 1, seed: 3, when: Date.now() - 1e6, at: { x: 0, z: 0 }, yaw: 0, health: 80, energy: 50, mana: 20, skills: {}, allies: [], drops: [], outside: { drops: [], at: { x: 0, y: 0, z: 0, yaw: 0 } }, kept: pack.kept }));
	before(far.keeps.save as Save, zone);
	belongs('ann');
	await sync();
	const made = read(0)!;
	strews(valley as never, () => 0, made.outside!.drops);
	tally.strays = () => strays(game, bodies);
	tally.opens(game, owing(0));
	const saving = autosave(game, made);
	const others = online(game, all);
	let parted: typeof kept.parts = null;
	// As src/systems/input.ts does.
	kept.changed = () => {
		if (kept.parts === parted) return;
		parted = kept.parts;
		if (parted) saving.now();
	};
	/** As the loop of src/main.ts goes. */
	const goes = async (time: number, step = 0.05, until = () => false) => {
		for (let t = 0; t < time - 1e-6 && !until(); t += step) {
			await vi.advanceTimersByTimeAsync(step * 1000);
			answers();
			others.pass(step);
			falls(game, pends() || game.menu ? 0 : step);
			tally.tick(step);
			others.tell();
			if (!pends()) saving.tick();
		}
	};
	const does = {
		/** For the player alone, `off` from where the zone holds the ground. */
		lays: (some: Some, at = AWAY) => {
			const pile = tally.calls();
			lays(() => pack.scrap(find(some)), pile);
			valley.drops.lay(some.ref, at, some.print, some.wear, some.sigil, undefined, some.count, pile);
		},
		takes: ({ ref }: Some) => {
			const item = valley.drops.items.find((i) => i.ref === ref && !i.of)!;
			lifted(item.pile, () => pack.add(item.ref, item.count, item.print, item.wear, item.sigil));
			valley.drops.take(item);
		},
		throws: (some: Some) => {
			pack.scrap(find(some));
			pack.thrown.push({ ...some });
		},
		sells: (some: Some) => tally.deed('sold', 'smith', () => (pack.scrap(find(some)), pack.add(COIN, 9))),
	};
	const find = (some: Some) => pack.grid.placed.find(({ item }) => item.item_ref === some.ref && (own(item).sigil ?? '') === (some.sigil ?? ''))!;
	/** What there is by the page, and by the zone: with the player, for them alone, and for all. */
	const here = () => ({ pack: sum([...items(pack), ...(pack.hand ? [{ ref: pack.hand.item.item_ref, count: pack.hand.item.count }] : []), ...(pack.offered ? items(pack.offered) : []), ...pack.thrown, ...pack.aloft]), mine: sum([...valley.drops.items.filter((i) => !i.of && !i.barred), ...bodies.flatMap(items)]), all: sum(valley.drops.items.filter((i) => i.of?.heap && i.count)) });
	const there = () => ({ pack: { ...zone.have }, mine: sum([...zone.piles.values()].flat()), all: sum(zone.ground.all().flatMap(({ items }) => [...items.values()])) });
	/** The line goes: noticed only after a while if it is `silent`, by which time the zone did or did not hear what was sent. */
	const cuts = async (how: 'closed' | 'deaf' | 'mute' = 'closed', act = () => {}) => {
		if (how !== 'closed') Object.assign(net, { deaf: how === 'deaf', mute: true });
		act();
		if (how !== 'closed') await goes(4, 0.05, pends);
		Object.assign(net, { up: false, deaf: false, mute: false });
		wire = [];
		if (how === 'closed') (far.sockets.at(-1) as Socket).onclose!();
		others.pass(0.05);
		expect([pends(), kept.halted]).toEqual([true, null]);
	};
	const back = async () => {
		const at = { x: feet.x, y: feet.y, z: feet.z, below: false };
		zone.been.splice(0, Infinity, at);
		net.up = true;
		await goes(5, 0.05, () => !pends());
		expect([pends(), kept.halted]).toEqual([false, null]);
	};
	/** Trades with another player, who offers this, and says yes. */
	const deals = async (gives: Some, gets: Some) => {
		table.theirs = pile(gets);
		const barter = game.barter as unknown as Barter;
		barter.ask(7, 'Bo');
		await goes(0.2);
		const laid = find(gives);
		pack.grid.placed.splice(pack.grid.placed.indexOf(laid), 1);
		pack.offered!.grid.placed.push(laid);
		await goes(1.5);
		const { table: seen } = game.menu!.with!;
		expect(seen!.can).toBe(true);
		return () => (seen!.seen(), seen!.agrees());
	};
	/** Both say the same, and nothing is left to be told or was refused. */
	const agrees = () => {
		expect(here()).toEqual(there());
		expect([tally.owes(), refused]).toEqual([[], []]);
	};
	return { game, pack, zone, net, table, valley, bodies, feet, deals, does, goes, cuts, back, here, there, agrees, saving, refused, again: vi.mocked(kept.again) };
}

beforeEach(() => {
	vi.useFakeTimers({ now: 1e12 });
	vi.spyOn(console, 'error').mockImplementation((_, e) => {
		throw e;
	});
	Object.assign(kept, { parts: null, halted: null, ended: false, stale: false, line: null, turns: false, again: vi.fn(), changed: () => {} });
	Object.assign(far.keeps, { revision: 1, down: false });
	const storage = new Map<string, string>();
	vi.stubGlobal('localStorage', { getItem: (k: string) => storage.get(k) ?? null, setItem: (k: string, v: string) => void storage.set(k, v), removeItem: (k: string) => void storage.delete(k) });
	vi.stubGlobal('document', all);
	vi.stubGlobal('fetch', async (url: string, { method = 'GET', body }: { method?: string; body?: string } = {}) => {
		const { keeps } = far;
		if (keeps.down) {
			await new Promise((go) => setTimeout(go, 1000));
			throw new TypeError('no answer');
		}
		if (method === 'GET') return new Response(JSON.stringify({ saves: [{ slot: 0, revision: keeps.revision, save: keeps.save }] }));
		if (Number(/revision=(\d+)/.exec(url)![1]) !== keeps.revision) return new Response(JSON.stringify({ revision: keeps.revision }), { status: 409 });
		[keeps.save, keeps.revision] = [JSON.parse(body!), keeps.revision + 1];
		return new Response(JSON.stringify({ revision: keeps.revision }));
	});
	vi.stubGlobal('WebSocket', class {
		readyState = 1;
		onopen = () => {};
		onmessage = () => {};
		onclose = null;
		constructor() {
			far.sockets.push(this);
		}
		send() {}
		close() {}
	});
});
afterEach(() => {
	tally.tells = null;
	vi.useRealTimers();
	vi.restoreAllMocks();
	vi.unstubAllGlobals();
});

const potions = { ref: POTION, count: 2 };
const pelt = { ref: PELT, count: 1 };
const breaks = [2, 300, 31 * 60] as const;
const step = (seconds: number) => (seconds > 60 ? 1 : 0.05);

describe('what lies on the ground, after a break', () => {
	it.each(breaks)('of %d s is as old as before it for the player, and as old as it is for the zone', async (seconds) => {
		const p = await plays(edged, potions, pelt);
		await p.goes(2);
		p.does.lays(edged);
		p.does.throws(potions);
		await p.goes(5);
		await p.goes(95, 1);
		p.agrees();
		const [sword] = p.valley.drops.items.filter(({ ref }) => ref === SWORD);
		const lain = p.valley.drops.lain(sword);
		await p.cuts();
		const was = p.here();
		expect(was).toEqual({ pack: { [PELT]: 1 }, mine: { [SWORD]: 1 }, all: { [POTION]: 2 } });
		await p.goes(seconds, step(seconds));
		expect([p.here(), p.valley.drops.lain(sword)]).toEqual([was, lain]);
		await p.back();
		await p.goes(4);
		p.agrees();
		expect(p.here()).toEqual({ ...was, all: seconds < 1800 ? was.all : {} });
		// What time the break took is not taken off it.
		await p.goes(LIES - lain - 30, 1);
		expect(p.here().mine).toEqual({ [SWORD]: 1 });
		await p.goes(60, 1);
		p.saving.now();
		await p.goes(1);
		p.agrees();
		expect(p.here()).toEqual({ pack: { [PELT]: 1 }, mine: {}, all: {} });
	});
});

const lost = ['closed', 'deaf', 'mute'] as const;
type Play = Awaited<ReturnType<typeof plays>>;
const deeds: Record<string, [does: (p: Play) => void, pack: number, mine: number]> = {
	laid: [(p) => p.does.lays(edged), 0, 1],
	'taken up': [(p) => p.does.takes(edged), 1, 0],
	'laid and taken up': [(p) => (p.does.lays(edged), tally.hurries(), p.does.takes(edged)), 1, 0],
	'taken up, laid and taken up': [(p) => (p.does.takes(edged), tally.hurries(), p.does.lays(edged), tally.hurries(), p.does.takes(edged)), 1, 0],
	'run out': [(p) => ((p.valley.drops.clock.now += LIES), tally.tidies()), 0, 0],
	'run out, which was not told': [(p) => void (p.valley.drops.clock.now += LIES), 0, 0],
};
describe('what was done with a pile just before the loss is noticed', () => {
	it.each(Object.keys(deeds).flatMap((what) => lost.flatMap((how) => [2, 300].map((seconds) => [what, how, seconds] as const))))('is weighed once: %s, the line %s, for %d s', async (what, how, seconds) => {
		const [act, pack, mine] = deeds[what];
		const p = await plays(edged, pelt);
		await p.goes(2);
		if (!what.startsWith('laid')) p.does.lays(edged);
		await p.goes(1);
		p.agrees();
		await p.cuts(how, () => act(p));
		await p.goes(seconds, step(seconds));
		await p.back();
		await p.goes(2);
		p.saving.now();
		await p.goes(1);
		p.agrees();
		expect(p.here()).toEqual({ pack: { [PELT]: 1, ...(pack && { [SWORD]: 1 }) }, mine: mine ? { [SWORD]: 1 } : {}, all: {} });
		expect(p.pack.grid.placed.filter(({ item }) => item.item_ref === SWORD).map(({ item }) => own(item).sigil)).toEqual(pack ? [EDGE] : []);
	});
});

describe('a trade that is agreed to as the line goes', () => {
	const coins = { ref: COIN, count: 5 };
	it.each((['deaf', 'mute', 'closed'] as const).flatMap((how) => [2, 300].map((seconds) => [how, seconds] as const)))('is whole for both or for neither, beside what lies there and what is in the air: the line %s, for %d s', async (how, seconds) => {
		const p = await plays(edged, edged, potions);
		await p.goes(2);
		p.does.lays(edged);
		await p.goes(1);
		const yes = await p.deals(edged, coins);
		p.agrees();
		if (how === 'closed') {
			// It is told that this is done, but not yet what they have.
			yes();
			await p.goes(0.05);
		}
		await p.cuts(how, () => {
			if (how !== 'closed') yes();
			p.does.throws(potions);
		});
		await p.goes(seconds, step(seconds));
		expect([p.here().pack[SWORD], p.pack.count(SWORD)], 'what was agreed to is not to be had meanwhile').toEqual([1, 0]);
		await p.back();
		await p.goes(5);
		p.agrees();
		const { all, mine, pack } = p.here();
		expect([pack, { ...all, ...mine }]).toEqual([how === 'deaf' ? { [SWORD]: 1 } : { [COIN]: 5 }, { [SWORD]: 1, [POTION]: 2 }]);
		expect([tally.dealt, read(0)!.deal]).toEqual([null, undefined]);
	});
});

describe('what is in the air or in the hand', () => {
	it.each(lost.flatMap((how) => [2, 300].map((seconds) => [how, seconds] as const)))('comes down once: the line %s, for %d s', async (how, seconds) => {
		const p = await plays(edged, potions, pelt);
		await p.goes(2);
		p.does.throws(edged);
		await p.goes(0.2);
		expect(p.pack.aloft.map(({ ref }) => ref)).toEqual([SWORD]);
		await p.cuts(how, () => p.does.throws(potions));
		const was = p.here();
		await p.goes(seconds, step(seconds));
		expect(sum([...items(p.pack), ...p.pack.thrown, ...p.pack.aloft].concat(p.valley.drops.items.filter((i) => !i.of || i.of.heap)))).toEqual({ [SWORD]: 1, [POTION]: 2, [PELT]: 1 });
		expect(p.here().all, 'nothing comes down meanwhile').toEqual(was.all);
		await p.back();
		await p.goes(5);
		p.agrees();
		const { all, mine, pack } = p.here();
		expect([pack, { ...all, ...mine }]).toEqual([{ [PELT]: 1 }, { [SWORD]: 1, [POTION]: 2 }]);
	});

	it.each(lost)('stays in the bag of the dead that is open, or in the hand it was taken with (the line %s)', async (how) => {
		const p = await plays(edged, potions, pelt);
		await p.goes(2);
		const body = Object.assign(new Pack({ grids: { pack: { width: 6, height: 6, placed: [] } }, worn: { by_slot: {} } }), { pile: tally.calls() });
		p.bodies.push(body);
		const puts = (some: Some, from: Pack, to: Pack) => tally.deed(to === body ? 'laid' : 'used', '', () => from.give(from.grid.placed.find(({ item }) => item.item_ref === some.ref)!, to), undefined, body.pile);
		p.game.menu = { x: 0, y: 0, with: { pack: body, name: 'one', e: 1, dead: true } } as never;
		puts(edged, p.pack, body);
		puts(potions, p.pack, body);
		await p.goes(1);
		p.agrees();
		await p.cuts(how, () => {
			puts(pelt, p.pack, body);
			tally.deed('used', '', () => {
				p.pack.hand = { item: body.grid.placed.find(({ item }) => item.item_ref === SWORD)!.item, turned: false };
				body.grid.placed = body.grid.placed.filter(({ item }) => item.item_ref !== SWORD);
			}, undefined, body.pile);
		});
		await p.goes(300, 1);
		await p.back();
		await p.goes(1);
		p.agrees();
		expect(p.here()).toEqual({ pack: { [SWORD]: 1 }, mine: { [POTION]: 2, [PELT]: 1 }, all: {} });
		puts(potions, body, p.pack);
		p.game.menu = null;
		p.pack.shut();
		await p.goes(2);
		p.agrees();
		expect([p.pack.count(POTION), own(p.pack.grid.placed.find(({ item }) => item.item_ref === SWORD)!.item).sigil]).toEqual([2, EDGE]);
	});
});

/** What another page of the account has saved since. */
function saves(when: number, coins: number): Save {
	const { keeps } = far;
	const pack = new Pack({ grids: { pack: { width: 10, height: 6, placed: [] } }, worn: { by_slot: {} } });
	pack.add(COIN, coins);
	[keeps.save, keeps.revision] = [{ ...(keeps.save as Save), kept: pack.kept, when, played: when, told: [999, 1] }, keeps.revision + 1];
	return keeps.save as Save;
}

describe('a break while another page of the account has played', () => {
	it('has the page that comes back give way, and "play here" fetch the other save, though this one saved later', async () => {
		const p = await plays(edged, pelt);
		await p.goes(2);
		await p.cuts();
		far.keeps.down = true;
		await p.goes(60, 1);
		const theirs = saves(Date.now(), 40);
		await p.goes(60, 1);
		// As it does each time it is hidden.
		p.saving.now();
		await p.goes(2);
		expect(read(0)!.when).toBeGreaterThan(theirs.when!);
		Object.assign(p.net, { up: true, turned: true });
		far.keeps.down = false;
		await p.goes(5, 0.05, () => !!kept.halted);
		expect(kept.halted).toBe('elsewhere');
		await sync();
		expect([far.keeps.save, read(0)!.told]).toEqual([theirs, [999, 1]]);
	});

	it('leaves the question which of two saves is to stand as it was asked', async () => {
		const p = await plays(edged, pelt);
		await p.goes(2);
		await p.goes(1);
		far.keeps.down = true;
		await p.cuts();
		await p.goes(2);
		kept.halted = 'both';
		const seen = localStorage.getItem('psx.seen.ann');
		Object.assign(p.net, { up: true, turned: true });
		await p.goes(5);
		expect([kept.ended, localStorage.getItem('psx.seen.ann')]).toEqual([true, seen]);
	});

	it('looks before play goes on whether anything was saved, where the line went before that was known', async () => {
		const p = await plays(edged, pelt);
		saves(Date.now(), 40);
		far.keeps.down = true;
		await p.goes(0.5);
		await p.cuts();
		await p.goes(2);
		far.keeps.down = false;
		await p.back().catch(() => {});
		await p.goes(1);
		expect([kept.halted, p.again.mock.calls.length, read(0)!.told]).toEqual([null, 1, [999, 1]]);
	});
});

it.each([['lies there still', true], ['was taken up since by another page', false]])('a pile that a load has laid, and %s, is there once when the seat comes long after the title', async (_, still) => {
	const p = await begins([pelt], (save, zone) => {
		save.outside!.drops.push({ ...edged, pile: '999.1', lain: 60, at: { ...AWAY, y: 0 } } as never);
		if (still) zone.piles.set('999.1', [edged]);
		else zone.have[SWORD] = 1;
	});
	const saved = localStorage.getItem('psx.save.ann.0');
	p.net.up = false;
	await p.goes(40, 0.5);
	expect([kept.parts, p.here().mine, localStorage.getItem('psx.save.ann.0') === saved]).toEqual(['long', { [SWORD]: 1 }, true]);
	await p.back();
	await p.goes(2);
	p.agrees();
	expect(p.here()).toEqual({ pack: { [PELT]: 1, ...(!still && { [SWORD]: 1 }) }, mine: still ? { [SWORD]: 1 } : {}, all: {} });
	if (still) expect(p.valley.drops.lain(p.valley.drops.items[0])).toBeLessThan(65);
	else expect(own(p.pack.grid.placed.find(({ item }) => item.item_ref === SWORD)!.item).sigil).toBe(EDGE);
});

it('the title counts what lies there only once the load has laid it, and only then waits for the seat', () => {
	const main = readFileSync(new URL('../main.ts', import.meta.url), 'utf8');
	const at = ['surface(game', 'loot(game)', 'tally.strays =', 'tally.opens(', 'autosave(game', 'others.pass(', 'input(game', 'setAnimationLoop('].map((what) => main.indexOf(what));
	expect(at).toEqual([...at].sort((a, b) => a - b));
	expect(at[0]).toBeGreaterThan(0);
});
