import { Vector3 } from 'three';
import { describe, expect, it, vi } from 'vitest';
import { LOCKS } from './lock';
import type { Prop } from './props';
import { TRAPS, Temper, chance } from './ward';
import { batter } from './wreck';

describe('the ward on a locked chest', () => {
	it('may answer the first blow, and is ever likelier to', () => {
		for (const lock of LOCKS) {
			const all = Array.from({ length: 12 }, (_, n) => chance(lock, n + 1));
			expect(all[0]).toBeGreaterThan(0);
			expect(all[0]).toBeLessThan(0.2);
			expect(all.every((c, i) => !i || c >= all[i - 1])).toBe(true);
			expect(all.at(-1)).toBeLessThan(1);
		}
		expect(new Temper('simple').struck(0, () => 0)).toBe('jolt');
	});
	it('calms down when it is let be, and once it has answered', () => {
		const roll = 0.2;
		const struck = (times: number[]) => {
			const t = new Temper('simple');
			return times.map((at) => t.struck(at, () => roll));
		};
		expect(struck([0, 1, 2])).toEqual([null, null, 'jolt']);
		expect(struck([0, 1, 40, 41])).toEqual([null, null, null, null]);
		expect(struck([0, 1, 2, 3, 4])).toEqual([null, null, 'jolt', null, null]);
	});
	it('has each of its answers now and then', () => {
		const seen = new Set(Array.from({ length: 20 }, (_, i) => {
			const rolls = [0, i / 20];
			return new Temper('sturdy').struck(0, () => rolls.shift()!);
		}));
		expect([...seen].sort()).toEqual(Object.keys(TRAPS).sort());
	});
	it('throws back every blow, so that nothing of the chest is hurt', () => {
		const [smash, dent, drop, rebuffs] = [vi.fn(), vi.fn(), vi.fn(), vi.fn()];
		const p: Prop = { id: '0,0,1', kind: 'chest', x: 1, z: 1 };
		const game = { warren: { smash, warded: () => true, rebuffs, upon: () => [] }, chambers: { dent, drop }, shards: { burst: vi.fn() }, wreck: {} } as unknown as Parameters<typeof batter>[0];
		batter(game, p, new Vector3(1, 0.4, 1), new Vector3(0, 0, -1));
		expect(rebuffs).toHaveBeenCalledOnce();
		expect([smash, dent, drop].every((f) => !f.mock.calls.length)).toBe(true);
	});
});
