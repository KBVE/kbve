import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { GARDEN } from './farming';
import { Gone, PATCHES, PICKED, Pinch, REGROWS, aimed, band, forage, type Pick } from './foraging';
import { itemdb } from './rows';
import { actions } from './skill';
import { standing, trodden } from './valley';
import { WILDS } from './wild';

const DT = 1 / 60;
const all = actions('foraging').map((a) => a.ref as Pick);
/** Holds for so long and lets go. */
const pinch = (ref: Pick, seconds: number, level = 0) => {
	const p = new Pinch(forage(ref), level);
	for (let t = 0; t < seconds; t += DT) {
		const end = p.step(DT, true, true);
		if (end) return end;
	}
	return p.step(DT, false, true);
};

describe('where things grow', () => {
	it('has every plant of the rows somewhere, and all that it gives in the game', () => {
		const planted = new Set(PATCHES.flatMap((p) => p.plants.flatMap(([kind]) => WILDS[kind]().holds.map((h) => h.act))));
		// These are among what the valley grows of its own, or lie under it.
		for (const ref of all) if (!['gather-poppy', 'gather-daisy', 'gather-wildflower', 'gather-strawberry', 'root-out-truffles'].includes(ref)) expect(planted.has(ref), ref).toBe(true);
		for (const ref of PICKED) expect(ref in itemdb, ref).toBe(true);
	});
	it('is off the road, out of the walls and trunks, and off the plot', () => {
		for (const p of PATCHES)
			for (const [kind, x, z] of p.plants) {
				const at = { x: p.x + x, z: p.z + z };
				const name = `${kind} ${at.x.toFixed(1)},${at.z.toFixed(1)}`;
				expect(trodden(at.x, at.z), name).toBeGreaterThan(0.8);
				for (const s of standing(at)) expect(Math.hypot(s.a.x - at.x, s.a.z - at.z), name).toBeGreaterThan(s.r + 0.02);
				expect(Math.abs(at.x - GARDEN.x) > 2.3 || Math.abs(at.z - GARDEN.z) > 1.9, name).toBe(true);
			}
	});
	it('has no plant of many corners, and every hold on its plant', () => {
		for (const [name, make] of Object.entries(WILDS)) {
			const { body, holds } = make();
			expect(body.getAttribute('position').count / 3, name).toBeLessThan(1800);
			for (const { at, piece } of holds) {
				piece.computeBoundingBox();
				expect(piece.boundingBox!.distanceToPoint(at), name).toBeLessThan(0.03);
			}
		}
	});
});

describe('a pinch', () => {
	it('takes what is let go of in time, and springs back or crushes else, for every plant', () => {
		for (const ref of all) {
			const { low, high } = band(forage(ref), 0);
			const long = (2 * (forage(ref).duration_ms ?? 500)) / 1000;
			expect(high - low).toBeGreaterThan(0.12);
			expect([pinch(ref, (long * (low + high)) / 2), pinch(ref, long * low * 0.6), pinch(ref, long * 1.2)], ref).toEqual(['comes', 'slips', 'crushed']);
		}
	});
	it('slips when the look leaves the stem', () => {
		const p = new Pinch(forage('gather-rose'), 0);
		p.step(DT, true, true);
		expect(p.step(DT, true, false)).toBe('slips');
	});
	it('is easier to one who knows the plant', () => {
		const wide = (level: number) => band(forage('gather-daisy'), level).high - band(forage('gather-daisy'), level).low;
		expect(wide(30)).toBeGreaterThan(wide(0) * 1.4);
	});
});

describe('a look', () => {
	const places = [new Vector3(0, 0, -1), new Vector3(0.1, 0, -1)].map((at) => ({ at, r: 0.08 }));
	const eye = new Vector3();
	it('is at what it passes nearest to, and at nothing beside, behind or too far', () => {
		expect(aimed(eye, new Vector3(0, 0, -1), places)).toBe(0);
		expect(aimed(eye, new Vector3(0.08, 0, -1).normalize(), places)).toBe(1);
		expect(aimed(eye, new Vector3(0, 0.3, -1).normalize(), places)).toBeNull();
		expect(aimed(eye, new Vector3(0, 0, 1), places)).toBeNull();
		expect(aimed(eye, new Vector3(0, 0, -1), places, 0.5)).toBeNull();
	});
});

describe('what was picked', () => {
	it('is back in time, but not before the eyes of the player, and is kept as long as it is gone', () => {
		const gone = new Gone();
		gone.take('a');
		gone.take('b');
		expect(gone.grow(REGROWS / 2, 0, () => false)).toEqual([]);
		const again = new Gone(gone.kept);
		expect(again.has('a')).toBe(true);
		expect(again.grow(REGROWS, 0, (id) => id === 'b')).toEqual(['a']);
		expect(again.has('b')).toBe(true);
		expect(again.grow(1, 0, () => false)).toEqual(['b']);
	});
	it('has what others picked be gone too, but keeps none of it', () => {
		const gone = new Gone();
		gone.take('mine');
		expect([gone.told('theirs', 300, 50), gone.told('theirs', 299, 50), gone.told('mine', 100, 50), gone.told('old', 0, 50)]).toEqual([true, false, false, false]);
		expect(['mine', 'theirs', 'old'].map((id) => gone.has(id))).toEqual([true, true, false]);
		expect(Object.keys(gone.kept)).toEqual(['mine']);
		// With the map open no time goes by but the zone's.
		expect(gone.grow(0, 348, () => false)).toEqual(['mine']);
		expect(gone.grow(0, 350, () => true)).toEqual([]);
		expect(gone.grow(0, 350, () => false)).toEqual(['theirs']);
	});

	it('comes out of a spoiled save as nothing gone, or not for longer than anything is', () => {
		const gone = new Gone({ a: Number.NaN, b: -4, c: 1e9 });
		expect(gone.all).toEqual(['c']);
		expect(gone.kept.c).toBe(REGROWS);
	});
});
