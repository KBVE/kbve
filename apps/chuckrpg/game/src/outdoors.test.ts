import { BoxGeometry, BufferAttribute, Mesh, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Spray, Stains } from './blood';
import { LOGS, log } from './logs';
import { struck as lands, build, raised, take, timber } from './outdoors';
import { Shell } from './shell';
import { Spatter } from './spatter';
import { DETAILS, KINDS, shape } from './tree';
import { HAMLET, floor, footing, ground, road, woods } from './valley';

const v = (x: number, y: number, z: number) => new Vector3(x, y, z);
const all = (shell: Shell, mesh: Mesh) => {
	mesh.updateMatrixWorld();
	for (const _ of shell.take([mesh]));
	return shell;
};
const corners = (s: Stains) => {
	const p = s.mesh.geometry.getAttribute('position') as BufferAttribute;
	return Array.from({ length: s.mesh.geometry.drawRange.count }, (_, i) => new Vector3().fromBufferAttribute(p, i));
};
const open = () => ({ x: road(-60) + 1, z: -60 });

describe('what is drawn', () => {
	const on = { x: 10, y: 2, z: -4, yaw: 0.7 };
	const shell = all(new Shell(), new Mesh(new BoxGeometry(3, 2, 5, 6, 4, 10)));

	it('is struck where its face is, near and from far off, from without and within', () => {
		const out = v(Math.cos(0.7), 0, -Math.sin(0.7));
		const middle = v(on.x, on.y, on.z);
		for (const far of [0.2, 9]) {
			const met = shell.struck(middle.clone().addScaledVector(out, 1.5 + far), middle, on)!;
			expect(met.at.distanceTo(middle)).toBeCloseTo(1.5, 5);
			expect(met.normal.dot(out)).toBeCloseTo(1, 5);
		}
		const within = shell.struck(middle, middle.clone().addScaledVector(out, 9), on)!;
		expect(within.at.distanceTo(middle)).toBeCloseTo(1.5, 5);
		expect(within.normal.dot(out)).toBeCloseTo(-1, 5);
		expect(shell.struck(v(0, 9, 0), v(20, 9, 0), on)).toBeNull();
	});
});

describe('blood in the valley', () => {
	it('that falls on open ground lies there, and can be drawn up again', () => {
		const stains = new Stains(null, undefined, false, true);
		const spray = new Spray(lands, stains);
		const { x, z } = open();
		const y = ground({ x, z });
		spray.start(v(x, y + 1, z), v(0, 0, 1));
		for (let i = 0; i < 240; i++) spray.update(1 / 60);
		expect(stains.count).toBeGreaterThan(15);
		// It is the ground's own to show, not cut out of anything.
		expect(corners(stains).length).toBe(0);
		expect(stains.about(v(x, y, z), 6)).toBeGreaterThan(0);
		const from = stains.pool(v(x, y + 1.6, z), 6, new Set(), () => true)!;
		const had = stains.total;
		expect(from.take(1e-5)).toBeCloseTo(1e-5, 9);
		expect(had - stains.total).toBeCloseTo(1e-5, 9);
	});

	it('that hits a house lies on its wall as that is drawn', () => {
		const i = HAMLET.findIndex((h) => h.house === 'inn');
		const { x, z, yaw } = HAMLET[i];
		const wall = new Mesh(new BoxGeometry(4, 6, 4, 8, 12, 8));
		wall.updateMatrixWorld();
		raised(i, take([wall]));
		for (let n = 0; n < 400; n++) build(5);
		const out = v(Math.sin(yaw), 0, Math.cos(yaw));
		const from = v(x, floor(i) + 1.5, z).addScaledVector(out, 2.5);
		const face = lands(from, from.clone().addScaledVector(out, -1))!;
		expect(face.soft).toBeFalsy();
		expect(face.normal.dot(out)).toBeCloseTo(1, 4);
		const stains = new Stains(null, undefined, false, true);
		stains.add(face, out.clone().negate(), 0.15);
		const c = corners(stains);
		expect(c.length).toBeGreaterThan(5);
		for (const p of c) expect(p.clone().sub(face.at).dot(out)).toBeCloseTo(0, 4);
	});

	it('that hits a trunk lies on its bark', () => {
		const t = woods().find((t) => KINDS[t.kind].build !== 'bush' && Math.abs(t.x - road(t.z)) < 60 && lands(v(t.x + 3, t.y + 1.2, t.z), v(t.x, t.y + 1.2, t.z))?.skin && !lands(v(t.x + 3, t.y + 1.2, t.z), v(t.x, t.y + 1.2, t.z))?.soft)!;
		timber(t.kind, shape(KINDS[t.kind], DETAILS[0]));
		for (let n = 0; n < 400; n++) build(5);
		const face = lands(v(t.x + 3, t.y + 1.2, t.z), v(t.x, t.y + 1.2, t.z))!;
		const stains = new Stains(null, undefined, false, true);
		stains.add(face, v(-1, 0, 0), 0.1);
		const c = corners(stains);
		expect(c.length).toBeGreaterThan(2);
		for (const p of c) expect(p.distanceTo(face.at)).toBeLessThan(0.6);
	});

	it('meets the ground or what stands there wherever it is thrown, as an arrow does', () => {
		const { x, z } = open();
		const eye = v(x, ground({ x, z }) + 1.6, z);
		for (let i = 0; i < 24; i++) {
			const to = eye.clone().add(v(Math.sin(i) * 9, -2.4, Math.cos(i) * 9));
			const [a, b] = [lands(eye, to), footing.struck(eye, to)];
			expect(!!a).toBe(!!b);
			if (a && b) expect(a.at.distanceTo(b.at)).toBeLessThan(0.05);
		}
	});
});

describe('the map of blood', () => {
	it('has what lies about its middle and not what is far off', () => {
		const some = new Spatter(new Uint8Array(4 * 4), 4, 8);
		const splash = (x: number) => ({ at: v(x, 0, 0), u: v(0.1, 0, 0), v: v(0, 0, 0.1), size: 1, shape: 0, born: 0 });
		expect(some.lay([splash(0), splash(20), splash(60)], { x: 0, z: 0 })).toBe(2);
		expect(some.lay(Array.from({ length: 20 }, () => splash(1)), { x: 0, z: 0 })).toBe(8);
	});

	it('has nothing to take in of a log, whose kind comes after those of trees', () => {
		LOGS.forEach((l, i) => expect(() => timber(KINDS.length + i, log(l, true))).not.toThrow());
	});
});
