import { Group, Mesh, MeshBasicMaterial, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { type PropKind, PROPS } from './props';
import { battered, parts } from './parts';
import { MOST, Wreck } from './wreck';

const level = { collide: () => {}, ground: () => 0 };
const KINDS: PropKind[] = ['crate', 'barrel', 'chest', 'door', 'wall', 'vase', 'table', 'stool', 'shelf', 'jug', 'coffin', 'bunk', 'bench', 'settle', 'rope', 'rack'];
const stood = () => {
	const was = new Group().add(new Mesh());
	was.position.set(3, 0, -2);
	return was;
};
const broken = (kind: PropKind) => {
	const w = new Wreck(level, new MeshBasicMaterial());
	w.scatter(kind, stood(), new Vector3(3, 0.5, -1.6), new Vector3(0, 0, -1));
	return w;
};
const left = (w: Wreck) => w.pieces.filter((p) => p.part);

describe('what is struck and stands', () => {
	it('is bent at the first blow and has lost a piece after the second', () => {
		const blow = { on: new Vector3(0, 0.4, 0.4), way: new Vector3(0, 0, -1) };
		const corners = (n: number) => battered('crate', Array.from({ length: n }, () => blow)).getAttribute('position');
		const [whole, bent, less] = [corners(0), corners(1), corners(2)];
		expect(bent.count).toBe(whole.count);
		expect(Math.max(...Array.from(whole.array, (v, i) => Math.abs(v - bent.array[i])))).toBeGreaterThan(0.03);
		expect(less.count).toBe(whole.count - 24);
	});
});

describe('what is broken', () => {
	it('comes apart into pieces that fit their places, for everything that can be broken', () => {
		expect(KINDS.slice().sort()).toEqual((Object.keys(PROPS) as PropKind[]).filter((k) => PROPS[k].blows && k !== 'candle' && k !== 'bottle' && k !== 'painting').sort());
		for (const kind of KINDS) {
			expect(parts(kind).length).toBeGreaterThan(3);
			expect(parts(kind).length * (kind === 'door' ? 2 : 1)).toBeLessThan(MOST / 2);
			for (const { shape, at, half } of parts(kind)) {
				expect(shape.getAttribute('position').count).toBeLessThanOrEqual(24);
				expect(shape.index!.count).toBeLessThanOrEqual(36);
				expect(Math.min(...half.toArray())).toBeGreaterThan(0);
				expect([...shape.getAttribute('position').array].every(Number.isFinite)).toBe(true);
				expect(at.y).toBeGreaterThan(0);
				expect(at.y).toBeLessThan(PROPS[kind].h + 0.12);
			}
		}
	});

	it('falls and lies flat on the floor, and is drawn no more once it has sunk away', () => {
		for (const kind of KINDS) {
			const w = broken(kind);
			expect(left(w).length).toBe(parts(kind).length);
			for (let i = 0; i < 60 * 5; i++) w.update(1 / 60);
			const at = w.mesh.geometry.getAttribute('position');
			for (const [i, p] of w.pieces.entries()) {
				if (!p.part) continue;
				expect(p.state).toBe('lying');
				const thin = Math.min(...p.part.half.toArray());
				const heights = Array.from({ length: p.part.shape.getAttribute('position').count }, (_, k) => at.getY(i * 24 + k));
				expect(Math.min(...heights)).toBeGreaterThan(0);
				expect(Math.max(...heights)).toBeLessThan(thin * 2 + 0.04);
				expect(Math.hypot(p.at.x - 3, p.at.z + 2)).toBeLessThan(5);
			}
			for (let i = 0; i < 60 * 24; i++) w.update(1 / 60);
			expect(left(w).length).toBe(0);
			expect(Math.max(...at.array)).toBe(0);
			w.update(1 / 60);
			expect(w.mesh.visible).toBe(false);
		}
	});

	it('never holds more than it has room for', () => {
		const w = new Wreck(level, new MeshBasicMaterial());
		for (let i = 0; i < 12; i++) w.scatter('crate', stood(), new Vector3(), new Vector3(1, 0, 0));
		expect(left(w).length).toBe(MOST);
	});
});
