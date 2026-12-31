import { describe, expect, it } from 'vitest';
import { held } from './ally';
import { Pack } from './pack';
import { HEALTH, again, kept, renew, saddled, wound } from './horse';
import { DEED, owns, saddlebag, stock, wanting } from './saddle';

describe('a saddlebag', () => {
	it('comes with the horse its deed, once', () => {
		const you = new Pack();
		stock(you.kept, 0);
		stock(you.kept, 0);
		expect(held(saddlebag(you.kept, 0))).toEqual([{ ref: DEED, count: 1 }]);
		expect(held(saddlebag(you.kept, 1))).toEqual([]);
	});

	it('is kept with the things of the player', () => {
		const you = new Pack();
		stock(you.kept, 2);
		const again = new Pack(structuredClone(you.kept));
		expect([owns(again.kept, 2), owns(again.kept, 0)]).toEqual([true, false]);
	});

	it('gives up the horse with its deed', () => {
		const you = new Pack();
		stock(you.kept, 0);
		stock(you.kept, 1);
		const bag = saddlebag(you.kept, 0);
		bag.give(bag.grid.placed[0], saddlebag(you.kept, 1));
		expect(owns(you.kept, 0)).toBe(true);
		const other = saddlebag(you.kept, 1);
		other.grid.placed.splice(other.grid.placed.findIndex(({ item }) => item.item_ref === DEED && (item as { print?: number }).print === 0), 1);
		expect([owns(you.kept, 0), owns(you.kept, 1)]).toEqual([false, true]);
	});
});

describe('another horse', () => {
	const party = () => [0, 1, 2].map((own) => saddled(Math.random, own));
	const deeds = (...of: number[]) => {
		const you = new Pack();
		for (const own of of) stock(you.kept, own);
		return you.kept;
	};
	const [rail] = party();

	it('is not to be had while those with deeds live and are not lost', () => {
		expect(wanting(deeds(0, 1, 2), party(), { x: rail.x + 560, z: rail.z })).toBeNull();
	});

	it('is to be had for a dead one, only by the deed', () => {
		const herd = party();
		wound(herd[1], HEALTH, { x: 0, z: 1 });
		expect(wanting(deeds(0, 1, 2), herd, rail)).toBe(herd[1]);
		expect(wanting(deeds(0, 2), herd, rail)).toBeNull();
	});

	it('is to be had for one left far from its rail, and a dead one comes first', () => {
		const herd = party();
		const left = { x: rail.x + 90, z: rail.z };
		Object.assign(herd[0], { ...left, post: left });
		expect(wanting(deeds(0, 1), herd, rail)).toBeNull();
		expect(wanting(deeds(0, 1), herd, { x: rail.x - 200, z: rail.z })).toBe(herd[0]);
		wound(herd[1], HEALTH, { x: 0, z: 1 });
		expect(wanting(deeds(0, 1), herd, { x: rail.x - 200, z: rail.z })).toBe(herd[1]);
	});

	it('is whole and content, with the marks on the deed, and is kept in a save', () => {
		const [horse] = party();
		const coat = horse.coat;
		wound(horse, HEALTH, { x: 0, z: 1 });
		renew(horse, { x: 5, z: 6 });
		expect(horse).toMatchObject({ health: HEALTH, sent: { x: 5, z: 6 }, own: 0, coat });
		expect(horse.down).toBeUndefined();
		expect(wanting(deeds(0), [horse], rail)).toBeNull();
		expect(again(Math.random, kept(horse)).down).toBeUndefined();
	});
});
