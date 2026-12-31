import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { FILLS, HIVES, KEEPS } from './bees';
import { belongings } from './belongings';
import { SLOTS, brings, named as placed, pay, type State } from './bounty';
import { boughs, bundles, girth } from './bough';
import { posted, signed } from './contract';
import { gives, teaches } from './craft';
import { TWIGS, felling, logs, named as rooted } from './felling';
import { archer, keeps, quiverful } from './haunts';
import { crushed, within } from './lock';
import { haul } from './loot';
import { PORTRAIT, type Some } from './pack';
import { itemdb, professiondb, questdb } from './rows';
import { SHARED } from './save';
import { action, actions, type Skill } from './skill';
import { BELOW, blocks, bounties, bounty, contracts, foe, growth, growths, job, packed, prop, sourced, wooded } from './sources';
import { APART, LEVELS } from './stairs';
import { SOURCES, lesson, type Counts, type Source } from './tally';
import { KINDS } from './tree';
import { VEINS, Working, blows, deep, frees, heart, named, seam } from './vein';
import { woods } from './valley';
import { Warren } from './warren';

const HINT = 'run node bake/rules.mjs in apps/chuckrpg/game, then the zone has to be built again';
const had = new Uint8Array(readFileSync(new URL('../zone/src/sources.bin', import.meta.url)));
const rules = JSON.parse(readFileSync(new URL('../zone/src/rules.json', import.meta.url)).toString()) as { below: typeof BELOW; growths: Record<string, { by: string[]; most: Counts; back: number }>; lodes: Record<string, { by: string[]; most: Counts; back: number }>; contracts: unknown; bounties: unknown; works: Record<string, { xp: number; skill: string }> };

/** Takes the file apart as zone/src/sources.rs does. */
function read(from: Uint8Array): Map<string, Counts> {
	const view = new DataView(from.buffer, from.byteOffset, from.byteLength);
	let at = 0;
	const u8 = () => view.getUint8(at++);
	const u16 = () => view.getUint16((at += 2) - 2, true);
	const text = (long: number) => new TextDecoder().decode(from.subarray(at, (at += long)));
	expect(text(4)).toBe('PSR1');
	const items = Array.from({ length: u16() }, () => text(u8()));
	const many = view.getUint32((at += 4) - 4, true);
	const all = new Map<string, Counts>();
	for (let i = 0; i < many; i++) {
		const name = `${u8()} ${text(u8())}`;
		expect(all.has(name), name).toBe(false);
		all.set(name, Object.fromEntries(Array.from({ length: u8() }, () => [items[u16()], u16()])));
	}
	expect(at).toBe(from.length);
	return all;
}
const zone = read(had);
const sums = (all: readonly { ref: string; count: number }[]): Counts => {
	const by: Counts = {};
	for (const { ref, count } of all) if (ref in itemdb) by[ref] = (by[ref] ?? 0) + count;
	return by;
};
const fits = (some: Counts, most: Counts | undefined, what: string) => {
	for (const [ref, count] of Object.entries(some)) expect(most?.[ref] ?? 0, `${what} ${ref}`).toBeGreaterThanOrEqual(count);
};
/** Some blocks of each level: about its middle and its stairs, and at the corners of what is baked. */
const sample = Array.from({ length: LEVELS }, (_, level) => [[0, 0], [1, 0], [-2, 0], [-3, 1], [2, -3], [4, 5], [-7, 6], [BELOW.x, BELOW.z], [-BELOW.x, BELOW.z], [BELOW.x, -BELOW.z], [-BELOW.x, -BELOW.z]].map(([x, z]): [number, number] => [level * APART + x, z])).flat();

const hung = (ref: string) => [0, 1, 2, 3, 4, 5].find((day) => (posted(day) as string[]).includes(ref))!;

describe('what the dungeon holds, as the zone has it', () => {
	it('is as the game has it, every block of it', () => {
		const now = packed();
		expect(now.length === had.length && now.every((b, i) => b === had[i]), HINT).toBe(true);
		expect(had.length).toBeLessThan(1.5e6);
		expect(rules.below).toEqual(BELOW);
	});

	it('is in the order the zone is promised', () => {
		const names = [...zone.keys()].map((name) => Buffer.from(name));
		expect(names.every((name, i) => !i || Buffer.compare(names[i - 1], name) < 0)).toBe(true);
	});

	it('is laid out the same whichever way someone comes, and in a warren that was played in', () => {
		const strip = ({ props, foes, heaps, veins }: ReturnType<Warren['block']>) => JSON.stringify({ props, foes, heaps, veins });
		const one = new Warren(SHARED);
		const there = sample.map(([bx, bz]) => strip(one.block(bx, bz)));
		const other = new Warren(SHARED, null, true);
		for (const [bx, bz] of [...sample].reverse()) for (const [dx, dz] of [[1, 0], [0, 1], [0, 0]]) other.block(bx + dx, bz + dz);
		other.restore(one.keep(), other.start);
		expect(sample.map(([bx, bz]) => strip(other.block(bx, bz)))).toEqual(there);
	});

	it('is never less than what a page finds there, broken, picked or searched', () => {
		const warren = new Warren(SHARED);
		let found = 0;
		for (const [bx, bz] of sample) {
			const { foes, heaps, props } = warren.block(bx, bz);
			for (const p of props) {
				const has = zone.get(`${SOURCES.prop} ${p.id}`);
				for (const way of [haul, within, crushed]) fits(sums(way(p)), has, p.id);
				if (p.kind === 'painting') expect(has).toEqual({ [PORTRAIT]: 1 });
				expect(prop(SHARED, p.id)?.most, p.id).toEqual(has);
				found += has ? 1 : 0;
			}
			const dead = [...foes.map((_, i) => [keeps(foes[0]), `${bx},${bz},${i}`] as const), ...heaps.filter((h) => h.trap || h.guard).map((h) => ['skeleton', h.id] as const)];
			for (const [kind, id] of dead) {
				const has = zone.get(`${SOURCES.foe} ${id}`);
				const most = archer(id) ? quiverful(id) : 0;
				for (let arrows = 0; arrows <= most; arrows++) for (const bow of archer(id) ? [true, false] : [false]) fits(sums(belongings(kind, id, { arrows, bow }).grid.placed.map(({ item }) => ({ ref: item.item_ref, count: item.count }))), has, id);
				expect(foe(SHARED, id)?.most, id).toEqual(has);
				found += has ? 1 : 0;
			}
		}
		expect(found).toBeGreaterThan(200);
	});

	it('is of nobody\'s own dungeon, past its edge, or made up', () => {
		const [, id] = [...zone.keys()].find((name) => name.startsWith('1 '))!.split(' ');
		expect(prop(SHARED, id)).not.toBeNull();
		expect(prop(SHARED + 1, id)).toBeNull();
		expect(sourced({ kind: 'prop', id }, 7)).toBeNull();
		for (const made of ['', '0,0', '0,0,9999', `${BELOW.x + 1},0,0`, `0,${BELOW.z + 1},0`, `${LEVELS * APART},0,0`, '0,0,0 ', 'raised 0', 'constructor', '1e1,0,0']) expect([prop(SHARED, made), foe(SHARED, made)], made).toEqual([null, null]);
		expect(foe(SHARED, id), 'a prop is nobody').toEqual(zone.has(`2 ${id}`) ? expect.anything() : null);
	});
});

describe('what grows, as the zone has it', () => {
	const all = growths();
	const best = (skill: Skill, ref: string): Some[] => gives(actions(skill).find((a) => a.ref === ref)!, professiondb[skill].max_level, () => 0);
	const most = (id: string) => rules.growths[id]?.most;

	it('is as the game has it, each by actions the zone knows', () => {
		expect(JSON.stringify(Object.fromEntries(all)) === JSON.stringify(rules.growths), HINT).toBe(true);
		for (const [id, { back, by, most }] of all) {
			expect(by.length && by.every((ref) => ref in rules.works), id).toBe(true);
			expect(Math.min(back, ...Object.values(most)), id).toBeGreaterThan(0);
		}
	});

	it('is never less than a vein gives at its best, worked blow by blow', () => {
		for (const [id, v] of VEINS.map((v) => [`vein ${named(v)}`, v] as const)) {
			const a = action('mining', v.ore);
			const work = new Working(seam(v, blows(a), 0, 1), deep(a));
			const got: { ref: string; count: number }[] = [{ ref: 'stone', count: 1 }];
			while (!work.finished) if (work.strike(...work.next!, true) === 'frees') got.push(...frees(a, professiondb.mining.max_level, () => 0));
			expect(work.spotless).toBe(true);
			fits(sums([...got, ...heart(a, () => 0)]), most(id), id);
		}
	});

	it('is never less than a tree gives with every bough lopped before it is cut up, or none', () => {
		for (const t of woods()) {
			const of = KINDS[t.kind];
			const id = `tree ${rooted(t)}`;
			if (of.build === 'bush') {
				fits(sums(Array.from({ length: TWIGS }, () => [...best('woodcutting', 'gather-branches'), ...best('woodcutting', 'gather-leaves')]).flat()), most(id), id);
				continue;
			}
			const last = of.dead ? [] : ['gather-branches', 'gather-leaves', 'strip-bark'].flatMap((ref) => best('woodcutting', ref));
			const trunk = Array.from({ length: logs(felling(t), 9, 0) }, () => best('woodcutting', felling(t).ref)).flat();
			const lopped = boughs(of).flatMap((b) => [...Array.from({ length: bundles(girth(b, t.size), 0) }, () => best('woodcutting', 'gather-branches')).flat(), ...(of.dead ? [] : best('woodcutting', 'gather-leaves'))]);
			fits(sums([...trunk, ...last, ...lopped]), most(id), id);
			fits(sums([...trunk, ...last, ...boughs(of).flatMap(() => best('woodcutting', 'gather-branches'))]), most(id), id);
		}
	});

	it('is never less than what is done there once gives', () => {
		for (const [id, { by }] of all) {
			if (/^(tree|vein) /.test(id)) continue;
			const { skill } = rules.works[by[0]];
			fits(sums(best(skill as Skill, by[0])), most(id), id);
		}
		expect(all.get('hive 0')).toEqual({ by: [KEEPS.ref], most: expect.anything(), back: FILLS });
		expect(HIVES.every((_, i) => all.has(`hive ${i}`))).toBe(true);
	});

	it('is found by its name, with as much to learn as the zone lets it teach, and nothing that is made up', () => {
		const some = [...all].filter(([id], i) => !id.startsWith('tree ') && i % 40 === 0);
		for (const [id, { by, most, back }] of some) {
			const source = growth(id)!;
			expect(source, id).toMatchObject({ kind: 'growth', id, most, back });
			const { skill, xp } = rules.works[by[0]];
			expect(source.most[lesson(skill)], id).toBe(xp * Object.values(most).reduce((n, m) => n + m, 0));
		}
		const t = woods().find((t) => KINDS[t.kind].build === 'upright')!;
		expect(wooded(t)?.most).toMatchObject(all.get(`tree ${rooted(t)}`)!.most);
		for (const made of ['', 'tree 0.0,0.0', 'tree', 'vein 0,0', 'vein 0,0,vein 1', 'vein 9999,0,vein 1', 'hive 3', 'web 0']) expect(growth(made), made).toBeNull();
		const far = [23, 24, 25, 26, 27, 28].flatMap((x) => new Warren(SHARED).block(2 * APART + x, 0).veins ?? []);
		expect(far.length).toBeGreaterThan(0);
		for (const v of far) {
			expect(all.has(`vein ${v.id}`), 'past what is baked').toBe(false);
			expect(growth(`vein ${v.id}`), v.id).toMatchObject({ kind: 'growth', most: rules.lodes[v.ore].most, back: rules.lodes[v.ore].back });
		}
		const lode = [...all.keys()].find((id) => /,vein /.test(id))!;
		expect([sourced({ kind: 'growth', id: lode }, SHARED)?.id, sourced({ kind: 'growth', id: lode }, 7)]).toEqual([lode, null]);
	});
});

describe('what work pays, as the zone has it', () => {
	const pays = (from: Source | null) => from?.most;

	it('is never less than what a bounty or a contract does', () => {
		expect([rules.contracts, rules.bounties]).toEqual([contracts(), bounties()]);
		SLOTS.forEach(({ asks, wants }, slot) => {
			for (const level of asks)
				for (const want of wants)
					for (const state of ['proven', 'bound'] as State[]) {
						if (want === 'dead' && state === 'bound') continue;
						const coin = pay({ coin: Math.round(20 + 2.5 * level) }, state);
						fits({ coin, [lesson('shadowcraft')]: teaches(brings(state), level, false) }, pays(bounty({ seed: SHARED, day: 3, slot }, 3)), `${slot}`);
					}
		});
		for (const [ref, { rewards }] of Object.entries(questdb)) expect(pays(job({ ref: ref as keyof typeof questdb, day: hung(ref) }, 9))).toEqual({ coin: rewards.currency, [lesson(rewards.xp_skill_ref)]: rewards.xp });
	});

	it('is named by its day, and by none that is not to be paid', () => {
		const [ref] = posted(5);
		expect(posted(6)).not.toContain(ref);
		expect(job({ ref, day: 6 }, 7), 'signed as the day turned').toBeNull();
		expect(job({ ref, day: 5 }, 5)).toMatchObject({ kind: 'contract', id: signed(ref, 5) });
		expect(bounty({ seed: SHARED, day: 5, slot: 2 }, 6)).toMatchObject({ kind: 'bounty', id: placed({ seed: SHARED, day: 5, slot: 2 }) });
		expect([job({ ref, day: 6 }, 5), job({ ref, day: 5 }, 1806), bounty({ seed: SHARED, day: 6, slot: 0 }, 5), bounty({ seed: 7, day: 5, slot: 0 }, 5)]).toEqual([null, null, null, null]);
	});
});

it('goes through every block once', () => {
	const seen = new Set([...blocks()].map(([bx, bz]) => `${bx},${bz}`));
	expect(seen.size).toBe(BELOW.levels * (2 * BELOW.x + 1) * (2 * BELOW.z + 1));
});
