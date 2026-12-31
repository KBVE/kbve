import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { CELL } from './dungeon';
import { LIGHT, Pack, TORCH } from './pack';
import { PLATE, seats, type Stones } from './room';
import { ahead } from './shadow';
import { Warren } from './warren';

const TILE = 256;
/** Stones half a metre wide and high with joints between them, all as deep as a joint goes but for one flat face each. */
const height = Uint8Array.from({ length: TILE * 6 * TILE }, (_, i) => {
	const [x, y] = [i % (TILE * 6), Math.floor(i / (TILE * 6))];
	return x % 32 < 5 || y % 32 < 5 ? 0 : 255;
});
const tall = CELL * 2;
const seat = seats({ height } as unknown as Stones, tall);

describe('torches', () => {
	it('are screwed to one stone and not across a joint', () => {
		const texel = tall / TILE;
		for (let along = 0.4; along < 2; along += 0.13) {
			const at = seat(along, 1.9, 0.3, 2.1);
			expect(Math.abs(at.along - along)).toBeLessThan(0.34);
			expect(Math.abs(at.y - 1.9)).toBeLessThan(0.18);
			for (const [a, b] of [[-1, -1], [1, -1], [-1, 1], [1, 1]]) {
				const x = Math.round((at.along + (a * PLATE.w) / 2) / texel);
				const y = Math.round((tall - (at.y - PLATE.low + (b * PLATE.h) / 2)) / texel);
				expect(height[y * TILE * 6 + x]).toBe(255);
			}
		}
	});

	it('hang where they did once they are taken and put up again, and leave their wall dark between', () => {
		let tried = 0;
		for (let seed = 0; seed < 6; seed++) {
			const w = new Warren(seed, seat);
			const t = w.torches(w.start).filter((o) => !o.altar && !o.hangs && !w.stair(Math.floor(o.x / CELL), Math.floor(o.z / CELL))).sort((a, b) => Math.hypot(a.x - w.start.x, a.z - w.start.z) - Math.hypot(b.x - w.start.x, b.z - w.start.z))[0];
			if (!t) continue;
			const [eye, out] = [new Vector3(t.x, 1.6, t.z), ahead(t)];
			eye.addScaledVector(out, 1);
			const to = new Vector3(t.x, 1.7, t.z).addScaledVector(out, -0.5);
			expect(w.bare(eye, to)).toBeNull();
			w.pull(t);
			expect(w.torches(w.start)).not.toContain(t);
			const at = w.bare(eye, to)!;
			expect(Math.hypot(at.x - t.x, at.z - t.z)).toBeLessThan(0.4);
			expect(ahead(at).dot(out)).toBe(1);
			w.hang(at);
			const put = w.torches(w.start).find((o) => o.id === w.hung[0].id)!;
			expect(put).toMatchObject(at);
			w.pull(put);
			expect(w.hung).toHaveLength(0);
			tried++;
		}
		expect(tried).toBeGreaterThan(3);
	});

	it('are carried one in hand and the rest in the pack', () => {
		const pack = new Pack();
		expect(pack.douse()).toBe('You have no torch');
		expect([pack.light(), pack.torch, pack.count(TORCH)]).toEqual([true, true, 0]);
		expect([pack.light(), pack.count(TORCH)]).toEqual([true, 1]);
		expect([pack.douse(), pack.torch, pack.count(TORCH)]).toEqual([null, false, 2]);
		expect([pack.douse(), pack.torch, pack.count(TORCH)]).toEqual([null, true, 1]);
		expect(pack.worn.by_slot[LIGHT]).toMatchObject({ item_ref: TORCH, count: 1 });
	});

	it('say where a second one went, and come to hand one after another as they are let go', () => {
		const pack = new Pack();
		for (let i = 0; i < 3; i++) expect(pack.light()).toBe(true);
		expect(pack.news).toEqual(['Torch put in the pack: 1 spare', 'Torch put in the pack: 2 spare']);
		for (const left of [1, 0]) {
			pack.spend();
			expect([pack.torch, pack.count(TORCH)]).toEqual([true, left]);
		}
		pack.spend();
		expect([pack.torch, pack.count(TORCH)]).toEqual([false, 0]);
	});
});
