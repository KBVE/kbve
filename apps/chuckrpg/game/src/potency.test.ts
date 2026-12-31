import { expect, it } from 'vitest';
import { Pack, type Ref } from './pack';
import { charms, potency, stronger } from './potency';
import { spelldb } from './rows';
import { SPELLS } from './sorcery';

it('is more for each thing worn that is of its school, on top of a staff, and for no other school', () => {
	const worn = ['bone-ring', 'bone-ring', 'knucklebone-necklace'];
	for (const s of SPELLS) {
		expect(potency(null, s, worn)).toBeCloseTo(spelldb[s].school === 'shadow' ? 1.5 : 1);
		expect(potency('ash-staff', s, worn)).toBeCloseTo(potency('ash-staff', s) + potency(null, s, worn) - 1);
	}
	expect([potency(null, 'frost-nova', ['sapphire-ring']), potency(null, 'lightning-bolt', ['amber-pendant'])]).toEqual([1.1, 1.1]);
});

it('tells what is won and lost for spells by wearing one thing and not another', () => {
	expect(stronger('sapphire-ring', 'bone-ring')).toEqual([['ice', 10], ['shadow', -15]]);
	expect(stronger('ember-staff', 'ash-staff')).toEqual([[null, 5], ['fire', 35]]);
	expect(stronger('bone-ring', 'bone-ring')).toEqual([]);
});

it('counts what is on both hands and round the neck, and not what is carried', () => {
	const p = new Pack({ grids: { pack: { width: 10, height: 6, placed: [] } }, worn: { by_slot: {} } });
	for (const ref of ['bone-ring', 'bone-ring', 'knucklebone-necklace', 'amber-pendant'] as Ref[]) p.add(ref);
	expect(charms(p)).toEqual([]);
	for (const ref of ['bone-ring', 'bone-ring', 'knucklebone-necklace']) p.wear(p.grid.placed.find((l) => l.item.item_ref === ref)!);
	expect(charms(p).sort()).toEqual(['bone-ring', 'bone-ring', 'knucklebone-necklace']);
});
