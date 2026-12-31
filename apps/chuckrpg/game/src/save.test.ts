import { AnimationClip, Vector3 } from 'three';
import { expect, test } from 'vitest';
import { Foe } from './foe';
import { Haunts, type Dweller } from './haunts';
import { Pack } from './pack';
import { CELL } from './dungeon';
import { laid } from './layout';
import { kept } from './ledger';
import { quick } from './quick';
import { below, SHARED, erase, fit, read, write, type Save } from './save';
import { body } from './skeleton.fixture';
import { told } from './title';
import { Warren } from './warren';

const drawer = (full?: Record<string, string>) => {
	const all = new Map(Object.entries(full ?? {}));
	return { getItem: (k: string) => all.get(k) ?? null, setItem: (k: string, v: string) => void all.set(k, v), removeItem: (k: string) => void all.delete(k) };
};
const again = <T>(v: T): T => JSON.parse(JSON.stringify(v));

test('a save comes back as it was, and one that cannot be read is none', () => {
	const store = drawer();
	expect(read(0, store)).toBeNull();
	const save = { version: 1, seed: 7, at: { x: 1, z: 2 } } as Save;
	expect(write(save, 0, store)).toBe(true);
	expect(read(0, store)).toEqual(save);
	const next = { ...save, yaw: 2 };
	write(next, 0, store);
	expect(read(0, store)).toEqual(next);
	// The one before it is still there if this one cannot be read.
	store.setItem('psx.save', '{half');
	expect(read(0, store)).toEqual(save);
	write(next, 0, store);
	expect(read(0, { ...store, getItem: (k) => (k === 'psx.save' ? null : store.getItem(k)) })).toEqual(save);
	expect(read(0, drawer({ 'psx.save': JSON.stringify({ ...save, version: 0 }) }))).toBeNull();
	expect(read(0, drawer({ 'psx.save': '{half' }))).toBeNull();
	expect(write(save, 0, { ...store, setItem: () => { throw new Error('full'); } })).toBe(false);
	expect(write(save, 0, null)).toBe(false);
});

test('each slot has its own save, and an emptied one has none left', () => {
	const store = drawer({ 'psx.save': JSON.stringify({ version: 1, seed: 1 }) });
	// What was saved when there was but one slot is in the first.
	expect([0, 1, 2].map((n) => read(n, store)?.seed)).toEqual([1, undefined, undefined]);
	for (const seed of [5, 6]) expect(write({ version: 1, seed } as Save, 2, store)).toBe(true);
	expect([0, 1, 2].map((n) => read(n, store)?.seed)).toEqual([1, undefined, 6]);
	erase(2, store);
	expect([0, 1, 2].map((n) => read(n, store)?.seed)).toEqual([1, undefined, undefined]);
	expect(write({ version: 1, seed: 3 } as Save, null, store)).toBe(false);
	expect(read(0, store)?.seed).toBe(1);
});

test('a warren comes back with what was done to it', () => {
	const was = new Warren(3);
	const props = was.props(was.start, 60);
	const door = props.find((p) => p.kind === 'door')!;
	const crate = props.find((p) => p.kind === 'crate' || p.kind === 'barrel' || p.kind === 'vase')!;
	was.push(door, { x: door.x + 2, z: door.z + 2 });
	while (!was.smash(crate));
	const torch = was.torches(was.start).find((t) => !t.altar)!;
	was.pull(torch);
	const at = { x: door.x, z: door.z };
	const now = new Warren(3);
	now.restore(again(was.keep()), at);
	expect(now.swung(door)).toBe(was.swung(door));
	expect(now.standing(crate)).toBe(false);
	expect(now.burns(torch)).toBe(false);
	expect(now.start).toEqual(at);
	expect(now.keep()).toEqual(was.keep());
});

test('those who are about when the game is saved come back too, and the dead do not', () => {
	const who = (id: string): Dweller => ({ id, kind: 'bandit', at: { x: 0, z: 0 }, yaw: 0, gone: 0 });
	const warren = { near: () => [], block: () => { throw new Error('none'); } };
	const was = new Haunts(warren, { dead: ['a'], changed: [who('b'), { ...who('c'), gone: 4 }] });
	const kept = was.keep([{ who: { ...who('b'), gone: 8 }, dead: false }, { who: who('c'), dead: true }]);
	expect(kept).toEqual({ dead: ['a', 'c'], changed: [{ ...who('b'), gone: 8 }] });
	expect(new Haunts(warren, again(kept)).next({ x: 0, z: 0 }, new Set())?.id).toBe('b');
});

test('a pack goes on from what was kept', () => {
	const was = new Pack();
	was.add('coin', 12);
	was.light();
	const now = new Pack(again(was.kept));
	expect(now.kept).toEqual(was.kept);
	now.add('coin', 3);
	expect([now.count('coin'), was.count('coin')]).toEqual([15, 12]);
});

test('whoever is healed is whole but for what they have lost, unless they are down', () => {
	const f = new Foe(body(), new AnimationClip('idle', 1, []));
	expect(f.heal()).toBe(false);
	const limb = (name: string) => f.limbs.find((l) => l.name === name)!;
	limb('chest').health = 1;
	limb('upperarm_l').health = 0;
	expect(f.heal()).toBe(true);
	expect(f.limbs.every((l) => !l.hurt)).toBe(true);
	f.cut(limb('head'), 9, new Vector3(1, 0, 0));
	f.lose(0, new Vector3(1, 0, 0));
	limb('chest').health = 1;
	if (f.fallen) expect(f.heal()).toBe(false);
});

test('a dungeon laid out anew since a save takes nothing from the player but their place in it', () => {
	const warren = new Warren(3);
	const at = { x: warren.start.x, z: warren.start.z };
	const pack = new Pack();
	pack.add('coin', 40);
	const ally: Dweller = { id: 'ally 0', kind: 'bandit', at: { x: 900, z: 900 }, yaw: 0, gone: 4 };
	const was = { version: 1, seed: 3, laid: laid(3), at, yaw: 2, health: 50, kept: pack.kept, warren: { ...warren.keep(), blows: [['0,0,1', 3]] }, haunts: { dead: ['0,0,0'], changed: [] }, lairs: [], allies: [ally, { ...ally, id: 'ally 1' }], drops: [{ ref: 'coin', at }] } as Save;
	expect(fit(was, warren)).toEqual({ save: was, moved: false });
	const { laid: _, ...old } = was;
	expect(fit(old, warren).moved).toBe(false);

	const wall = { x: -0.5 * CELL, z: -0.5 * CELL };
	while (warren.open(Math.floor(wall.x / CELL), Math.floor(wall.z / CELL))) wall.x -= CELL;
	for (const save of [{ ...was, laid: 'other' }, { ...was, at: wall }, { ...old, at: wall }]) {
		const { save: now, moved } = fit(again(save), warren);
		expect(moved).toBe(true);
		expect([now.at, now.health, now.seed]).toEqual([warren.start, 50, 3]);
		expect(new Pack(now.kept).count('coin')).toBe(40);
		expect(now.allies.map((a) => [a.id, a.gone])).toEqual([['ally 0', 4], ['ally 1', 4]]);
		for (const a of now.allies) expect(Math.hypot(a.at.x - warren.start.x, a.at.z - warren.start.z)).toBeLessThan(2);
		expect([now.warren.blows, now.haunts.dead, now.drops]).toEqual([[], [], []]);
	}
});

test('the shared dungeon and the player\'s own are kept apart, and what they carry goes with them', () => {
	const pack = new Pack();
	pack.add('coin', 40);
	const spot = { x: 5, z: 6 };
	const own = { version: 1, seed: 3, laid: laid(3), at: spot, yaw: 2, health: 50, kept: pack.kept, warren: { ...new Warren(3).keep(), blows: [['0,0,1', 3]] }, haunts: { dead: ['0,0,0'], changed: [] }, lairs: [], allies: [], drops: [{ ref: 'coin', at: spot }], chart: { found: ['mill'], pins: { valley: spot, dungeon: spot } } } as Save;
	const never = () => { throw new Error('there is one'); };
	expect(below(own, false, never)).toBe(own);
	const shared = below(again(own), true, never);
	expect([shared.seed, shared.warren.blows, shared.haunts.dead, shared.drops, shared.chart]).toEqual([SHARED, [], [], [], { found: ['mill'], walked: undefined, pins: { valley: spot } }]);
	expect([new Pack(shared.kept).count('coin'), shared.health]).toEqual([40, 50]);
	expect(below(shared, true, never)).toBe(shared);
	const back = below(again(shared), false, never);
	expect([back.seed, back.at, back.warren.blows, back.haunts.dead, back.drops, back.chart?.pins]).toEqual([3, spot, [['0,0,1', 3]], ['0,0,0'], own.drops, own.chart?.pins]);
	expect(back.aside?.seed).toBe(SHARED);
	expect(below({ ...shared, aside: undefined }, false, () => 8).seed).toBe(8);
});

test('the mark of a layout is the same each time, and another for another dungeon', () => {
	expect(laid(3)).toBe(laid(3));
	expect(new Set([1, 2, 3, 4].map(laid)).size).toBe(4);
});

test('a save goes on whatever is amiss with one of those who go along', () => {
	const warren = new Warren(3);
	const at = { x: warren.start.x, z: warren.start.z };
	const ally = (id: string, more: Partial<Dweller> = {}): Dweller => ({ id, kind: 'bandit', at: { x: at.x + 1, z: at.z }, yaw: 1, gone: 0, ...more });
	const was = { version: 1, seed: 3, laid: laid(3), at, yaw: 200, kept: new Pack().kept, warren: warren.keep(), lairs: [], drops: [], haunts: { dead: ['a'], changed: [ally('b'), ally('c', { at: { x: NaN, z: 1 } }), ally('d', { yaw: -300 })] }, allies: [ally('ally 0', { yaw: -105.6 }), ally('ally 1', { at: { x: NaN, z: NaN }, yaw: NaN })] } as unknown as Save;
	const { save, moved } = fit(again(was), warren);
	expect(moved).toBe(false);
	expect(save.allies.map((a) => a.id)).toEqual(['ally 0', 'ally 1']);
	expect(save.allies.map((a) => a.at)).toEqual([was.allies[0].at, at]);
	expect(save.haunts.changed.map((a) => a.id)).toEqual(['b', 'd']);
	expect(save.haunts.dead).toEqual(['a']);
	for (const { yaw } of [save, ...save.allies, ...save.haunts.changed]) expect(Math.abs(yaw)).toBeLessThanOrEqual(Math.PI);
	expect(Math.sin(save.allies[0].yaw)).toBeCloseTo(Math.sin(-105.6));
});

test('a save made out in the valley is told of as such, and keeps what lies there if the dungeon is laid out anew', () => {
	const outside = { drops: [{ ref: 'potion' as const, at: { x: 3, z: 4 } }], at: { x: 20, z: 36, yaw: 1 } };
	const warren = new Warren(7);
	const save = { version: 1, seed: 7, at: { ...warren.start }, yaw: 0, laid: 'otherwise', kept: new Pack().kept, allies: [], drops: [], outside } as unknown as Save;
	const { save: now, moved } = fit(save, warren);
	expect(moved).toBe(true);
	expect(now.outside).toEqual(outside);
	// Its compass is that of the first door again.
	expect(fit({ ...save, north: 1 }, warren).save.north).toBeUndefined();
	expect(fit({ ...save, laid: laid(7), north: 1 }, warren).save.north).toBe(1);
	expect(told(save, 0)).toContain('The valley');
	expect(told({ ...save, outside: { drops: [] } }, 0)).not.toContain('The valley');
});

test('what was taken from the houses comes back, and a save from before there was any to take has taken nothing', () => {
	const store = drawer();
	const save = { version: 1, seed: 7, at: { x: 1, z: 2 }, taken: { '3': [0, 4], '11': [2] } } as unknown as Save;
	write(save, 0, store);
	expect(kept(read(0, store)).taken).toEqual({ 'merchants_house_half_timber_a@71': [0, 4], 'viking_medium_house_a@131': [2] });
	const old = drawer({ 'psx.save': JSON.stringify({ version: 1, seed: 7, at: { x: 1, z: 2 } }) });
	expect(kept(read(0, old)).taken).toEqual({});
	expect(kept(null)).toEqual({ taken: {}, placed: {} });
	const warren = new Warren(3);
	expect(fit({ ...save, laid: 'other', allies: [] }, warren).save.taken).toEqual(save.taken);
});

test('a save keeps what is at the number keys, and one of before has the first of the spells there', () => {
	const store = drawer();
	const old = { version: 1, seed: 7, at: { x: 1, z: 2 }, spell: 'heal' } as Save;
	write({ ...old, quick: ['rally', null] }, 0, store);
	expect(quick(read(0, store)!.quick)[0]).toBe('rally');
	write(old, 0, store);
	expect(quick(read(0, store)!.quick)).toEqual(quick());
});

test('the altar a death leads back to is of the dungeon it is in, and goes when that is laid out anew', () => {
	const mine = { version: 1, seed: 7, laid: 'a', at: { x: 9, z: 9 }, altar: { x: 1, z: 2 }, yaw: 0, allies: [] } as unknown as Save;
	const shared = again(below(mine, true, () => 0));
	expect(shared.altar).toBeUndefined();
	const back = below({ ...shared, altar: { x: 5, z: 5 } }, false, () => 0);
	expect([back.altar, back.at]).toEqual([mine.altar, mine.at]);
	expect(fit(mine, new Warren(7)).save.altar).toBeUndefined();
});
