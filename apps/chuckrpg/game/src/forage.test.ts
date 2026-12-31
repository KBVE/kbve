import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { KINDS, type Bed } from './flowers';
import { BARE, bare, finds, grows, sought, whole } from './forage';
import { stray } from './foraging';
import { GEAR } from './gear';
import { feeds, kind } from './pack';

const flat = (value: number[]) => ({ side: 4, data: Array.from({ length: 64 }, (_, i) => value[i % 4]) });
/** Deep in a wood. */
const wood: Bed = { murk: flat([102, 102, 102, 255]), meadow: flat([0, 0, 0, 230]), each: 0.42, fine: 128, edge: 125.6, near: { x: 0, z: 0 } };
const all = finds(wood, 0, 0, 40);
const level = () => 0;

describe('foraging', () => {
	it('finds berries of both kinds and mushrooms in a wood, each with a few to pick', () => {
		expect([...new Set(all.map((f) => f.item))].sort()).toEqual(['berry', 'mushroom', 'strawberry']);
		for (const f of all) expect(f.much).toBeGreaterThanOrEqual(2), expect(f.much).toBeLessThanOrEqual(4);
		expect(new Set(all.map((f) => f.spot)).size).toBe(all.length);
	});

	it('leaves no plant to be picked by its stem as well', () => {
		for (const f of all) expect(stray(f.kind), KINDS[f.kind].name).toBeNull();
	});

	it('gives what can be carried, seen in the hand and eaten', () => {
		for (const item of new Set(all.map((f) => f.item))) {
			expect(kind(item).name).toBeTruthy();
			expect(feeds(item), item).toBeGreaterThan(0);
			expect(GEAR[item]().getAttribute('position').count).toBeGreaterThan(0);
		}
	});

	it('picks the one looked at, of those in reach', () => {
		for (const f of all.slice(0, 40)) {
			const eye = new Vector3(f.x + 1, 1.7, f.z);
			const look = new Vector3(f.x, f.high / 2, f.z).sub(eye).normalize();
			expect(sought(all, eye, look, 2.3, level)?.spot).toBe(f.spot);
			expect(sought(all, eye, look.clone().negate(), 2.3, level)).toBeNull();
			expect(sought([f], eye.clone().setX(f.x + 4), look, 2.3, level)).toBeNull();
		}
	});

	it('leaves a bush standing without its fruit, and nothing of a mushroom', () => {
		for (const { name, fruit = [], index, at } of KINDS.filter((k) => k.dense)) {
			const ripe = new Set(fruit);
			const faces = Array.from({ length: index.length / 3 }, (_, i) => [0, 1, 2].filter((k) => ripe.has(index[i * 3 + k])).length);
			expect(faces.filter((n) => n === 1 || n === 2), name).toEqual([]);
			expect(faces.filter((n) => n === 3).length, name).toBeGreaterThan(100);
			expect(ripe.size, name).toBeLessThan(at.length / 3 / 2);
		}
		for (const f of all) expect(whole(f.kind)).toBe(f.item === 'mushroom');
	});

	it('bears again after its time, but not before the eyes of whoever is by', () => {
		const picked = new Map([['3,-4', BARE], ['9,9', BARE]]);
		expect(grows(picked, BARE - 1, () => false)).toBe(false);
		expect(grows(picked, 2, (i) => i === 3)).toBe(true);
		expect([...picked.keys()]).toEqual(['3,-4']);
		expect(grows(picked, 1, () => false)).toBe(true);
		expect(picked.size).toBe(0);
	});

	it('reads what was picked out of a save, and nothing that is not a spot or lasts too long', () => {
		expect([...bare({ '3,-4': 20, '1,1': 1e9, '2,2': -1, nonsense: 5 })]).toEqual([['3,-4', 20], ['1,1', BARE]]);
		expect(bare(undefined).size).toBe(0);
	});
});
