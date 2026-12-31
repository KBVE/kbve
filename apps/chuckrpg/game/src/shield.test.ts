import { describe, expect, it } from 'vitest';
import { LIGHT, OFF, Pack, TORCH, size, slot, type Ref } from './pack';
import { SHIELDS, grip, made, shield, socket, type ShieldRef } from './shield';

const ALL = Object.keys(SHIELDS) as ShieldRef[];
const item = (ref: Ref) => ({ item_ref: ref, count: 1, wear: 0, tier: 0 });

describe('a shield', () => {
	it.each(ALL)('%s has boards right across it, both sides', (ref) => {
		const g = shield(ref);
		const [p, n, uv, index] = [g.getAttribute('position'), g.getAttribute('normal'), g.getAttribute('uv'), g.index!];
		expect(index.count / 3).toBeLessThan(900);
		expect([...p.array, ...n.array].every(Number.isFinite)).toBe(true);
		expect([...uv.array].every((v) => v >= 0 && v <= 1)).toBe(true);
		const area = (side: number) => {
			let sum = 0;
			for (let i = 0; i < index.count; i += 3) {
				const [a, b, c] = [0, 1, 2].map((k) => index.getX(i + k));
				if (n.getZ(a) * side < 0.8) continue;
				sum += Math.abs((p.getX(b) - p.getX(a)) * (p.getY(c) - p.getY(a)) - (p.getX(c) - p.getX(a)) * (p.getY(b) - p.getY(a))) / 2;
			}
			return sum;
		};
		const { outline } = made(ref);
		const whole = outline.reduce((s, [x, y], i) => s + x * outline[(i + 1) % outline.length][1] - outline[(i + 1) % outline.length][0] * y, 0) / 2;
		expect(whole).toBeGreaterThan(0);
		for (const side of [1, -1]) expect(area(side)).toBeGreaterThan(whole * 0.9);
	});

	it.each(ALL)('%s is held from behind, and its flame is clear of its edge and of the arm', (ref) => {
		const { outline, hand, strap = 0 } = made(ref);
		const flame = socket(ref);
		expect(grip(ref).z).toBeLessThan(-0.06);
		expect(flame.y).toBeGreaterThan(Math.max(...outline.map(([, y]) => y)) + 0.05);
		// The torch stands nearer the boards than the forearm lies, and past the strap.
		expect(flame.z).toBeGreaterThan(grip(ref).z + 0.02);
		expect(flame.x).toBeGreaterThan(hand[0] + strap + 0.04);
	});

	it('is worn on the arm with a torch besides, and takes something off every blow', () => {
		for (const ref of ALL) {
			expect([slot(ref), size(ref)]).toEqual([OFF, [2, 2]]);
			const pack = new Pack();
			pack.light();
			pack.add(ref);
			expect(pack.wear(pack.grid.placed[0])).toBe(true);
			expect([pack.shield, pack.torch, pack.soften(10) < 10]).toEqual([ref, true, true]);
		}
	});

	it('leaves its place to it: a torch kept there by an old save is moved', () => {
		const was = new Pack();
		was.worn.by_slot[OFF] = item(TORCH);
		const now = new Pack(structuredClone(was.kept));
		expect([now.torch, now.shield, now.worn.by_slot[LIGHT]?.item_ref, now.worn.by_slot[OFF]]).toEqual([true, null, TORCH, undefined]);
	});
});
