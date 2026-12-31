import { describe, expect, it } from 'vitest';
import { laid, pages } from './bookpage';
import { Boons } from './boons';
import { sheet } from './character';
import { Guard, WARDS } from './guard';
import { Life } from './health';
import { dress } from './menu';
import { Pack } from './pack';
import { Rage } from './rage';
import { npcdb } from './rows';
import { SHIELDS } from './shield';
import { Store } from './store';

const OWN = npcdb.wayfarer.stats;
const player = (on: Record<string, string> = {}) => {
	const worn = { by_slot: Object.fromEntries(Object.entries(on).map(([slot, item_ref]) => [slot, { item_ref, count: 1, wear: 0, tier: 0 }])) };
	const game = {
		pack: new Pack({ grids: { pack: { width: 10, height: 6, placed: [] } }, worn }),
		life: new Life(), mana: new Store(OWN.max_mp, OWN.mp_regen, 0), energy: new Store(OWN.max_ep, OWN.ep_regen, 1),
		boons: new Boons(), guard: new Guard(), rage: new Rage(), skills: { xp: {}, level: () => 0 }, menu: null, stage: { canvas: { width: 640, height: 360 } },
	};
	dress(game as unknown as Parameters<typeof dress>[0]);
	return game as unknown as Parameters<typeof sheet>[0];
};
const said = (of: ReturnType<typeof sheet>) => Object.fromEntries([...of.pools, ...of.groups.flatMap((g) => g.stats)].map((s) => [s.name, s.much]));

describe('the character sheet', () => {
	it('begins from the row of the wayfarer', () => {
		expect(said(sheet(player()))).toMatchObject({ Health: `${OWN.max_hp} / ${OWN.max_hp}`, Mana: `${OWN.max_mp} / ${OWN.max_mp}`, Energy: `${OWN.max_ep} / ${OWN.max_ep}`, Rage: '0%', Armor: '1', Attack: '3', Strength: '5', Agility: '5', Intelligence: '5', 'Running pace': '4.1 m/s', 'Harm kept off': '9%', 'Spell power': '100%' });
	});

	it('tells of the shield that is worn, as its row has it', () => {
		const of = said(sheet(player({ main_hand: 'iron-sword', off_hand: 'kite-shield' })));
		expect(of).toMatchObject({ Holds: '140 / 140', 'Covers to each side': '87°', 'Pace behind it': '60%', 'Strength of a blow': '100%', Armor: '4', 'Harm kept off': '29%' });
		for (const ref of Object.keys(SHIELDS) as (keyof typeof SHIELDS)[]) for (const n of Object.values(WARDS[ref])) expect(Number.isFinite(n), ref).toBe(true);
	});

	it('adds the energy that clothes give to what there is of it', () => {
		const { energy } = player({ feet: 'leather-boots' });
		const more = energy.most - OWN.max_ep;
		expect(more).toBe(new Pack({ grids: { pack: { width: 1, height: 1, placed: [] } }, worn: { by_slot: { feet: { item_ref: 'leather-boots', count: 1, wear: 0, tier: 0 } } } }).total('energy'));
	});

	it('fits on its page with all there can be on it', () => {
		const of = sheet(player({ main_hand: 'iron-sword', off_hand: 'kite-shield', neck: 'knucklebone-necklace' }));
		const spells = of.groups.at(-1)!.stats;
		while (spells.length < 5) spells.push(spells[0]);
		for (const [w, h] of [[640, 360], [480, 360], [960, 540]]) {
			const p = pages(w, h, 15, 'fire');
			const { rects, heads } = laid(of, p);
			for (const r of [...rects, ...heads]) expect(r.y + r.h <= p.reads.sheet - 9 && r.x + r.w <= p.x + p.w).toBe(true);
			const all = [...rects, ...heads];
			all.forEach((a, i) => all.slice(0, i).forEach((b) => expect(a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h).toBe(false)));
		}
	});
});
