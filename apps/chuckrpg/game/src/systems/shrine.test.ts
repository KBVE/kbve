import { readFileSync } from 'node:fs';
import { addComponent, addEntity, createWorld } from 'bitecs';
import { AnimationClip, Matrix4, Object3D, PerspectiveCamera, Scene, Skeleton, SkinnedMesh, Texture, Vector3 } from 'three';
import { expect, it, vi } from 'vitest';
import { ALTAR as BY, FEE, FIGHTS, offer } from '../altar';
import { Arrows } from '../arrows';
import { Brands } from '../brands';
import { Foe } from '../foe';
import { Body, Enemy, In, Side, type Game } from '../game';
import { Life } from '../health';
import { Drops } from '../loot';
import { Pack } from '../pack';
import { Place } from '../place';
import type { Prop } from '../props';
import { surface as paints } from '../psx';
import type { Save } from '../save';
import { Skills } from '../skill';
import { body } from '../skeleton.fixture';
import { APART } from '../stairs';
import { landing } from '../modules';
import { PAGE, tally, type Deed, type Own, type Sheet } from '../tally';
import { ALTAR, BARROWS, footing, ground } from '../valley';
import { RADIUS, Walker } from '../walker';
import { Warren } from '../warren';
import { CELL as SIDE, OUT } from '../online/ground';
import { AWAY } from '../ranges';
import { REACH, ashore } from '../wakes';
import { words } from '../words';
import { health } from './health';
import { shrine } from './shrine';
import { surface } from './surface';

const saved = vi.hoisted(() => [] as { outside: boolean; coins: number; grounded: boolean }[]);
vi.mock('../roster', async (real) => ({
	...(await real<object>()),
	saves: (g: Game) => {
		saved.push({ outside: g.outside, coins: g.pack.count('coin'), grounded: g.feet.grounded });
		return 'saved';
	},
}));

/** Takes whatever is asked of a graphics card or a page, and does nothing. */
const card: never = new Proxy(() => {}, { get: (_, name) => (name === Symbol.toPrimitive ? () => 0 : name === 'readRenderTargetPixelsAsync' ? () => new Promise(() => {}) : name === 'then' ? undefined : card), apply: () => card, set: () => true }) as never;
const works: { onmessage: ((e: { data: null }) => void) | null }[] = [];
vi.stubGlobal('Worker', class { onmessage = null; constructor() { works.push(this); } postMessage() {} });
vi.stubGlobal('document', card);

function worn(): ReturnType<typeof body> {
	const figure = body();
	const skin = new SkinnedMesh();
	skin.skeleton = new Skeleton([]);
	figure.add(skin);
	return figure;
}

/** Someone at an altar of a level with so many coins and two who go with them, the second of them fallen if `falls`. */
function below({ coins = FEE + 7, level = 0, falls = false } = {}) {
	saved.length = 0;
	const stage = { renderer: card, camera: new PerspectiveCamera(), world: new Scene(), view: null, show() {} } as unknown as Game['stage'];
	(stage as { home: Place }).home = new Place(stage.world, card);
	const warren = new Warren(3);
	const paint = paints({ map: new Texture() });
	const at = landing(3, level * APART, 0)!;
	const ecs = createWorld();
	const allies = [0, 1].map((n) => {
		const e = addEntity(ecs);
		for (const part of [Body, Enemy, Side, In]) addComponent(ecs, e, part);
		const foe = (Enemy[e] = new Foe(worn(), new AnimationClip('idle', 1, [])));
		foe.level = warren.footing;
		foe.at.set(at.x, 0, at.z);
		if (n && falls) Object.defineProperty(foe, 'fallen', { value: true });
		[Side[e], In[e]] = ['ally', 'dungeon'];
		return e;
	});
	const game = {
		ecs, warren, stage, walls: new Texture(card), stuff: paint, me: { yaw: 0, pitch: 0 }, feet: new Walker(at.x, at.z, warren.footing), realm: { in: false }, pack: new Pack(),
		arrows: new Arrows(paint, warren.footing), brands: new Brands(stage.world, warren.footing, { stick: paint, fire: paint }, new Matrix4()), drops: new Drops(warren.footing), dropped: [], ground: warren.footing, struck: () => null,
		hands: { gathers: false }, legs: {}, speaks: {}, desk: {}, altar: { asks: false, answers: null, talk: null, opens: false, fought: Infinity }, lies: {}, keeps: [], self: [new Object3D()], hours: 12, homely: 0, fires: [], north: 1, slip: new Vector3(1, 0, 0), strides: new Vector3(), keys: new Set(),
		chambers: { hang: () => new Object3D(), ajar: () => 0 }, life: new Life(), fray: { calm: true, mind: () => null }, carries: null, led: null, rolls: null, prays: null, calls: null, outside: false,
	} as unknown as Game;
	const above = surface(game, () => {});
	works.at(-1)!.onmessage!({ data: null });
	expect(above.whole()).toBe(true);
	game.pack.add('coin', coins);
	const run = shrine(game);
	const frame = () => {
		above.pass(1 / 60);
		if (!game.outside) run(1 / 60, 0);
	};
	const prays = () => {
		game.prays = { id: 'an altar', kind: 'altar', x: at.x + 1, z: at.z } as Prop;
		frame();
	};
	const pays = () => {
		prays();
		game.altar.answers = 1;
		frame();
		frame();
	};
	return { above, allies, frame, game, pays, prays, run };
}
const keys = (game: Game) => game.altar.talk?.choices.map(([k]) => k) ?? null;

it.each([0, 1, 2, 3])('an altar of level %d takes who pays out before the barrows, once, and has it saved there', (level) => {
	const { frame, game, prays } = below({ level });
	prays();
	expect(keys(game)).toEqual(['1', 'E']);
	expect(saved).toEqual([{ outside: false, coins: FEE + 7, grounded: true }]);
	game.altar.answers = 1;
	frame();
	game.altar.answers = 1;
	frame();
	frame();
	const { feet, me, north, outside, pack, slip } = game;
	const [b] = BARROWS;
	expect([outside, pack.count('coin'), north, slip.length(), game.altar.talk]).toEqual([true, 7, 0, 0, null]);
	expect(feet.level).toBe(footing);
	expect(Math.hypot(feet.x - b.x, feet.z - b.z)).toBeLessThan(8);
	expect(feet.y).toBeCloseTo(ground(feet), 1);
	const free = { x: feet.x, z: feet.z };
	footing.collide(free, RADIUS, feet.y);
	expect([free.x, free.z]).toEqual([feet.x, feet.z]);
	expect(-Math.sin(me.yaw) * b.dx - Math.cos(me.yaw) * b.dz, 'away from the mound').toBeCloseTo(1);
	expect(saved.slice(1)).toEqual([{ outside: true, coins: 7, grounded: true }]);
});

it('who pays in the air is on the ground when it is saved', () => {
	const { frame, game, prays } = below();
	prays();
	game.altar.answers = 1;
	frame();
	[game.feet.grounded, game.feet.rise] = [false, 3];
	frame();
	expect(saved.at(-1)).toEqual({ outside: true, coins: 7, grounded: true });
});

it('all who stand go with them, and the fallen stay', () => {
	const { allies: [up, down], frame, game, prays } = below({ falls: true });
	prays();
	game.altar.answers = 1;
	frame();
	frame();
	expect([In[up], In[down]]).toEqual(['valley', 'dungeon']);
	expect(Math.hypot(Enemy[up].at.x - game.feet.x, Enemy[up].at.z - game.feet.z)).toBeLessThan(2);
});

it('takes them to the barrow they went in by', () => {
	const { above, frame, game, prays } = below();
	const [, , third] = BARROWS;
	above.begin();
	for (let n = 0; n < 400 && game.outside; n++) {
		game.strides.set(-third.dx * 4, 0, 0);
		Object.assign(game.feet, { x: third.x + third.dx * (2 - n * 0.02), z: third.z });
		above.pass(1 / 60);
	}
	expect(game.outside).toBe(false);
	game.strides.set(0, 0, 0);
	Object.assign(game.feet, landing(3, 2 * APART, 0)!);
	game.prays = { id: 'an altar', kind: 'altar', x: game.feet.x, z: game.feet.z } as Prop;
	frame();
	game.altar.answers = 1;
	frame();
	frame();
	expect(game.outside).toBe(true);
	expect(Math.hypot(game.feet.x - third.x, game.feet.z - third.z)).toBeLessThan(8);
});

it('says so to who has too little, and keeps nothing of it', () => {
	expect(offer(FEE - 1).line).toContain(String(FEE - 1));
	const { frame, game, prays } = below({ coins: FEE - 1 });
	prays();
	expect(keys(game)).toEqual(['E']);
	game.altar.answers = 1;
	frame();
	frame();
	expect([game.outside, game.pack.count('coin')]).toEqual([false, FEE - 1]);
	// Spent since it was offered.
	const other = below();
	other.prays();
	other.game.pack.pay(10);
	other.game.altar.answers = 1;
	other.frame();
	other.frame();
	expect([other.game.outside, other.game.pack.count('coin'), keys(other.game)]).toEqual([false, FEE - 3, ['E']]);
});

const busy: [string, (game: Game) => void][] = [
	['in a fight', (g) => Object.assign(g, { fray: { calm: false, mind: () => null } })],
	['who carries', (g) => Object.assign(g, { carries: {} })],
	['who gathers', (g) => Object.assign(g.hands, { gathers: true })],
	['the dead', (g) => void g.life.hurt(999)],
	['in the soul realm', (g) => Object.assign(g.realm, { in: true })],
	['by the valley’s altar', (g) => Object.assign(g, { outside: true })],
];
it.each(busy)('offers nothing to one %s, nor takes them out', (_, gets) => {
	const early = below();
	gets(early.game);
	early.game.prays = { id: 'an altar', kind: 'altar', x: 0, z: 0 } as Prop;
	shrine(early.game)(1 / 60, 0);
	expect(early.game.altar.talk).toBe(null);
	// Between the offer and the answer, and between the answer and the way out.
	for (const late of [false, true]) {
		const { above, allies, frame, game, prays, run } = below();
		prays();
		expect(keys(game)).toEqual(['1', 'E']);
		if (!late) gets(game);
		game.altar.answers = 1;
		run(1 / 60, 0);
		expect(game.altar.opens).toBe(late);
		if (late) gets(game);
		above.pass(1 / 60);
		frame();
		expect(game.pack.count('coin')).toBe(FEE + 7);
		expect(allies.map((e) => In[e])).toEqual(['dungeon', 'dungeon']);
	}
});

it('is left with E or by walking off', () => {
	const { frame, game, prays } = below();
	prays();
	game.altar.asks = true;
	frame();
	expect(game.altar.talk).toBe(null);
	prays();
	game.feet.x += 5;
	frame();
	expect(game.altar.talk).toBe(null);
	game.altar.answers = 1;
	frame();
	frame();
	expect([game.outside, game.pack.count('coin')]).toEqual([false, FEE + 7]);
});

it('who dies in the valley after it comes back by the altar there, and below by the one they prayed at', () => {
	const { frame, game, prays } = below({ level: 3 });
	const veil = health(game);
	const dies = () => {
		game.life.hurt(999);
		for (let t = 0; t < 600; t++) veil(1 / 60, 0);
		expect(game.life.dead).toBe(null);
	};
	prays();
	dies();
	expect([game.feet.x, game.feet.z]).toEqual([game.warren.start.x, game.warren.start.z]);
	game.altar.answers = 1;
	frame();
	frame();
	expect(game.outside).toBe(true);
	dies();
	const { feet } = game;
	expect(Math.hypot(feet.x - ALTAR.x, feet.z - ALTAR.z)).toBeLessThan(1.9);
	expect(feet.y).toBeCloseTo(ground(feet), 5);
	const free = { x: feet.x, z: feet.z };
	footing.collide(free, RADIUS, feet.y);
	expect([free.x, free.z]).toEqual([feet.x, feet.z]);
});

/** The same with a zone that holds what they have, and is told what they do. */
function online(coins = FEE + 7) {
	const at = below({ coins });
	const { frame, game } = at;
	const sent: Deed[] = [];
	const told = { ack: 0, page: PAGE, refused: [] as number[], kept: 0, kept_ms: 0, sheet: undefined as Sheet | undefined };
	tally.opens({ pack: game.pack, skills: new Skills() });
	tally.due.clears();
	const sheet = (coin: number, ack: number): Sheet => ({ have: { coin }, skills: {}, pages: [[PAGE, ack]] });
	const hears = (own: Partial<typeof told>) => {
		tally.hears({ ...told, ...own } as Own);
		frame();
		frame();
	};
	const line = (coin: number, ack = 0, refused: number[] = []) => {
		tally.tells = null;
		tally.tells = (deed) => void sent.push(deed);
		hears({ sheet: sheet(coin, ack), ack, kept: ack, refused });
	};
	line(coins, tally.told![1]);
	return { ...at, hears, line, sent, sheet, has: () => game.pack.count('coin') };
}

/** How often they were told that they do not go. */
const told = ({ pack }: Game, why: 'refuses' | 'left' = 'refuses') => pack.news.filter((line) => line === words(`talk.altar.${why}`)).length;

it('online takes nobody out before the zone has it on its disk', () => {
	const { game, has, hears, pays, sent } = online();
	pays();
	const [{ by, changes, kind, seq }] = sent;
	expect([kind, by, changes, sent.length]).toEqual(['used', BY, [['coin', -FEE]], 1]);
	game.altar.answers = 1;
	hears({ ack: seq });
	expect([game.outside, keys(game), has(), sent.length]).toEqual([false, ['E'], 7, 1]);
	const save = {} as Save;
	for (const keeps of game.keeps.slice(-1)) keeps(save);
	expect(save.leaves).toEqual({ page: PAGE, seq });
	hears({ ack: seq, kept: seq });
	expect([game.outside, has(), tally.due.paid]).toEqual([true, 7, null]);
	expect(saved.at(-1)).toEqual({ outside: true, coins: 7, grounded: true });
	tally.tells = null;
});

it('who the zone refuses has the coins again and stays', () => {
	const { game, has, hears, pays, sent, sheet } = online();
	pays();
	const { seq } = sent[0];
	hears({ ack: seq, refused: [seq], sheet: sheet(FEE + 7, seq) });
	expect([game.outside, keys(game), has(), tally.due.paid]).toEqual([false, null, FEE + 7, null]);
	expect(told(game)).toBe(1);
	hears({ ack: seq, kept: seq });
	expect(game.outside).toBe(false);
	tally.tells = null;
});

it.each([
	['never heard it', 0, FEE + 7, false],
	['let them go', 1, 7, true],
	['refused it', 1, FEE + 7, false],
])('a line that breaks before the answer has them out only if they paid: the zone %s', (_, done, coin, out) => {
	const { game, has, hears, line, pays, sent } = online();
	pays();
	const { seq } = sent[0];
	line(coin, seq - 1 + done, done && !out ? [seq] : []);
	expect([game.outside, has()]).toEqual([out, done && !out ? FEE + 7 : 7]);
	expect(told(game)).toBe(done && !out ? 1 : 0);
	if (!done) {
		expect(tally.owes().map((d) => d.seq)).toEqual([seq]);
		hears({ ack: seq, kept: seq });
		expect([game.outside, has()]).toEqual([true, 7]);
	}
	tally.tells = null;
});

it.each([
	['let them go, though many coins came in since', false, FEE * 3, true],
	['refused them, though one was spent since', true, FEE + 6, false],
])('a page loaded anew from an older save knows by the number of the deed that the zone %s', (_, no, coin, out) => {
	// What the save has of coins is from before as well as after.
	for (const older of [7, FEE + 7, FEE * 3]) {
		const { frame, game, has } = online(older);
		tally.opens({ pack: game.pack, skills: new Skills() });
		tally.due.begins({ page: 5, seq: 3 });
		tally.tells = () => {};
		const own = { kept_ms: 1, sheet: undefined };
		tally.hears({ ...own, page: 5, ack: 4, kept: 4, refused: no ? [3] : [] });
		tally.hears({ ...own, page: PAGE, ack: 0, kept: 0, refused: [], sheet: { have: { coin }, skills: {}, pages: [[5, 4], [PAGE, 0]] } });
		frame();
		frame();
		expect([game.outside, has(), told(game), tally.due.paid]).toEqual([out, coin, no ? 1 : 0, null]);
		tally.tells = null;
	}
});

it('a payment that neither the zone nor the page has any more is waited for no longer', () => {
	const { due } = tally;
	const own = { page: PAGE, ack: 0, kept: 0, refused: [], sheet: { have: {}, skills: {} } };
	for (const sent of [true, false]) {
		due.begins({ page: 5, seq: 3 });
		due.line();
		due.hears(own, () => sent);
		expect([due.lets, !!due.paid]).toEqual([null, sent]);
	}
	due.clears();
});

it('one who died meanwhile goes once they live, and a page loaded anew goes on from what was paid', () => {
	const { game, has, hears, pays, sent } = online();
	pays();
	const { seq } = sent[0];
	game.life.hurt(999);
	hears({ ack: seq, kept: seq });
	expect(game.outside).toBe(false);
	const veil = health(game);
	for (let t = 0; t < 600; t++) veil(1 / 60, 0);
	hears({ ack: seq, kept: seq });
	expect([game.outside, has()]).toEqual([true, 7]);

	const { due } = tally;
	due.begins({ page: 5, seq: 3 });
	due.line();
	const own = { refused: [], sheet: undefined };
	due.hears({ ...own, page: 5, ack: 3, kept: 3 }, () => false);
	expect(due.lets, 'before the sheet').toBe(null);
	due.hears({ ...own, page: PAGE, ack: 0, kept: 0, sheet: { have: {}, skills: {} } }, () => false);
	expect(due.lets).toBe(true);
	due.clears();
	tally.tells = null;
});

it('a refusal that comes late is told wherever they are by then, and to who has left with that as the reason', () => {
	for (const state of [{ fray: { calm: false, mind: () => null } }, { outside: true }]) {
		const { game, has, hears, pays, sent, sheet } = online();
		pays();
		const { seq } = sent[0];
		Object.assign(game, state);
		const why = game.outside ? 'left' : 'refuses';
		hears({ ack: seq, refused: [seq], sheet: sheet(FEE + 7, seq) });
		expect([told(game, why), has(), saved.length]).toEqual([1, FEE + 7, 2]);
		// A page loaded anew has the coins from the sheet already.
		tally.due.begins({ page: PAGE, seq });
		hears({ ack: seq, kept: seq, refused: [seq], sheet: sheet(FEE + 7, seq) });
		expect([told(game, why), has(), saved.length]).toEqual([2, FEE + 7, 2]);
	}
	tally.tells = null;
});

it('who has left by a door before the zone lets them go is still owed the way out, also by a page loaded anew', () => {
	const { frame, game, has, hears, pays, prays, sent } = online();
	pays();
	const [{ seq }] = sent;
	game.outside = true;
	hears({ ack: seq, kept: seq });
	expect([tally.due.owed, game.pack.news.includes(words('talk.altar.kept')), has(), saved.length]).toEqual([true, true, 7, 3]);
	const save = {} as Save;
	for (const keeps of game.keeps.slice(-1)) keeps(save);
	expect(save.leaves).toEqual({ page: PAGE, seq, owed: true });
	// They have come by more than the fee since.
	tally.due.begins(save.leaves);
	game.outside = false;
	hears({ ack: seq, kept: seq });
	expect(game.outside, 'not before they ask').toBe(false);
	prays();
	expect(keys(game)).toEqual(['1', 'E']);
	game.altar.answers = 1;
	frame();
	frame();
	expect([game.outside, has(), sent.length, tally.due.paid]).toEqual([true, 7, 1, null]);
	tally.tells = null;
});

it('says to wait after the last blow or hurt for as long as the zone calls it a fight, and then offers it', () => {
	const hub = readFileSync(new URL('../../zone/src/hub.rs', import.meta.url), 'utf8');
	expect(FIGHTS).toBeGreaterThan(Number(hub.match(/const FIGHTS: u64 = (\d+) \* TICK_HZ/)![1]));
	const { frame, game, prays, run } = below();
	game.altar.fought = 0;
	prays();
	expect(keys(game)).toEqual(['E']);
	game.altar.answers = 1;
	frame();
	expect([game.altar.opens, game.pack.count('coin')]).toEqual([false, FEE + 7]);
	for (let t = 0; t < FIGHTS; t += 1 / 60) run(1 / 60, 0);
	expect(keys(game)).toEqual(['1', 'E']);
	game.life.hurt(1);
	run(1 / 60, 0);
	expect(keys(game)).toEqual(['E']);
});

it('a save that was left off the land goes on by the valley’s altar', () => {
	expect(REACH).toBe(OUT - 2 * SIDE);
	const at = { x: 5024, y: 0, z: -187, yaw: 1 };
	for (const shared of [false, true]) {
		const back = ashore(at, shared);
		expect(Math.hypot(back.x - ALTAR.x, back.z - ALTAR.z)).toBeLessThan(1.9);
		expect([back.y, back.yaw]).toEqual([ground(back), 1]);
		expect(ashore({ ...at, x: -REACH }, shared).x).toBe(-REACH);
	}
	expect([ashore({ ...at, x: AWAY }, false).x, ashore({ ...at, x: AWAY }, true).x]).toEqual([AWAY, ALTAR.x]);
});
