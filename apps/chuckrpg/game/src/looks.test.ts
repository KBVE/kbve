import { BufferAttribute, BufferGeometry } from 'three';
import { describe, expect, it } from 'vitest';
import { FOLK } from './folk';
import { CELLS, FRIENDS, STRANGERS, bearded, lookOf, painted, shaped, sized, stranger, type Look } from './looks';

const plain: Look = { hair: 'chestnut', cut: 'bun', skin: 'fair', lips: 1, face: {} };

/** A ball of a head, a chest and a hand. */
function head(): BufferGeometry {
	const [at, uv]: [number[], number[]] = [[], []];
	const add = (cell: readonly number[], x: number, y: number, z: number) => {
		at.push(x, y, z);
		uv.push((cell[0] + 9) / 1024, (cell[1] + 9) / 512);
	};
	for (const [cell, r] of [[CELLS.skull, 0.1]] as const)
		for (let i = 0; i < 400; i++) {
			const [y, turn] = [1 - (2 * (i + 0.5)) / 400, i * 2.4];
			const s = Math.sqrt(1 - y * y);
			add(cell, s * Math.cos(turn) * r, 1.27 + y * r, -0.09 + s * Math.sin(turn) * r);
		}
	add([256, 256], 0, 0.95, 0.05);
	add([0, 0], 0.4, 1.2, 0);
	const g = new BufferGeometry();
	g.setAttribute('position', new BufferAttribute(Float32Array.from(at), 3));
	return g.setAttribute('uv', new BufferAttribute(Float32Array.from(uv), 2));
}

describe('looks', () => {
	const g = head();

	it('leaves a plain look as it is, and never moves what is no head', () => {
		expect([...shaped(g, plain).array]).toEqual([...g.getAttribute('position').array]);
		const bent = shaped(g, { ...plain, face: { jaw: 1, chin: 1, nose: 1 } });
		for (const i of [400, 401]) for (const k of [0, 1, 2]) expect(bent.getComponent(i, k)).toBe(g.getAttribute('position').getComponent(i, k));
	});

	it('bends both sides of a face alike', () => {
		const two = new BufferGeometry();
		two.setAttribute('position', new BufferAttribute(new Float32Array([0.055, 1.13, -0.03, -0.055, 1.13, -0.03]), 3));
		two.setAttribute('uv', new BufferAttribute(new Float32Array([0.1, 0.6, 0.1, 0.6]), 2));
		const bent = shaped(two, { ...plain, face: { jaw: 1, cheeks: -1 } });
		expect(bent.getX(0)).toBeGreaterThan(0.06);
		expect(bent.getX(1)).toBeCloseTo(-bent.getX(0), 6);
	});

	it('paints the roots of hair its colour and leaves bare skin, eyes and cloth', () => {
		const data = new Uint8ClampedArray(1024 * 512 * 4).fill(255);
		const put = (x: number, y: number, c: readonly number[]) => c.forEach((v, k) => (data[(y * 1024 + x) * 4 + k] = v));
		const get = (x: number, y: number) => [...data.subarray((y * 1024 + x) * 4, (y * 1024 + x) * 4 + 3)];
		put(600, 300, [200, 150, 130]);
		put(700, 300, [200, 150, 130]);
		const roots = new Uint8Array(64 * 64 * 2);
		roots[64 * 64 + 11 * 64 + 22] = 255;
		put(280, 480, [90, 120, 60]);
		put(330, 300, [120, 120, 121]);
		put(20, 20, [200, 150, 130]);
		painted(data, { ...plain, hair: 'grey' }, 1024, [roots]);
		expect(Math.max(...get(600, 300)) - Math.min(...get(600, 300))).toBeLessThan(25);
		expect(get(700, 300)).toEqual([200, 150, 130]);
		painted(data, { ...plain, skin: 'dark' });
		expect(get(280, 480)).toEqual([90, 120, 60]);
		expect(get(330, 300)).toEqual([120, 120, 121]);
		expect(get(20, 20)[0]).toBeLessThan(100);
	});

	it('grows a beard on the chin and the lip, not on the mouth, the nose or the brow', () => {
		expect(bearded(0.5, 0.65)).toBeGreaterThan(0.9);
		expect(bearded(0.5, 0.55)).toBeGreaterThan(0.5);
		for (const v of [0.587, 0.45, 0.3]) expect(bearded(0.5, v)).toBe(0);
	});

	it('has strangers each unlike the last, met with the same face again, and all faces used', () => {
		const all = Array.from({ length: STRANGERS + FRIENDS }, (_, n) => stranger(n));
		for (const l of [...all, ...FOLK.map((f) => f.look)])
			for (const s of sized(l)) expect(Math.abs(s - 1)).toBeLessThan(0.15);
		expect(new Set(all.map((l) => `${l.hair} ${l.cut} ${l.skin} ${l.grows}`)).size).toBe(all.length);
		expect(stranger(3)).toEqual(all[3]);
		expect(new Set(Array.from({ length: 80 }, (_, n) => lookOf(`bandit ${n}`, STRANGERS))).size).toBe(STRANGERS);
	});

	it('gives no two of the village the same face', () => {
		expect(new Set(FOLK.map((f) => JSON.stringify(f.look))).size).toBe(FOLK.length);
	});
});
