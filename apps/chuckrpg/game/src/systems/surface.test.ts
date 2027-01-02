import { readFileSync } from 'node:fs';
import { addComponent, addEntity, createWorld } from 'bitecs';
import { AnimationClip, Matrix4, Object3D, PerspectiveCamera, Scene, Skeleton, SkinnedMesh, Texture, Vector3 } from 'three';
import { expect, it, vi } from 'vitest';
import { Arrows } from '../arrows';
import { Brands } from '../brands';
import { Foe } from '../foe';
import { Body, Enemy, In, Side, type Game } from '../game';
import { furnished, goods } from '../household';
import PLANS from '../houses.json';
import { Drops } from '../loot';
import { Lying } from '../lying';
import { Own } from '../online/own';
import { Pack } from '../pack';
import { Place } from '../place';
import { surface as paints } from '../psx';
import { high } from '../save';
import { body } from '../skeleton.fixture';
import { Skills } from '../skill';
import { strays } from '../strays';
import { PAGE, tally } from '../tally';
import { HAMLET, floor, footing, founded, ground, settled, type Stand } from '../valley';
import { Walker } from '../walker';
import { Warren } from '../warren';
import { arrives, surface } from './surface';

/** Takes whatever is asked of a graphics card, and does nothing. */
const card: never = new Proxy(() => {}, { get: (_, name) => (name === Symbol.toPrimitive ? () => 0 : name === 'then' ? undefined : card), apply: () => card, set: () => true }) as never;
vi.stubGlobal('Worker', class { postMessage() {} });
vi.stubGlobal('document', card);

/** A figure with a skin on it, as those who are taken from place to place have. */
function worn(): ReturnType<typeof body> {
	const figure = body();
	const skin = new SkinnedMesh();
	skin.skeleton = new Skeleton([]);
	figure.add(skin);
	return figure;
}

/** One who was at `at` when the game was saved, with what lay about, as the valley has them begin. */
function begun(at: { x: number; y?: number; z: number }, drops: object[] = [], yaw = 1) {
	const stage = { renderer: card, camera: new PerspectiveCamera(), world: new Scene(), view: null, show() {} } as unknown as Game['stage'];
	(stage as { home: Place }).home = new Place(stage.world, card);
	const warren = new Warren(3);
	const paint = paints({ map: new Texture() });
	const lie = { arrows: new Arrows(paint, warren.footing), brands: new Brands(stage.world, warren.footing, { stick: paint, fire: paint }, new Matrix4()), drops: new Drops(warren.footing), dropped: [], ground: warren.footing, struck: () => null };
	const ecs = createWorld();
	const allies = [0, 1].map(() => {
		const e = addEntity(ecs);
		for (const part of [Body, Enemy, Side, In]) addComponent(ecs, e, part);
		const foe = (Enemy[e] = new Foe(worn(), new AnimationClip('idle', 1, [])));
		foe.level = warren.footing;
		[Side[e], In[e]] = ['ally', 'dungeon'];
		return foe;
	});
	const game = {
		...lie, ecs, warren, stage, walls: new Texture(card), stuff: paint, me: { yaw: 0, pitch: 0 }, feet: new Walker(0, 0, warren.footing), realm: { in: false }, pack: { news: [] }, hands: {}, legs: {}, speaks: {}, desk: {}, altar: {}, lies: {}, keeps: [], self: [new Object3D()], hours: 12, homely: 0, fires: [], north: 0,
		chambers: { hang: () => new Object3D(), ajar: () => 0 }, resumes: { north: 0, outside: { drops, at } },
	} as unknown as Game;
	const lights = () => {};
	const above = surface(game, lights);
	above.begin({ ...at, yaw });
	return { above, allies, game };
}

const INN = HAMLET.findIndex(({ house }) => house === 'inn');
const { x, z } = { x: 0.88, z: 94.1 };
const MERCHANTS = HAMLET.findIndex(({ house }) => house === 'merchants_house_half_timber_a');
const plan = (feet: { x: number; z: number }) => {
	const { x, z, yaw } = HAMLET[MERCHANTS];
	const [c, n, dx, dz] = [Math.cos(yaw), Math.sin(yaw), feet.x - x, feet.z - z];
	return [dx * c - dz * n, dx * n + dz * c];
};

it.each([1, -105.6, 12_000, null as unknown as number])('one saved in the valley facing %d begins facing the same way, within one turn', (yaw) => {
	const { me } = begun({ x: 13, z: 40 }, [], yaw).game;
	expect(Math.abs(me.yaw)).toBeLessThanOrEqual(Math.PI);
	expect(Math.cos(me.yaw - yaw)).toBeCloseTo(1);
});

it('one who was upstairs begins there with who goes with them, and what lay there is laid once its floor is known', () => {
	const fell = [{ ref: 'coin', at: { x, y: floor(INN) + 3.7, z } }, { ref: 'potion', at: { x, z } }];
	const early = begun({ x, z }, fell);
	expect(settled({ x, z })).toBe(false);
	const refs = () => early.game.lies.valley.drops.items.map(({ ref }) => ref);
	const kept = () => {
		const save = { outside: { drops: [] as { ref: string; at: object }[] } };
		for (const keeps of early.game.keeps) keeps(save as never);
		return save.outside.drops;
	};
	expect(refs()).toEqual(['potion']);
	expect(kept().find(({ ref }) => ref === 'coin')).toEqual(fell[0]);

	// The house's file is late, or never comes.
	const loft = { x, y: floor(INN) + 3.6, z };
	const [stays, goes] = [begun(loft).game, begun(loft).game];
	goes.feet.x += 1.5;
	for (const game of [stays, goes]) arrives(game);
	expect(stays.feet.y).toBe(ground({ x, z }));
	expect(high(stays)).toBe(loft.y);
	expect(high(goes)).toBe(goes.feet.y);
	// The house is all one block till then, which does not push them out.
	for (const at of [loft, { x: 8.81, y: 7.54, z: 70.28 }, { x: -18.49, y: 5.96, z: 50.53 }]) {
		const { game } = begun(at);
		for (let t = 0; t < 60; t++) {
			game.feet.step(1 / 60, 0, 0);
			arrives(game);
		}
		expect([game.feet.x, high(game), game.feet.z]).toEqual([at.x, at.y, at.z]);
	}
	// So it is for one whose height nobody wrote, or who was under the floor by it.
	const { x: mx, z: mz } = HAMLET[MERCHANTS];
	const low = floor(MERCHANTS) - 1.11;
	const strip = { x: -0.9925444, y: low, z: 63.100697 };
	const waiting = [{ x: mx, z: mz }, strip].map((at) => [at, begun(at).game] as const);
	for (const [at, game] of waiting) {
		for (let t = 0; t < 60; t++) {
			game.feet.step(1 / 60, 0, 0);
			arrives(game);
		}
		expect([game.feet.x, high(game), game.feet.z]).toEqual([at.x, (at as { y?: number }).y, at.z]);
	}
	// Online the zone has them up there already.
	const online = begun(loft).game;
	const [zone, rides] = [{ ...loft }, vi.fn()];
	const own = new Own({ me: () => Float32Array.of(zone.x, zone.y, zone.z, 0, 0), walk: () => new Uint8Array(1), ride: rides }, () => {}, (_, dx, dz) => [dx, dz], () => 0);
	own.asks(online.feet);
	const plays = () => {
		for (let t = 0; t < 30; t++) {
			own.walk(online.feet, 1 / 30, 0, 0, false, {} as never);
			arrives(online);
		}
		expect(online.feet.y).toBeCloseTo(loft.y, 1);
		expect(high(online)).toBeCloseTo(loft.y, 1);
		expect(rides).not.toHaveBeenCalled();
	};
	plays();

	// A page that hears of a pile up there before the floor is known, is gone, and hears of it again on the next.
	const bread = { ref: 'bread' as const, count: 3 };
	const hears = (drops: object[] = []) => {
		const { game } = begun(loft, drops);
		const pack = new Pack();
		tally.strays = () => strays({ aside: undefined, lies: game.lies, pack }, []);
		tally.opens({ pack, skills: new Skills() });
		new Lying(game);
		tally.hears({ page: PAGE, ack: 0, refused: [], kept: 0, kept_ms: 1, sheet: { have: {}, skills: {}, piles: [{ page: 7, number: 1, items: [{ item: 'bread', count: 3 }] }] } });
		tally.tidies();
		const save = { outside: { drops: [] as object[] } };
		for (const keeps of game.keeps) keeps(save as never);
		expect(save.outside.drops).toEqual([{ ...bread, pile: '7.1', at: loft }]);
		expect([game.lies.valley.drops.items, tally.owes()]).toEqual([[], []]);
		return { game, drops: JSON.parse(JSON.stringify(save.outside.drops)) as object[] };
	};
	const late = [hears(), hears(hears().drops)].map(({ game }) => game.lies.valley);

	HAMLET.forEach(({ house }, i) => founded(i, furnished(JSON.parse(readFileSync(new URL(`../stands/${house}.json`, import.meta.url), 'utf8')) as Stand, goods(PLANS[house as keyof typeof PLANS]))));
	expect(settled({ x, z })).toBe(true);
	const up = footing.ground({ x, z }, 0, floor(INN) + 3.6);
	for (const { drops, relays } of late) {
		relays!([]);
		for (let t = 0; t < 120; t++) drops.update(1 / 60, new Vector3(0, -99, 0));
		expect(drops.items.map(({ ref, count, pile }) => [ref, count, pile])).toEqual([['bread', 3, '7.1']]);
		expect(Math.abs(drops.items[0].at.y - up)).toBeLessThan(0.5);
	}
	arrives(stays);
	expect([stays.feet.y, high(stays), stays.due]).toEqual([up, up, null]);
	const held = ({ feet, due }: Game, near: number[]) => {
		expect(due).toBe(null);
		for (let t = 0; t < 60; t++) feet.step(1 / 60, 0, 0);
		expect(Math.abs(feet.y - floor(MERCHANTS))).toBeLessThan(0.45);
		const [u, v] = plan(feet);
		expect(Math.hypot(u - near[0], v - near[1]), `${u}, ${v}`).toBeLessThan(2);
	};
	for (const [at, game] of waiting) {
		for (let t = 0; t < 300 && game.due; t++) {
			expect(high(game)).toBe((at as { y?: number }).y);
			game.feet.step(1 / 60, 0, 0);
			arrives(game);
		}
		held(game, plan(at));
		held(begun(at).game, plan(at));
	}
	plays();
	expect(online.due).toBe(null);
	const { allies, game } = begun({ x, y: up, z }, fell);
	expect(game.due).toBe(null);
	expect([game.outside, game.feet.x, game.feet.y, game.feet.z]).toEqual([true, x, up, z]);
	for (const foe of allies) {
		expect(Math.abs(foe.at.y - up)).toBeLessThan(0.5);
		expect(Math.hypot(foe.at.x - x, foe.at.z - z)).toBeLessThan(2);
	}
	const { drops } = game.lies.valley;
	for (let t = 0; t < 120; t++) drops.update(1 / 60, new Vector3(0, -99, 0));
	const heights = Object.fromEntries(drops.items.map(({ ref, at }) => [ref, at.y]));
	expect(Math.abs(heights.coin - up)).toBeLessThan(0.5);
	expect(heights.potion).toBeLessThan(up - 2);

	expect(begun({ x, z }).game.feet.y, 'an old save').toBe(ground({ x, z }));
	expect(begun({ x, y: up + 1, z }).game.feet.y).toBe(up);
});
