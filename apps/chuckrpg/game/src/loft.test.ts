import { BufferAttribute, BufferGeometry } from 'three';
import { describe, expect, it } from 'vitest';
import { faced, lifts, lofted, packed, passes, settled, unpacked, type Corners } from './loft';

/** A sheet of cloth facing +z, `n` corners a side `step` apart, on bone 0. */
function sheet(n = 9, step = 0.02): Corners {
	const position: number[] = [];
	const index: number[] = [];
	for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) position.push((x - (n - 1) / 2) * step, (y - (n - 1) / 2) * step, 0);
	for (let y = 0; y < n - 1; y++) for (let x = 0; x < n - 1; x++) index.push(y * n + x, y * n + x + 1, (y + 1) * n + x, y * n + x + 1, (y + 1) * n + x + 1, (y + 1) * n + x);
	return { position, normal: position.map((_, i) => (i % 3 === 2 ? 1 : 0)), joints: new Array(n * n * 4).fill(0), weights: Array.from({ length: n * n * 4 }, (_, i) => (i % 4 ? 0 : 1)), index };
}

/** Corners of something worn, each on `bone`. */
const worn = (points: [number, number, number][], bone = 1): Corners => ({ position: points.flat(), joints: points.flatMap(() => [bone, 0, 0, 0]), weights: points.flatMap(() => [1, 0, 0, 0]) });

const MIDDLE = 40;

describe('a cloak over armour', () => {
	it('is lifted clear of what stands out through it, and smoothly about it', () => {
		const need = lifts(sheet(), [worn([[0, 0, 0.03]])], () => false);
		expect(need[MIDDLE]).toBeGreaterThan(0.03);
		expect(need[MIDDLE]).toBeLessThan(0.045);
		expect(need[MIDDLE + 1]).toBeGreaterThan(0.03);
		expect(need[0]).toBeLessThan(need[MIDDLE]);
	});

	it('is left as it is over what lies under it, far to its side, or on a bone it is not lifted over', () => {
		for (const [points, skips] of [
			[[[0, 0, -0.05]], () => false],
			[[[0.5, 0.5, 0.03]], () => false],
			[[[0, 0, 0.03]], (bone: number) => bone === 1],
		] as const) expect(lifts(sheet(), [worn(points as unknown as [number, number, number][])], skips)[MIDDLE]).toBe(0);
	});

	it('goes over a helm only where it is a hood up over the head', () => {
		expect([passes('head', 'spine_05'), passes('head', 'head'), passes('clavicle_l', 'spine_05'), passes('lowerarm_l', 'spine_05')]).toEqual([true, false, false, true]);
	});

	it('keeps its lifts to two millimetres, and moves a copy of the cloth along its normals', () => {
		const need = lifts(sheet(), [worn([[0, 0, 0.03]])], () => false);
		const back = unpacked(packed(need));
		expect(Math.abs(back[MIDDLE] - need[MIDDLE])).toBeLessThan(0.002);
		expect(unpacked(packed(Float32Array.of(0.3)))[0]).toBeCloseTo(0.3, 2);
		const { position, normal, index } = sheet();
		const g = new BufferGeometry().setAttribute('position', new BufferAttribute(new Float32Array(position), 3)).setAttribute('normal', new BufferAttribute(new Float32Array(normal!), 3));
		g.setIndex(Array.from(index!));
		const out = lofted(g, back);
		expect(out.getAttribute('position').getZ(MIDDLE)).toBeCloseTo(back[MIDDLE], 5);
		expect(g.getAttribute('position').getZ(MIDDLE)).toBe(0);
	});

	it('hangs down the back it trails behind, no nearer than it hangs clear of it, and leaves what is in front', () => {
		const back: [number, number, number][] = [];
		for (let x = -0.12; x <= 0.12; x += 0.02) for (let y = 0; y <= 1; y += 0.02) back.push([x, y, -0.1]);
		const cloth = sheet(9, 0.02);
		const behind = { ...cloth, position: Array.from(cloth.position, (v, i) => (i % 3 === 1 ? v + 0.5 : i % 3 === 2 ? -0.4 : v)) };
		const at = settled(behind, worn(back), 1, () => false);
		for (let i = 2; i < at.length; i += 3) {
			expect(at[i]).toBeGreaterThan(-0.4);
			expect(at[i]).toBeLessThan(-0.11);
		}
		const front = { ...behind, position: behind.position.map((v, i) => (i % 3 === 2 ? 0.05 : v)) };
		expect(Array.from(settled(front, worn(back), 1, () => false))).toEqual(front.position.map(Math.fround));
		const normal = faced(cloth.position, cloth.index!);
		expect(Math.abs(normal[MIDDLE * 3 + 2])).toBeCloseTo(1);
	});
});
