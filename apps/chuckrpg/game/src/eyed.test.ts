import { Object3D, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { eyed, heaped } from './eyed';
import { Limb } from './limbs';
import { type Prop, PROPS } from './props';
import { Warren } from './warren';

/** An arm lying between two places. */
function arm(a: Vector3, b: Vector3): Limb {
	const [from, to] = [a, b].map((at) => {
		const o = new Object3D();
		o.position.copy(at);
		o.updateMatrixWorld();
		return o;
	});
	return new Limb({ name: 'forearm_l', from: '', to: '', r: 0.05, health: 1 }, from, to);
}

/** Barrels with someone before them and no small things about, and where the middle of each is. */
function stood(far: number): { w: Warren; p: Prop; eye: Vector3; on: Vector3 }[] {
	return Array.from({ length: 24 }, (_, seed) => new Warren(seed)).flatMap((w) =>
		w.block(0, 0).props.filter((p) => p.kind === 'barrel' && !w.props(p, 1).some((q) => q.on)).flatMap((p) => {
			const on = new Vector3(p.x, PROPS.barrel.h / 2, p.z);
			const eye = [0, 1, 2, 3].map((k) => new Vector3(p.x + Math.sin((k * Math.PI) / 2) * far, 1.62, p.z + Math.cos((k * Math.PI) / 2) * far)).find((e) => w.footing.struck(e, on)?.of === p);
			return eye ? [{ w, p, eye, on }] : [];
		}),
	);
}
const toward = (eye: Vector3, at: Vector3) => at.clone().sub(eye).normalize();

describe('a heap of bones', () => {
	const eye = new Vector3(0, 1.62, 0);
	const heaps = [{ x: 0, z: -1.6 }, { x: 0.9, z: -1.6 }, { x: 0, z: -3 }];
	const at = (x: number, y: number, z: number, seen = () => true) => heaped(eye, toward(eye, new Vector3(x, y, z)), heaps, seen);

	it('is looked at anywhere over it, and the one in the middle of the view before others', () => {
		for (const [x, z] of [[0, 0], [0.3, 0], [-0.3, 0], [0, 0.3]]) expect(at(x, 0.1, -1.6 + z)).toBe(heaps[0]);
		expect(at(0.8, 0.1, -1.6)).toBe(heaps[1]);
	});

	it('is not when it is looked past, out of reach or behind a wall', () => {
		expect(at(-0.7, 0.1, -1.6)).toBeNull();
		expect(at(0, 1.2, -1.6)).toBeNull();
		expect(at(0, 0.1, -3)).toBeNull();
		expect(at(0, 0.1, -1.6, () => false)).toBeNull();
	});
});

describe('what is looked at', () => {
	it('is a barrel with an arm lying beside it, and not one behind an arm', () => {
		const all = stood(1.4);
		expect(all.length).toBeGreaterThan(5);
		for (const { w, p, eye, on } of all) {
			const look = toward(eye, on);
			const side = new Vector3(-look.z, 0, look.x).normalize().multiplyScalar(0.2);
			const before = eye.clone().addScaledVector(look, 0.7);
			const [a, b] = [before.clone().add(side), before.clone().addScaledVector(side, 2)];
			expect(eyed(eye, look, w, [arm(a, b)])).toBe(p);
			expect(eyed(eye, look, w, [arm(before.clone().sub(side), b)])).toBe(null);
		}
	});

	it('is nothing that is out of reach, broken, or looked past', () => {
		for (const { w, eye, on } of stood(3.2)) expect(eyed(eye, toward(eye, on), w, [])).toBe(null);
		for (const { w, p, eye, on } of stood(1.4)) {
			expect(eyed(eye, toward(eye, on.clone().setY(2.2)), w, [])).not.toBe(p);
			while (!w.smash(p));
			expect(eyed(eye, toward(eye, on), w, [])).not.toBe(p);
		}
	});
});
