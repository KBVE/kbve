import { InstancedMesh, PerspectiveCamera, Vector3, type BufferGeometry } from 'three';
import { describe, expect, it } from 'vitest';
import type { Sun } from './day';
import { Forest, span } from './forest';
import { DETAILS, KINDS, SHADE, shape } from './tree';
import { planted, type Tree } from './valley';

const trees = planted({ x: -10, z: 19 }).filter((t) => Math.hypot(t.x + 10, t.z - 19) < 70);
const kinds = [...new Set(trees.map((t) => t.kind))].slice(0, 6);
const few = trees.filter((t) => kinds.includes(t.kind));
const forest = new Forest({ uniforms: {} } as Sun);
forest.plant(few);
for (const kind of kinds) [...DETAILS, SHADE].forEach((d, i) => forest.grown(kind, i, shape(KINDS[kind], d)));

const eye = new PerspectiveCamera(55, 16 / 9, 0.05, 1200);
const look = (yaw: number, pitch = 0) => {
	eye.position.set(-10, few[0].y + 1.6, 19);
	eye.rotation.set(pitch, yaw, 0, 'YXZ');
	eye.updateMatrixWorld();
	forest.look(eye.position);
	forest.update(eye);
};
const drawn = () => forest.children.filter((m) => m.visible && m.layers.test(eye.layers)) as InstancedMesh[];

/** Whether any corner of a tree is on the screen, as it stands still. */
const seen = (t: Tree, g: BufferGeometry) => {
	const at = g.getAttribute('position');
	const [p, up] = [new Vector3(), new Vector3(0, 1, 0)];
	for (let i = 0; i < at.count; i += 7) {
		p.fromBufferAttribute(at, i).applyAxisAngle(up, t.yaw).multiplyScalar(t.size).add(t as unknown as Vector3).project(eye);
		if (Math.abs(p.x) < 1 && Math.abs(p.y) < 1 && Math.abs(p.z) < 1) return true;
	}
	return false;
};

describe('the forest', () => {
	it('is all drawn the first time, so that none holds up a later frame', () => {
		look(0);
		const all = drawn().length;
		look(0);
		expect(all).toBeGreaterThan(drawn().length);
	});

	it('draws a kind once as soon as it is grown anew, also out of view', () => {
		for (let k = 0; k < 24; k++) {
			look((k / 24) * Math.PI * 2);
			const shown = new Set(drawn().map((m) => m.geometry));
			const kind = kinds.find((kind) => !shown.has(forest.whole(kind)!.near));
			if (kind === undefined) continue;
			forest.grown(kind, 0, shape(KINDS[kind], DETAILS[0]));
			const is = () => drawn().some((m) => m.geometry === forest.whole(kind)!.near);
			look((k / 24) * Math.PI * 2);
			expect(is()).toBe(true);
			look((k / 24) * Math.PI * 2);
			return expect(is()).toBe(false);
		}
		expect.unreachable('all are always in view');
	});

	it('leaves out kinds of which none is in view, and never one that is', () => {
		const fewer: number[] = [];
		for (let k = 0; k < 24; k++) {
			look((k / 24) * Math.PI * 2);
			const shown = new Set(drawn().map((m) => m.geometry));
			fewer.push(shown.size);
			for (const kind of kinds) {
				const whole = forest.whole(kind);
				if (!whole || shown.has(whole.near)) continue;
				for (const t of few.filter((t) => t.kind === kind)) expect(seen(t, whole.near), `${kind} at ${t.x},${t.z}, looking ${k}`).toBe(false);
			}
		}
		expect(Math.min(...fewer)).toBeLessThan(Math.max(...fewer));
	});

	it('keeps the shadows of what is behind', () => {
		const shades = () => forest.children.filter((m) => m.visible && !m.layers.test(eye.layers)).length;
		look(0);
		const had = shades();
		look(0, Math.PI / 2);
		expect(had).toBeGreaterThan(0);
		expect(shades()).toBe(had);
	});

	it('knows how far a shape is from its middle however it is turned', () => {
		const g = forest.whole(kinds[0])!.near;
		const { high, wide } = span(g);
		const at = g.getAttribute('position');
		for (let i = 0; i < at.count; i++) expect(Math.hypot(at.getX(i), at.getY(i) - high, at.getZ(i))).toBeLessThanOrEqual(wide + 1e-6);
	});
});
