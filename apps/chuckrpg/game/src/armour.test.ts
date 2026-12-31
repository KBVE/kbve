import { readFileSync } from 'node:fs';
import { NodeIO } from '@gltf-transform/core';
import { ALL_EXTENSIONS } from '@gltf-transform/extensions';
import { describe, expect, it } from 'vitest';
import { STARTER, belongings, kit, outfit } from './belongings';
import { Pack, slot, type Ref } from './pack';
import { itemdb } from './rows';
import { ARRAYED, arrayed, bag, held, sworded } from './ally';

/** The names of the nodes in the worn things' glb: each item, by the part of the body it is drawn over. */
function drawn(): string[] {
	const glb = readFileSync(new URL('../public/models/armour.glb', import.meta.url));
	const json = JSON.parse(glb.subarray(20, 20 + glb.readUInt32LE(12)).toString()) as { nodes: { name?: string; skin?: number; extras?: { hides?: string } }[] };
	return json.nodes.filter((n) => n.skin !== undefined).map((n) => n.name!);
}

describe('what is worn', () => {
	const names = drawn();
	const refs = [...new Set(names.map((n) => n.split('@')[0]))];

	it('is drawn only for items there are, and in a place they are worn on the body', () => {
		expect(refs.length).toBeGreaterThan(30);
		for (const ref of refs) expect([ref, ['head', 'chest', 'legs', 'hands', 'feet', 'back', 'pack'].includes(slot(ref) ?? '')]).toEqual([ref, ref in itemdb]);
	});

	it('is drawn whole on everyone, and its view from the hands or looking down is a part of that', () => {
		for (const ref of refs) expect(names, ref).toContain(`${ref}@body`);
		for (const name of names) expect(['body', 'arms', 'legs']).toContain(name.split('@')[1]);
	});

	it('has a bandit dressed in what they would leave behind', () => {
		let shown = 0;
		for (let i = 0; i < 40; i++) {
			const carries = belongings('bandit', `bandit ${i}`);
			const on = outfit(carries);
			for (const ref of on) expect(carries.count(ref as Ref), ref).toBeGreaterThan(0);
			shown += on.filter((ref) => refs.includes(ref)).length;
		}
		expect(shown).toBeGreaterThan(40);
	});
});

describe('a coat or a dress', async () => {
	const doc = await new NodeIO().registerExtensions(ALL_EXTENSIONS).read(new URL('../public/models/armour.glb', import.meta.url).pathname);
	const nodes = new Map(doc.getRoot().listNodes().map((n) => [n.getName(), n]));
	const coats = [...nodes.keys()].filter((n) => /^(\w+-(jacket|dress)|leather-vest)@body$/.test(n));
	const bones = doc.getRoot().listSkins()[0].listJoints().map((j) => j.getName());

	it('has sleeves that go with the arms, all of them', () => {
		for (const name of coats)
			for (const p of nodes.get(name)!.getMesh()!.listPrimitives()) {
				const [at, joints, weights] = ['POSITION', 'JOINTS_0', 'WEIGHTS_0'].map((a) => p.getAttribute(a)!);
				for (let i = 0; i < at.getCount(); i++) {
					const [x, y] = at.getElement(i, [0, 0, 0]);
					// Out past the shoulders and over the hips there is nothing but sleeve.
					if (Math.abs(x) < 0.35 || y < 0.35) continue;
					const w = weights.getElement(i, [0, 0, 0, 0]);
					const arm = joints.getElement(i, [0, 0, 0, 0]).reduce((sum, b, k) => sum + (/^(clavicle|upperarm|lowerarm|hand|thumb|index|middle|ring|pinky)/.test(bones[b]) ? w[k] : 0), 0);
					expect(arm, `${name} ${i}`).toBeGreaterThan(0.5);
				}
			}
	});

	it('has every pair of trousers drawn in under it, a byte to a corner', () => {
		const trousers = [...nodes].filter(([n]) => /(trousers|leggings)@(body|legs)$/.test(n));
		expect([coats.length, trousers.length]).toEqual([9, 10]);
		for (const [name, node] of trousers) {
			const { tucks } = node.getExtras() as { tucks: Record<string, string[]> };
			for (const coat of coats)
				node.getMesh()!.listPrimitives().forEach((p, j) => {
					const bytes = Buffer.from(tucks[coat.split('@')[0]][j], 'base64');
					expect(bytes.length, `${name} ${coat}`).toBe(p.getAttribute('POSITION')!.getCount());
					expect(Math.max(...bytes)).toBeGreaterThan(5);
				});
		}
	});
});

describe('the starting armour', () => {
	it('is worn from the first step, all of it drawn on the body, and armours the player', () => {
		const pack = new Pack();
		expect(kit(pack)).toBe(true);
		const worn = Object.values(pack.worn.by_slot).map((i) => i.item_ref);
		expect(worn).toEqual(expect.arrayContaining(STARTER));
		const names = drawn();
		for (const ref of STARTER) expect(names, ref).toContain(`${ref}@body`);
		expect(names).toContain('vanguard-gauntlets@arms');
		expect(names).toContain('vanguard-greaves@legs');
		expect(pack.total('armor')).toBeGreaterThanOrEqual(15);
		expect(pack.grid.placed).toEqual([]);
	});

	it('is given once: not again to whoever still has any of it, and not over what they wear', () => {
		const pack = new Pack();
		kit(pack);
		expect(kit(pack)).toBe(false);
		const kept = new Pack();
		kept.add('chain-mail');
		kept.wear(kept.grid.placed[0]);
		expect(kit(kept)).toBe(true);
		expect(kept.worn.by_slot.chest.item_ref).toBe('chain-mail');
		const had = new Pack();
		had.add('vanguard-helm');
		expect(kit(had)).toBe(false);
		expect(had.worn.by_slot.head).toBeUndefined();
	});
});

describe('what allies have on', () => {
	const ids = ['ally 0', 'ally 1', 'thrall'];

	it('is a whole set each, all of it drawn, kept with the save and given only once', () => {
		const kept = new Pack().kept;
		const names = drawn();
		const sets = ids.map((id) => outfit(...arrayed(kept, id)));
		for (const set of sets) {
			expect(ARRAYED.map((a) => [...a].sort())).toContainEqual([...set].sort());
			for (const ref of set) expect(names, ref).toContain(`${ref}@body`);
		}
		expect(sets[0]).not.toEqual(sets[1]);
		const again = JSON.parse(JSON.stringify(kept));
		expect(outfit(...arrayed(again, 'ally 0'))).toEqual(sets[0]);
		expect(bag(kept, 'ally 0').grid.placed).toEqual([]);
	});

	it('is only what is in its places, not what is in the bag', () => {
		const kept = new Pack().kept;
		bag(kept, 'ally 0').add('red-jacket');
		expect(outfit(...arrayed(kept, 'ally 0'))).not.toContain('red-jacket');
	});

	it('goes on from a save that had it in one grid, with what the bag held worn over it', () => {
		const kept = new Pack().kept;
		const old = new Pack({ grids: { pack: { width: 8, height: 8, placed: [] } }, worn: { by_slot: {} } });
		for (const ref of ['chain-coif', 'chain-mail'] as const) old.add(ref);
		kept.grids['ally 0 worn'] = old.grid;
		bag(kept, 'ally 0').add('red-jacket');
		expect(outfit(...arrayed(kept, 'ally 0'))).toEqual(['chain-coif', 'red-jacket']);
		expect(held(bag(kept, 'ally 0'))).toEqual([{ ref: 'chain-mail', count: 1 }]);
		expect([sworded(kept, 'ally 0'), kept.grids['ally 0 worn']]).toEqual(['iron-sword', undefined]);
	});
});
