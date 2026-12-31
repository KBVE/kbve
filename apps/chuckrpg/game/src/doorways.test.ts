import { describe, expect, it } from 'vitest';
import GAPS from './gaps.json';
import PLANS from './houses.json';
import { BOARDS, DOORS, calledHouse, meets, readHouse } from './doorways';
import { widened } from './systems/doorways';
import { BufferAttribute, BufferGeometry, Matrix4 } from 'three';
import { INN, place } from './folk';
import { HAMLET, LAMPS, floor } from './valley';

const waysOut = HAMLET.flatMap((h, at) => (PLANS[h.house] as unknown as { doors: number[][] }).doors.map((d) => ({ at, d })));
describe('the doors of the village', () => {
	it('are shut across it and open into the house', () => {
		expect(DOORS.length).toBeGreaterThan(12);
		for (const d of DOORS) {
			const mid = { x: d.x + (Math.cos(d.shut) * d.wide) / 2, z: d.z - (Math.sin(d.shut) * d.wide) / 2 };
			expect(Math.hypot(mid.x - d.way.x, mid.z - d.way.z), `${HAMLET[d.at].house} shut`).toBeLessThan(0.6);
			const [x, z, nx, nz] = waysOut.filter((w) => w.at === d.at).map((w) => w.d).sort((a, b) => far(d.at, a, d.way) - far(d.at, b, d.way))[0];
			const [on, off] = [place(d.at, x, z), place(d.at, x + nx, z + nz)];
			const tip = { x: Math.cos(d.open), z: -Math.sin(d.open) };
			expect(tip.x * (off.x - on.x) + tip.z * (off.z - on.z), `${HAMLET[d.at].house} open`).toBeLessThan(-0.8);
		}
	});
	it('fill each way in from side to side and to its top', () => {
		for (const { at, d } of waysOut) {
			const gap = (GAPS as unknown as Record<string, number[][]>)[HAMLET[at].house][(PLANS[HAMLET[at].house] as unknown as { doors: number[][] }).doors.indexOf(d)];
			const way = place(at, d[0], d[1]);
			const its = DOORS.filter((l) => l.at === at && Math.hypot(l.way.x - way.x, l.way.z - way.z) < 0.01);
			const along = place(at, d[0] + d[3], d[1] - d[2]);
			const ends = its.flatMap((l) => [[l.x, l.z], [l.x + Math.cos(l.shut) * l.wide, l.z - Math.sin(l.shut) * l.wide]].map(([x, z]) => (x - way.x) * (along.x - way.x) + (z - way.z) * (along.z - way.z))).sort((a, b) => a - b);
			expect(Math.abs(ends[0] - gap[0]), HAMLET[at].house).toBeLessThan(0.03);
			expect(Math.abs(ends[ends.length - 1] - gap[1]), HAMLET[at].house).toBeLessThan(0.03);
			if (ends.length > 2) expect(Math.abs(ends[2] - ends[1])).toBeLessThan(0.03);
			for (const l of its) expect(Math.abs(l.high - gap[2])).toBeLessThan(0.03);
		}
	});
	const far = (at: number, d: number[], way: { x: number; z: number }) => { const p = place(at, d[0], d[1]); return Math.hypot(p.x - way.x, p.z - way.z); };
	it('are read from before them, and not from within or from far off', () => {
		for (const { at, d: [x, z, nx, nz, , sill] } of waysOut) {
			const [on, out, within, off] = [0, 3, -2, 14].map((k) => place(at, x + nx * k, z + nz * k));
			const y = floor(at) + sill + 1.6;
			const to = { x: on.x - out.x, y: 0, z: on.z - out.z };
			const l = Math.hypot(to.x, to.z);
			const way = { x: to.x / l, y: 0, z: to.z / l };
			expect(readHouse({ ...out, y }, way)?.at, HAMLET[at].house).toBe(at);
			expect(readHouse({ ...off, y }, way)?.at).not.toBe(at);
			expect(readHouse({ ...within, y }, { x: -way.x, y: 0, z: -way.z })?.at).not.toBe(at);
		}
	});
});
describe('the signs of the village', () => {
	it('hang by every house but the inn, and are read as that house', () => {
		expect(BOARDS.map((b) => b.at)).toEqual(HAMLET.map((_, i) => i).filter((i) => i !== INN));
		for (const b of BOARDS) {
			const n = { x: Math.sin(b.yaw), z: Math.cos(b.yaw) };
			expect(readHouse({ x: b.x + n.x * 3, y: b.y, z: b.z + n.z * 3 }, { x: -n.x, y: 0, z: -n.z })?.at, HAMLET[b.at].house).toBe(b.at);
			for (const l of LAMPS) expect(Math.hypot(l.x - b.x, l.z - b.z)).toBeGreaterThan(0.8);
		}
	});
	it('say something for each house', () => {
		HAMLET.forEach((_, i) => expect(calledHouse(i)).not.toMatch(/^$|homes\.|\{\{/));
		expect(calledHouse(INN)).toBe('The Unicorn Inn');
		expect(new Set(HAMLET.map((_, i) => calledHouse(i))).size).toBeGreaterThan(10);
	});
	it('are missed by a look past them', () => {
		const at = { x: 0, y: 2, z: 0 };
		expect(meets({ x: 0, y: 2, z: 5 }, { x: 0, y: 0, z: -1 }, at, 0, 0.6, 0.6)).toBeCloseTo(5);
		expect(meets({ x: 1, y: 2, z: 5 }, { x: 0, y: 0, z: -1 }, at, 0, 0.6, 0.6)).toBe(Infinity);
		expect(meets({ x: 0, y: 2, z: 5 }, { x: 0, y: 0, z: 1 }, at, 0, 0.6, 0.6)).toBe(Infinity);
	});
	it('keep the height of the model they are packed from', () => {
		const g = new BufferGeometry().setAttribute('position', new BufferAttribute(new Int16Array([0, 0, 0, 32767, 32767, 0]), 3, true)).setAttribute('normal', new BufferAttribute(new Int8Array([0, 0, 127, 0, 0, 127]), 3, true)).setAttribute('uv', new BufferAttribute(new Float32Array(4), 2));
		expect(widened(g).applyMatrix4(new Matrix4().makeScale(2.22, 2.22, 2.22)).getAttribute('position').getY(1)).toBeCloseTo(2.22, 3);
	});
});
