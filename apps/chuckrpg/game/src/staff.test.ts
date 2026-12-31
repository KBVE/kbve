import { describe, expect, it } from 'vitest';
import { haul } from './loot';
import { BLOWS, STRIKES } from './moves';
import { ARROW, BOW, Pack, SWORD, slot, type Ref } from './pack';
import { potency } from './potency';
import { itemdb } from './rows';
import { SPELLS } from './sorcery';
import { haft, heart } from './staff';
import { STAVES, WAND } from './staves';
import { goes } from './trade';
import { Warren } from './warren';

const having = (...refs: Ref[]) => {
	const pack = new Pack();
	for (const ref of refs) pack.add(ref);
	pack.news.length = 0;
	return pack;
};
const held = (pack: Pack) => pack.worn.by_slot[SWORD]?.item_ref;

describe('a staff', () => {
	it('makes every spell stronger, and most of all those of its own school', () => {
		for (const s of SPELLS) {
			expect(potency(null, s)).toBe(1);
			expect(potency('iron-sword', s)).toBe(1);
			expect(potency(WAND, s)).toBe(1);
			expect(potency('ash-staff', s)).toBeCloseTo(1 + itemdb['ash-staff'].equipment.bonuses.extra.spell_power);
		}
		expect(potency('ember-staff', 'fireball')).toBeCloseTo(1.5);
		expect(potency('ember-staff', 'frost-nova')).toBeCloseTo(1.15);
		expect(potency('rime-staff', 'frost-nova')).toBeCloseTo(1.5);
		expect(potency('wardens-staff', 'heal')).toBe(potency('wardens-staff', 'barrier'));
	});

	it('is taken in hand by R after the bow, and the sword after it, of what there is', () => {
		const pack = having(BOW, 'ash-staff', 'rime-staff');
		const round = [0, 1, 2].map(() => (expect(pack.change()).toBe(null), held(pack)));
		expect(round).toEqual([BOW, 'rime-staff', 'iron-sword']);
		const few = having('ash-staff');
		expect([few.change(), few.staff, few.sword, few.bow]).toEqual([null, 'ash-staff', 'ash-staff', false]);
		expect([few.change(), few.staff, held(few)]).toEqual([null, null, 'iron-sword']);
	});

	it('gives mana while it is held, and strikes more weakly and slowly than a sword', () => {
		const pack = having('wardens-staff');
		expect(pack.total('mana')).toBe(0);
		pack.change();
		expect(pack.total('mana')).toBe(itemdb['wardens-staff'].equipment.bonuses.mana);
		expect(pack.edge).toBeLessThan(1);
		BLOWS.forEach((b, i) => {
			expect(b.length).toBeGreaterThan(STRIKES[i].length * 1.3);
			expect(b.keys[0].t).toBeCloseTo(b.wind!);
		});
	});

	it('breaks as a bow does, and the sword comes to hand', () => {
		const pack = having('ash-staff');
		pack.change();
		expect(pack.tire(SWORD, 1e4)).toBe('ash-staff');
		expect(held(pack)).toBe('iron-sword');
	});

	it('is not let go of for being hot, nor given to an ally to hold', () => {
		const pack = having('ember-staff');
		pack.change();
		expect(pack.disarm()).toBe(null);
		for (const ref of [...STAVES, BOW]) expect(goes(ref, 'main_hand')).toBe(false);
		expect(goes('iron-sword', 'main_hand')).toBe(true);
	});

	it('is found in chests, the best only in those that are hidden, and nothing before it changes for that', () => {
		const chests = Array.from({ length: 200 }, (_, s) => new Warren(s)).flatMap((w) => w.block(0, 0).props).filter((p) => p.kind === 'chest');
		const all = chests.map((p) => ({ p, what: haul(p).map((s) => s.ref) }));
		const staffs = all.filter(({ what }) => what.some((r) => STAVES.includes(r as never)));
		expect(staffs.length).toBeGreaterThan(3);
		expect(staffs.length).toBeLessThan(chests.length / 3);
		for (const { p, what } of staffs) {
			expect(STAVES).toContain(what.filter((r) => !['neck', 'ring'].includes(slot(r)!)).at(-1));
			if (!p.rich) expect(what).not.toContain('wardens-staff');
		}
		expect(all.some(({ what }) => what.includes(ARROW))).toBe(true);
	});

	it('has its crystal within its head, and none of it is wider than the hand where that holds it', () => {
		for (const ref of STAVES) {
			const at = haft(ref).getAttribute('position');
			const all = Array.from({ length: at.count }, (_, i) => [at.getX(i), at.getY(i), at.getZ(i)]);
			expect(Math.max(...all.map(([, y]) => y)), ref).toBeGreaterThan(heart(ref).y - (ref === WAND ? 0.06 : 0));
			for (const [x, y, z] of all) if (Math.abs(y) < 0.05) expect(Math.hypot(x, z), ref).toBeLessThan(0.027);
		}
	});
});
