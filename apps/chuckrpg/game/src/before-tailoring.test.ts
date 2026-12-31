import { afterEach, describe, expect, it, vi } from 'vitest';
import { pays, spends } from './craft';
import type { Game } from './game';
import { Life, written } from './health';
import { mending } from './mending';
import { Pack, type Ref } from './pack';
import { npcdb, type HeldItem } from './rows';
import { righted } from './roster';
import { keep, read, write, type Save, type Store } from './save';
import { Skills, action, actions, needs } from './skill';
import { tally, totals, type Deed, type Sheet } from './tally';
import { fixes } from './tatters';
import { EACH, TRAITS, roomier, trait } from './traits';
import { Trod } from './trod';
import { Walked } from './walked';
// Made by `keep` of the page as it was before there was a tailor; zone/src/sheet.rs reads the same.
import text from '../zone/src/before-tailoring.json?raw';

const old = JSON.parse(text) as Save;
const drawer = (all = new Map<string, string>()): Store => ({ getItem: (k) => all.get(k) ?? null, setItem: (k, v) => void all.set(k, v), removeItem: (k) => void all.delete(k) });
const has = (pack: Pack): Record<string, number> => Object.fromEntries([...totals(pack)].filter(([, n]) => n).sort());
const sheetOf = (save: Save): Sheet => ({ have: has(new Pack(structuredClone(save.kept))), skills: Object.fromEntries(Object.entries(save.skills!).map(([skill, xp]) => [skill, Math.floor(xp)])), pages: [] });
const HAD = { arrow: 14, bycocket: 1, coal: 2, coin: 137, 'iron-sword': 1, leather: 3, 'leather-vest': 1, 'long-cloak': 1, 'red-jacket': 1, 'red-trousers': 1 };

/** Their health as the game has it once it goes on from `was`. */
function living(was: Save, pack: Pack, skills: Skills): Life {
	const life = new Life();
	life.bolster(pack.total('health') + roomier(skills, 'strength'));
	life.resumes(was.health, pack.total('health'));
	return life;
}

/** The save that is made of a game that went on from `was`. */
function saved(was: Save, pack: Pack, skills: Skills): Save {
	const none = { dropped: [] };
	return JSON.parse(JSON.stringify(keep({ pack, skills, called: was.name, feet: was.outside!.at, me: { yaw: was.yaw }, life: living(was, pack, skills), energy: { now: was.energy }, mana: { now: was.mana }, hours: was.hours, quick: was.quick, tipped: { of: 'poison', arrows: 0 }, lairs: new Map(), seed: was.seed, outside: true, slot: 0, warren: { start: was.at, keep: () => was.warren }, found: new Set(was.chart!.found), walked: new Walked(was.chart!.walked), trod: new Trod(was.chart!.land), pins: {}, lies: { dungeon: none, valley: none }, keeps: [] } as unknown as Game)));
}

afterEach(() => {
	tally.tells = null;
	tally.opens({ pack: new Pack(), skills: new Skills() });
	vi.restoreAllMocks();
});

describe('a character from before there was a tailor', () => {
	it('has none of that profession, and all they had', () => {
		expect(old.skills).not.toHaveProperty('tailoring');
		const store = drawer(new Map([['psx.save', text]]));
		const save = read(0, store)!;
		expect(save).toEqual(old);
		const [pack, skills] = [new Pack(structuredClone(save.kept)), new Skills(save.skills)];
		expect([has(pack), pack.kept]).toEqual([HAD, old.kept]);
		expect(skills.xp).toEqual({ mining: 260.5, smithing: 4100, leatherworking: 2072, cooking: 44 });
		expect([skills.level('tailoring'), skills.level('leatherworking'), skills.level('smithing')]).toEqual([0, 9, 12]);
		expect(righted(save, sheetOf(save), [], 0), 'and the zone changes nothing of it').toBe(save);
	});

	it('has the traits their trades have trained, and grows nimbler as a tailor', () => {
		const skills = new Skills(old.skills);
		expect(TRAITS.map((t) => trait(skills, t))).toEqual([6, 6, 5]);
		skills.gain('tailoring', needs('tailoring', EACH));
		expect(TRAITS.map((t) => trait(skills, t))).toEqual([6, 7, 5]);
		const life = living(old, new Pack(structuredClone(old.kept)), skills);
		expect([life.now, life.most], 'who was full is full, with the point their trades add').toEqual([npcdb.wayfarer.stats.max_hp + 1, npcdb.wayfarer.stats.max_hp + 1]);
	});

	it('weaves and darns at once, and has all of it after a save and a load', () => {
		const store = drawer(new Map([['psx.save', text]]));
		const save = read(0, store)!;
		const [pack, skills] = [new Pack(structuredClone(save.kept)), new Skills(save.skills)];
		const game = { pack, skills };
		pack.add('wool', 4);
		const told: Deed[] = [];
		tally.opens(game);
		tally.tells = (d) => void told.push(d);

		const weave = actions('tailoring').find((a) => a.ref === 'weave-cloth')!;
		for (let k = 0; k < 2; k++) {
			expect(spends(pack, weave)).toBe(true);
			pays(game, 'tailoring', weave, false);
		}
		const worn = () => pack.worn.by_slot.chest as HeldItem;
		fixes(game as Game, mending('darn'), 'darn', worn(), { flaws: 0, spoiled: false, spotless: false });
		tally.tick(1);
		expect(told.map(({ kind, by, changes }) => [kind, by, ...changes.flat()])).toEqual([
			...[0, 1].flatMap(() => [['made', 'weave-cloth', 'wool', -2], ['made', 'weave-cloth', 'cloth', 1]]),
			['made', 'darn-cloth', 'cloth', -1],
			['made', 'darn-cloth'],
		]);
		const [woven, darned] = [weave.xp_reward, action('tailoring', 'darn-cloth').xp_reward];
		expect(skills.xp).toEqual({ ...old.skills, tailoring: 2 * woven + darned });
		expect(has(pack)).toEqual({ ...HAD, cloth: 1 });
		expect(worn()).toMatchObject({ item_ref: 'red-jacket', wear: 0 });

		expect(write(saved(save, pack, skills), 0, store)).toBe(true);
		const next = read(0, store)!;
		expect(next.version).toBe(old.version);
		expect([next.kept, next.skills]).toEqual([pack.kept, skills.xp]);
		for (const at of ['name', 'seed', 'laid', 'energy', 'mana', 'hours', 'chart', 'outside'] as const) expect(next[at], at).toEqual(old[at]);
		const again = new Pack(structuredClone(next.kept));
		const [was, now] = [living(save, pack, skills), living(next, again, new Skills(next.skills))];
		expect([next.health, now.most], 'health is written as it is since traits').toEqual([written(was), was.most]);
		expect(Math.ceil(now.now), 'and is as it was').toBe(Math.ceil(was.now));
		expect([has(again), new Skills(next.skills).xp.tailoring]).toEqual([{ ...HAD, cloth: 1 }, 2 * woven + darned]);
		expect(righted(next, sheetOf(next), [], 0), 'and the zone changes nothing of it').toBe(next);
		for (const ref of ['bycocket', 'leather-vest', 'long-cloak', 'red-trousers'] as Ref[]) {
			const wear = (of: Pack) => [...of.grid.placed.map((l) => l.item), ...Object.values(of.worn.by_slot)].find((i) => i.item_ref === ref)!.wear;
			expect(wear(again), ref).toBe(wear(new Pack(structuredClone(old.kept))));
		}
	});
});
