import { describe, expect, it, vi } from 'vitest';
import { Pack, kind, type Ref } from './pack';
import { itemdb, professiondb } from './rows';
import { rules } from './rules';
import { most, offers, old, salvaged, salvages, share, yields, type Salvager } from './salvage';
import { Skills, actions, needs } from './skill';
import { mending, mendOf } from './mending';
import { life } from './wear';

const SKILLS: Salvager[] = ['smithing', 'leatherworking', 'tailoring'];
const all = SKILLS.flatMap((skill) => salvages(skill).map((a) => ({ skill, a, ref: a.inputs![0].item_ref as Ref })));
const { shops } = JSON.parse(rules()) as { shops: Record<string, { wares: Record<string, number>; pays: Record<string, number> }> };
const made = (ref: string) => (Object.keys(professiondb) as (keyof typeof professiondb)[]).flatMap((s) => actions(s)).find((a) => a.outputs?.[0]?.item_ref === ref);
const game = (level = 60) => ({ pack: new Pack(), skills: new Skills({ smithing: needs('smithing', level), leatherworking: needs('leatherworking', level) }) });

describe('what is taken apart', () => {
	it('is of things there are, each by one row', () => {
		expect(all.length).toBeGreaterThan(50);
		expect(new Set(all.map(({ ref }) => ref)).size).toBe(all.length);
		for (const { a } of all) for (const { item_ref } of [...a.inputs!, ...a.outputs!]) expect(item_ref in itemdb, `${a.ref}: ${item_ref}`).toBe(true);
	});
	it('gives back at most three quarters of what it was made of', () => {
		for (const { a, ref } of all) {
			const from = made(ref)?.inputs?.find((i) => i.item_ref === a.outputs![0].item_ref);
			if (from) expect(most(a), a.ref).toBeLessThanOrEqual(from.quantity * 0.75);
		}
	});
	it('is worth less than any shop asks for the thing, so that none is bought to be melted', () => {
		const price = (ref: string) => kind(ref as Ref).buy_price ?? 0;
		for (const { a, ref } of all) {
			const back = a.outputs![0].item_ref;
			for (const { wares } of Object.values(shops)) if (wares[ref]) expect(most(a) * price(back), a.ref).toBeLessThan(wares[ref]);
			const pays = Math.max(0, ...Object.values(shops).map((s) => s.pays[back] ?? 0));
			if (price(ref)) expect(most(a) * pays, a.ref).toBeLessThan(price(ref));
		}
	});
	it('makes no metal cheap enough to be forged into what a shop pays more for', () => {
		const bar = Math.min(...all.filter(({ a }) => a.outputs![0].item_ref === 'iron-bar').map(({ a, ref }) => Math.min(...Object.values(shops).map((s) => s.wares[ref] ?? Infinity)) / most(a)));
		for (const a of actions('smithing').filter((a) => a.inputs?.some((i) => i.item_ref === 'iron-bar') && a.outputs))
			expect(bar * a.inputs!.find((i) => i.item_ref === 'iron-bar')!.quantity, a.ref).toBeGreaterThanOrEqual(Math.max(0, ...Object.values(shops).map((s) => s.pays[a.outputs![0].item_ref] ?? 0)) * a.outputs![0].quantity);
	});
	it('gives less the more it is worn, and more to a better hand', () => {
		const sword = all.find(({ ref }) => ref === 'iron-sword')!.a;
		expect(share(sword, 1, 60)).toBeCloseTo(1.5);
		expect(share(sword, 1, 10)).toBeCloseTo(1);
		expect(share(sword, 0.1, 60)).toBeCloseTo(0.15);
		expect(yields(sword, 0.1, 60, () => 0.1)).toEqual([{ ref: 'iron-bar', count: 1 }]);
		expect(yields(sword, 0.1, 60, () => 0.2)).toEqual([{ ref: 'scrap-metal', count: 1 }]);
		expect(yields(sword, 1, 60, () => 0)).toEqual([{ ref: 'iron-bar', count: 2 }]);
		for (const { a } of all) for (const r of [0, 0.999]) expect(yields(a, 1, 99, () => r)[0]?.count ?? 0).toBeLessThanOrEqual(a.outputs![0].quantity);
	});
	it('never gives back what mending it first took, where that is of the same', () => {
		for (const { a, ref } of all) {
			const how = mendOf(ref);
			const cost = how && mending(how).inputs?.find((i) => i.item_ref === a.outputs![0].item_ref)?.quantity;
			// Mended and then melted there is never more than was in it to begin with, less the mending.
			if (cost) expect(most(a) - cost, a.ref).toBeLessThan((made(ref)?.inputs?.[0].quantity ?? 5) * 0.75);
		}
	});
	it('is only what lies in the pack with no sigil on it, the most worn first', () => {
		const g = game();
		g.pack.add('iron-sword', 1, undefined, 10);
		g.pack.add('iron-sword', 1, undefined, life('iron-sword') - 10);
		g.pack.add('iron-sword', 1, undefined, 0, 'sigil-of-the-edge');
		g.pack.add('leather-vest');
		expect(old(g, 'smithing').map((i) => i.wear)).toEqual([life('iron-sword') - 10, 10]);
		expect(old(g, 'leatherworking')).toHaveLength(1);
		expect(Object.values(g.pack.worn.by_slot).some((i) => i.item_ref === 'iron-sword')).toBe(true);
	});
	it('goes with its coal, is taught by, and the very piece that was chosen', () => {
		const g = game(12);
		g.pack.add('iron-sword', 1, undefined, 10);
		g.pack.add('iron-sword', 1, undefined, 500);
		let chosen: Parameters<typeof salvaged>[3] | undefined;
		const [worst] = offers(g, 'smithing', (_, item) => void (chosen = item));
		expect(worst.does()).toBeTruthy();
		expect(chosen).toBeUndefined();
		g.pack.add('coal', 2);
		expect(worst.does()).toBeUndefined();
		expect(chosen!.wear).toBe(500);
		const [a, was] = [all.find(({ ref }) => ref === 'iron-sword')!.a, g.skills.xp.smithing!];
		const work = { spoiled: false, spotless: true };
		expect(salvaged(g, 'smithing', a, chosen!, work)).toBe(true);
		expect(old(g, 'smithing').map((i) => i.wear)).toEqual([10]);
		expect(g.pack.count('coal')).toBe(1);
		expect(g.pack.count('iron-bar') + g.pack.count('scrap-metal')).toBeGreaterThan(0);
		expect(g.skills.xp.smithing!).toBeGreaterThan(was);
		expect(salvaged(g, 'smithing', a, chosen!, work)).toBe(false);
		expect(g.pack.count('coal')).toBe(1);
	});
	it('is told of as work on that very piece, with what it takes, and as perhaps nothing where nothing is all that may come', () => {
		const g = game(12);
		for (const ref of ['iron-sword', 'blackened-breastplate', 'leather-gloves', 'leather-boots'] as Ref[]) g.pack.add(ref);
		const told = (skill: Salvager) => offers(g, skill, () => {}).map(({ says }) => says);
		expect(told('smithing')).toContain('Melt down Blackened Breastplate (100%) (needs Smithing 14)');
		expect(told('smithing').find((s) => s.includes('Iron Sword'))).toMatch(/^Melt down Iron Sword \(100%\) with 1 Coal: about 1\.\d Iron Bar$/);
		expect(told('leatherworking').find((s) => s.includes('Gloves'))).toMatch(/^Take apart Leather Gloves \(100%\): about 0\.\d Leather, or nothing$/);
		expect(told('leatherworking').find((s) => s.includes('Boots'))).toMatch(/^Take apart Leather Boots \(100%\): about 1\.\d Leather$/);
		const { a } = all.find(({ ref }) => ref === 'leather-gloves')!;
		const roll = vi.spyOn(Math, 'random').mockReturnValue(0.999);
		salvaged(g, 'leatherworking', a, old(g, 'leatherworking').find((i) => i.item_ref === 'leather-gloves')!, { spoiled: false, spotless: true });
		roll.mockRestore();
		expect(g.pack.news).toContain('Nothing of it could be saved');
	});
	it('is lost to work that was spoiled', () => {
		const g = game();
		g.pack.add('leather-vest');
		const [item] = old(g, 'leatherworking');
		salvaged(g, 'leatherworking', all.find(({ ref }) => ref === 'leather-vest')!.a, item, { spoiled: true, spotless: false });
		expect([old(g, 'leatherworking').length, g.pack.count('leather')]).toEqual([0, 0]);
	});
});
