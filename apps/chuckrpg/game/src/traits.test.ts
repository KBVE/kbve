import { describe, expect, it } from 'vitest';
import { Pack } from './pack';
import { practised } from './practice';
import { npcdb, professiondb } from './rows';
import { Skills, needs, type Skill } from './skill';
import { EACH, TRAITS, harder, roomier, trait, trains } from './traits';

const at = (levels: Partial<Record<Skill, number>>) => new Skills(Object.fromEntries(Object.entries(levels).map(([s, n]) => [s, needs(s as Skill, n)])));

describe('the traits', () => {
	it('are each trained by some professions, and every profession trains one', () => {
		const all = (Object.keys(professiondb) as Skill[]).map(trains);
		expect(new Set(all)).toEqual(new Set(TRAITS));
	});

	it('neither add nor take where the row of the wayfarer has them begin', () => {
		for (const t of TRAITS) expect([trait(new Skills(), t), roomier(new Skills(), t), harder(new Skills(), t)]).toEqual([npcdb.wayfarer.stats[t], 0, 1]);
	});

	it('grow by the levels of all that trains them together, and of nothing else', () => {
		const some = at({ mining: EACH - 3, smithing: 3, thievery: EACH - 1 });
		expect(TRAITS.map((t) => trait(some, t))).toEqual([6, 5, 5]);
		expect(roomier(some, 'strength')).toBe(1);
		expect(practised({ skills: some }, 'swordsmanship')).toBeCloseTo(1.01, 6);
		expect(practised({ skills: some }, 'wandcraft')).toBe(1);
	});

	it('has every level counted once as it is come to', () => {
		const skills = new Skills();
		skills.gain('mining', 1);
		expect(skills.taught).toBe(0);
		skills.gain('mining', needs('mining', 3));
		expect(skills.taught).toBe(1);
	});
});

it('has a blow of the first sword worth one, and one with nothing in hand as well', () => {
	const pack = new Pack();
	expect([pack.attack, pack.edge]).toEqual([6, 1]);
	expect(new Pack({ grids: { pack: { width: 1, height: 1, placed: [] } }, worn: { by_slot: {} } }).edge).toBe(1);
});
