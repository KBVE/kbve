import { readFileSync } from 'node:fs';
import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Bulk, Hide } from '../game';
import { fly, hatch, type Flight } from '../insect';
import { HAMLET, floor, founded, indoors, type Stand } from '../valley';
import { aside, housed, keep } from './insects';

const HORSE = 900001;
Bulk[HORSE] = { at: new Vector3(0, 0, 0), r: 0.4, weight: 6, long: 0.7, yaw: 0 };
Hide[HORSE] = { bones: [], low: 0.55, high: 2.1, dead: () => false, hurt: () => {} };

describe('bees and beasts', () => {
	it('keeps a bee out of a horse body', () => {
		const at = aside(new Vector3(0.1, 1.2, 0.2), [HORSE]);
		expect(Math.hypot(at.x, at.z - 0.2)).toBeGreaterThanOrEqual(0.47);
	});
	it('keeps a bee out of its head, ahead of the body', () => {
		const at = aside(new Vector3(0.05, 1.9, 1.2), [HORSE]);
		expect(Math.abs(at.x)).toBeGreaterThanOrEqual(0.47);
	});
	it('lets one pass under its belly or well clear', () => {
		expect(aside(new Vector3(0.1, 0.3, 0), [HORSE]).x).toBe(0.1);
		expect(aside(new Vector3(2, 1.5, 0), [HORSE]).x).toBe(2);
		expect(aside(new Vector3(0, 1.8, 2.2), [HORSE]).x).toBe(0);
	});
});

describe('bees and houses', () => {
	const dice = (s: number) => () => (s = (s * 16807) % 2147483647) / 2147483647;
	const about = (i: number, does: (f: Flight, random: () => number) => void) => {
		const { block } = HAMLET[i];
		const random = dice(7 + i);
		for (let n = 0; n < 12; n++) {
			const a = random() * Math.PI * 2;
			const r = Math.hypot(block.w, block.d) / 2 + random() * 3;
			const f = hatch(block.x + Math.cos(a) * r, block.z + Math.sin(a) * r, () => floor(i), random);
			keep(f);
			if (!housed(f.x, f.z)) does(f, random);
		}
	};
	const flies = (i: number) => {
		let [least, frames] = [Infinity, 0];
		about(i, (f, random) => {
			for (let t = 0; t < 60; t += 1 / 30, frames++) {
				// Home is in the middle of the house, so that it means to go in.
				f.home = { x: HAMLET[i].block.x, z: HAMLET[i].block.z };
				fly(f, 1 / 30, () => floor(i), random, null, keep);
				if (housed(f.x, f.z)) throw new Error(`within house ${i} at ${f.x}, ${f.z}`);
				least = Math.min(least, Math.hypot(f.x - f.home.x, f.z - f.home.z));
			}
		});
		expect(frames).toBeGreaterThan(3000);
		return least;
	};
	const [small, medium] = [HAMLET.findIndex((s) => s.house === 'viking_small_house_a'), HAMLET.findIndex((s) => s.house === 'viking_medium_house_a')];

	it('keeps them out of all a house covers before its plan has come', () => {
		expect(indoors(small, HAMLET[small].block.x, HAMLET[small].block.z)).toBeNull();
		flies(small);
	});
	it('keeps them out of a house, however they mean to go in', () => {
		for (const i of [small, medium]) {
			founded(i, JSON.parse(readFileSync(new URL(`../stands/${HAMLET[i].house}.json`, import.meta.url), 'utf8')) as Stand);
			expect(housed(HAMLET[i].block.x, HAMLET[i].block.z)).toBe(true);
			flies(i);
		}
	});
});
