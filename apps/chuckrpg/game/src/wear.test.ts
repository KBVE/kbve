import { describe, expect, it } from 'vitest';
import { COSTS } from './guard';
import { isKite } from './kite';
import { Drops } from './loot';
import { BOW, OFF, PHOTO, Pack, SWORD, kind, slot, type Ref } from './pack';
import { itemdb } from './rows';
import { SHIELDS } from './shield';
import { Warren } from './warren';
import { PICKS } from './vein';
import { USES, WARDED, keen, life, whole } from './wear';

const LASTS = ['torch', 'neck', 'ring'];
const GEAR = (Object.keys(itemdb) as Ref[]).filter((ref) => slot(ref) && !LASTS.includes(slot(ref)!) && !isKite(ref));
const worn = (ref: Ref) => {
	const pack = new Pack();
	pack.add(ref);
	pack.wear(pack.grid.placed[0]);
	return pack;
};

const TOOLS: Ref[] = ['felling-axe', 'hoe', 'fishing-rod'];

describe('wear', () => {
	it('is for all that is worn or wielded but jewellery, kites and torches, and for nothing else', () => {
		for (const ref of Object.keys(itemdb) as Ref[]) expect([ref, life(ref) > 0]).toEqual([ref, GEAR.includes(ref) || ref in PICKS || TOOLS.includes(ref)]);
		for (const ref of GEAR) expect(kind(ref).max_stack ?? 1).toBe(1);
	});

	it('breaks what is worn once it has taken all it can, and tells of it before', () => {
		for (const ref of GEAR) {
			if (slot(ref) === SWORD && ref !== BOW) continue;
			const pack = worn(ref);
			pack.news.length = 0;
			let uses = 0;
			while (!pack.tire(slot(ref)!, 2)) uses++;
			expect(uses).toBe(Math.ceil(life(ref) / 2) - 1);
			expect(pack.worn.by_slot[slot(ref)!]?.item_ref).not.toBe(ref);
			expect(pack.news).toEqual([`Your ${kind(ref).name} will not last much longer`, expect.stringMatching(/ breaks?$/)]);
		}
	});

	it('lets a shield stop dozens of blows, and the heavier ones more', () => {
		const blows = Object.fromEntries(Object.keys(SHIELDS).map((ref) => [ref, life(ref) / Math.ceil(COSTS.sword * WARDED)]));
		expect(Math.min(...Object.values(blows))).toBeGreaterThan(30);
		expect(blows['kite-shield']).toBeGreaterThan(blows.buckler * 2);
	});

	it('blunts a sword, which never breaks', () => {
		const pack = new Pack();
		const sharp = pack.edge;
		for (let i = 0; i < life('iron-sword') / 4; i++) pack.tire(SWORD, USES.flesh);
		expect(pack.edge).toBe(sharp);
		for (let i = 0; i < 2000; i++) expect(pack.tire(SWORD, USES.flesh)).toBeNull();
		expect([pack.sword, whole(pack.worn.by_slot[SWORD]), pack.edge]).toEqual(['iron-sword', 0, sharp * keen(0)]);
		expect(keen(0)).toBeGreaterThan(0.5);
	});

	it('has the sword out again when the bow breaks', () => {
		const pack = new Pack();
		pack.add(BOW);
		pack.change();
		expect(pack.bow).toBe(true);
		expect(pack.tire(SWORD, 1e4)).toBe(BOW);
		expect([pack.bow, pack.sword]).toEqual([false, 'iron-sword']);
	});

	it('stays with a thing taken off, put away, thrown down, picked up and saved', () => {
		const pack = worn('round-shield');
		pack.tire(OFF, 40);
		const wear = () => pack.grid.placed.find(({ item }) => item.item_ref === 'round-shield')?.item.wear;
		pack.bare(OFF);
		expect(wear()).toBe(40);
		const { x, y } = pack.grid.placed.find(({ item }) => item.item_ref === 'round-shield')!;
		pack.click(x + 0.5, y + 0.5);
		pack.throw();
		expect(wear()).toBeUndefined();
		const drops = new Drops(new Warren(1).footing);
		drops.spill({ x: 5, z: 5 }, 1, pack.thrown);
		drops.update(0, { x: 99, y: 0, z: 99 });
		const [{ ref, print, wear: had }] = drops.items;
		pack.add(ref, 1, print, had);
		expect(wear()).toBe(40);
		expect(new Pack(JSON.parse(JSON.stringify(pack.kept))).grid.placed.some(({ item }) => item.wear === 40)).toBe(true);
	});

	it('leaves a photograph as it was', () => {
		const pack = new Pack();
		pack.add(PHOTO, 1, 3);
		expect(whole(pack.grid.placed[0].item)).toBe(1);
	});
});
