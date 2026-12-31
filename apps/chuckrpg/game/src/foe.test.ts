import { AnimationClip, Matrix4, Mesh, Object3D, Quaternion, QuaternionKeyframeTrack, Scene, ShaderMaterial, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Longbow, quiver } from './bow';
import { Foe, contact, type Blade } from './foe';
import { body as figure } from './skeleton.fixture';
import { cutAt } from './sever';
import { Walker } from './walker';

const eye = new Vector3(0, 1.62, 0);
/** A blade held up ahead of the eyes, as a cut draws it. */
const blade = (x: number, y = 1.5): Blade => ({ base: new Vector3(x * 0.6, y, -0.45), tip: new Vector3(x, y + 0.5, -0.8) });
const body = (z: number, x = 0) => ({ x, y: 0, z });

describe('a blade', () => {
	it('lands on a body it crosses between two frames, though neither frame covers it', () => {
		expect(contact(eye, blade(0.7), blade(0.7), body(-1.6))).toBeNull();
		expect(contact(eye, blade(-0.7), blade(-0.7), body(-1.6))).toBeNull();
		const at = contact(eye, blade(0.7), blade(-0.7), body(-1.6))!;
		expect(Math.hypot(at.x, at.z + 1.6)).toBeLessThan(0.25);
		expect(at.x).toBeGreaterThan(0);
	});

	it('lands anywhere within reach, and not past it, behind, or above', () => {
		for (const z of [-0.54, -1, -1.5, -2]) expect(contact(eye, blade(0.7), blade(-0.7), body(z))).not.toBeNull();
		expect(contact(eye, blade(0.7), blade(-0.7), body(-2.5))).toBeNull();
		expect(contact(eye, blade(0.7), blade(-0.7), body(1))).toBeNull();
		expect(contact(eye, blade(0.7, 2.2), blade(-0.7, 2.2), body(-1.6))).toBeNull();
	});
});

function foe(): Foe {
	const root = new Object3D();
	let last = root;
	for (const name of ['spine_02', 'spine_04', 'neck_01', 'head']) {
		const bone = new Object3D();
		bone.name = name;
		bone.position.y = 0.3;
		last.add(bone);
		last = bone;
	}
	return new Foe(root, new AnimationClip('idle', 1, []));
}

describe('a foe', () => {
	it('is bent and driven the way it was hit, then stands straight again', () => {
		const f = foe();
		const head = () => f.figure.getObjectByName('head')!.getWorldPosition(new Vector3()).sub(f.at);
		f.hit(new Vector3(-1, 0, 0));
		let most = 0;
		for (let i = 0; i < 240; i++) {
			f.update(1 / 60, new Vector3(0, 1.2, 3));
			most = Math.min(most, head().x);
		}
		expect(most).toBeLessThan(-0.05);
		expect(f.at.x).toBeLessThan(-0.1);
		expect(f.at.x).toBeGreaterThan(-0.4);
		expect(Math.abs(head().x)).toBeLessThan(0.005);
	});

	it('is not bent into a wall it is driven against, and comes to rest clear of it', () => {
		const f = new Foe(figure(), new AnimationClip('idle', 1, []));
		const wall = -0.5;
		f.level = { ground: () => 0, struck: () => null, collide: (at, r) => void (at.x = Math.max(at.x, wall + r)) };
		const deepest = () => Math.max(...f.limbs.flatMap((l) => (l.follow(), [l.a, l.b].map((p) => wall + l.r - p.x))));
		f.hit(new Vector3(-1, 0, 0), 2.4);
		let most = -Infinity;
		for (let i = 0; i < 240; i++) {
			f.update(1 / 60, new Vector3(3, 1.6, 0));
			most = Math.max(most, deepest());
		}
		expect(f.at.x).toBeLessThan(0);
		expect(most).toBeLessThan(0.02);
	});

	it.each(['shoved to it', 'turned by it'])('comes clear of a wall it has long stood by when it is %s', (how) => {
		const f = new Foe(figure(), new AnimationClip('idle', 1, []));
		const wall = -0.5;
		f.level = { ground: () => 0, struck: () => null, collide: (at, r) => void (at.x = Math.max(at.x, wall + r)) };
		const deepest = () => Math.max(...f.limbs.flatMap((l) => (l.follow(), [l.a, l.b].map((p) => wall + l.r - p.x))));
		const stands = (to: Vector3) => {
			for (let i = 0; i < 180; i++) {
				f.face(to);
				f.update(1 / 60, to);
			}
		};
		const [along, off] = [new Vector3(0, 1.6, 30), new Vector3(30, 1.6, 0)];
		f.at.x = wall + 0.1;
		// Their arm is towards the wall only while they look along it.
		stands(how === 'turned by it' ? off : along);
		expect(deepest(), 'as it stands').toBeLessThan(0.02);
		if (how === 'shoved to it') f.at.x -= 0.2;
		stands(along);
		expect(deepest()).toBeLessThan(0.02);
	});

	it('walks on straight legs once it has got up from a seat, and does not snap out of it', () => {
		const bent = (name: string, by: number) => new AnimationClip(name, 1, [new QuaternionKeyframeTrack('thigh_l.quaternion', [0], new Quaternion().setFromAxisAngle(new Vector3(1, 0, 0), by).toArray())]);
		const f = new Foe(figure(), bent('idle', 0), undefined, bent('walk', 0));
		const thigh = () => 2 * Math.acos(Math.min(1, Math.abs(f.figure.getObjectByName('thigh_l')!.quaternion.w)));
		f.astride(bent('sit', -1.5));
		f.seat = { hips: new Vector3(0, 0.5, 0), yaw: 0, much: 1 };
		for (let i = 0; i < 30; i++) f.update(1 / 60, eye);
		const sat = thigh();
		expect(sat).toBeGreaterThan(1);
		f.seat = null;
		const walk = () => (f.walk(new Vector3(0, 0, 1), 1.2), f.update(1 / 60, eye));
		walk();
		expect(thigh()).toBeGreaterThan(sat * 0.5);
		for (let i = 0; i < 60; i++) walk();
		expect(thigh()).toBeLessThan(0.02);
	});

	it('looks at whoever is near, no further round than a neck goes, and ahead when they leave', () => {
		const f = foe();
		const face = (eyes: Vector3) => {
			for (let i = 0; i < 120; i++) f.update(1 / 60, eyes);
			return f.figure.getObjectByName('head')!.getWorldDirection(new Vector3());
		};
		const side = face(new Vector3(1.5, 1.28, 2));
		expect(Math.atan2(side.x, side.z)).toBeCloseTo(Math.atan2(1.5, 2), 1);
		const far = face(new Vector3(3, 1.28, -0.5));
		expect(Math.atan2(far.x, far.z)).toBeLessThan(1.2);
		expect(face(new Vector3(0.1, 1.28, -3)).z).toBeGreaterThan(0.99);
	});

	it('cannot be walked through, but can be walked round', () => {
		const f = foe();
		const w = new Walker(0.02, 2);
		for (let i = 0; i < 240; i++) {
			w.step(1 / 60, 0, -1, [f.at]);
			expect(Math.hypot(w.x - f.at.x, w.z - f.at.z)).toBeGreaterThan(0.5);
		}
	});
});

describe('a foe cut to pieces', () => {
	const eyes = new Vector3(0, 1.6, 3);
	const whole = () => new Foe(figure(), new AnimationClip('idle', 1, []));
	const limb = (f: Foe, name: string) => f.limbs.find((l) => l.name === name)!;
	const way = new Vector3(1, 0, 0);

	it('loses less of a limb to the same blow through what it wears, as the player does, and all of it to one that goes through', () => {
		const [bare, plated] = [whole(), whole()];
		plated.armour = 10;
		for (const f of [bare, plated]) f.cut(limb(f, 'thigh_l'), 0.4, way);
		const lost = (f: Foe) => limb(f, 'thigh_l').most - limb(f, 'thigh_l').health;
		expect(lost(plated)).toBeCloseTo(lost(bare) / 2);
		const through = whole();
		through.armour = 10;
		through.cut(limb(through, 'thigh_l'), 0.4, way, true);
		expect(lost(through)).toBeCloseTo(lost(bare));
	});

	it('has what a spell lends it over what it wears and wields, for as long as that lasts', () => {
		const f = whole();
		[f.armour, f.cuts] = [6, 2];
		Object.assign(f.lent.armour, { much: 4, left: 1 });
		Object.assign(f.lent.cuts, { much: 0.5, left: 1 });
		expect([f.armour, f.cuts]).toEqual([10, 3]);
		f.armour = 1;
		expect(f.armour).toBe(5);
		f.lent.armour.left = f.lent.cuts.left = 0;
		expect([f.armour, f.cuts]).toEqual([1, 2]);
	});

	it('stands without an arm, which can no longer be hit', () => {
		const f = whole();
		expect([1, 1, 1].map((harm) => f.cut(limb(f, 'upperarm_l'), harm, way))).toEqual(['holds', 'holds', 'off']);
		f.lose(cutAt('upperarm_l', 0), way);
		expect(f.limbs.some((l) => /arm_l|hand_l/.test(l.name))).toBe(false);
		expect(limb(f, 'upperarm_r')).toBeDefined();
		f.update(1 / 60, eyes);
		expect(f.fallen).toBeNull();
	});

	it('keeps a stump where it was cut, which is shorter and can be cut again', () => {
		const f = whole();
		const l = limb(f, 'upperarm_l');
		const long = l.follow().a.distanceTo(l.b);
		expect(l.along(l.a.clone().lerp(l.b, 0.6))).toBeCloseTo(0.6, 6);
		f.lose(cutAt('upperarm_l', 0.6), way);
		expect(f.limbs.some((x) => /forearm_l|hand_l/.test(x.name))).toBe(false);
		expect(l.follow().a.distanceTo(l.b)).toBeCloseTo(long * 0.55, 6);
		expect(l.along(l.b)).toBeCloseTo(0.55, 6);
		const back = whole();
		back.without(f.gone);
		expect(back.limbs.map((x) => [x.name, x.left])).toEqual(f.limbs.map((x) => [x.name, x.left]));
		f.update(1 / 60, eyes);
		expect(f.cut(l, 1, way)).toBe('off');
		f.lose(cutAt('upperarm_l', l.along(l.b), f.gone), way);
		expect(limb(f, 'upperarm_l')).toBeUndefined();
	});

	it('falls without a head or a leg, or once its trunk is ruined, and is still cut where it lies', () => {
		for (const name of ['head', 'thigh_l', 'shin_r']) {
			const f = whole();
			f.lose(cutAt(name, 0.5), way);
			for (let i = 0; i < 60 * 8; i++) f.update(1 / 60, eyes);
			expect(f.middle.y).toBeLessThan(0.45);
			f.cut(limb(f, 'upperarm_l'), 3, way);
			f.lose(cutAt('upperarm_l', 0), way);
			expect(limb(f, 'upperarm_l')).toBeUndefined();
		}
		const shot = whole();
		const told: [string, number][] = [];
		shot.told = (limb, harm) => told.push([limb, harm]);
		// An arrow drawn all the way into a head: it stays on, and all that it did is told, for the zone counts for itself.
		expect(shot.cut(limb(shot, 'head'), 3.3, way, true, true)).toBe('limp');
		expect(shot.fallen).not.toBeNull();
		expect(told).toEqual([['head', 3.3]]);
		for (const [name, harm] of [['hips', 5], ['thigh_r', 0.5]] as const) {
			const f = whole();
			limb(f, name).health = harm;
			expect(f.cut(limb(f, name), harm, way)).toBe('limp');
			expect(f.fallen).not.toBeNull();
		}
	});
});

describe('an archer', () => {
	const archer = () => {
		const f = new Foe(figure(), new AnimationClip('idle', 1, []));
		const top = new Object3D();
		top.name = 'spine_05';
		f.figure.getObjectByName('spine_04')!.add(top);
		new Scene().add(f.figure);
		f.string(new Longbow(new ShaderMaterial()), new Matrix4());
		f.sling(new Mesh(quiver()), 5);
		return f;
	};

	it('can be stripped of its arrows and its bow once it is dead, and of each only once', () => {
		const f = archer();
		expect(f.spoils).toEqual({ arrows: 0, quiver: null, bow: null });
		f.lose(cutAt('thigh_l', 0.5), new Vector3(0, 0, -1));
		expect(f.fallen).not.toBeNull();
		expect(f.spoils.arrows).toBe(5);
		const { bow, quiver: slung } = f.spoils;
		f.plunder(2, quiver(false));
		expect(f.spoils.arrows).toBe(2);
		f.plunder(0, quiver(false));
		expect(f.spoils.quiver).toBeNull();
		expect(slung!.parent).not.toBeNull();
		f.disarm();
		expect(bow!.parent).toBeNull();
		expect(f.spoils).toEqual({ arrows: 0, quiver: null, bow: null });
	});

	it('that loses its bow hand leaves the bow to be taken, but keeps its arrows while it stands', () => {
		const f = archer();
		f.lose(cutAt('hand_l', 0.5), new Vector3(0, 0, -1));
		expect(f.fallen).toBeNull();
		expect(f.spoils.bow).not.toBeNull();
		expect(f.spoils.arrows).toBe(0);
		f.disarm();
		f.update(1 / 60, new Vector3(0, 1.6, 3));
		expect(f.spoils.bow).toBeNull();
	});
});

describe('someone moved by the zone', () => {
	const eyes = new Vector3(0, 1.6, 3);
	const made = () => {
		const f = new Foe(figure(), new AnimationClip('idle', 1, []));
		f.limber();
		return f;
	};
	const run = (f: Foe, does: () => void = () => {}) => {
		for (let i = 0; i < 90; i++) {
			does();
			f.update(1 / 60, eyes);
		}
		f.figure.updateMatrixWorld(true);
	};
	const spot = (f: Foe, name: string) => f.figure.getObjectByName(name)!.getWorldPosition(new Vector3());

	it('has its shield at its side, brings it before itself to ward, and lets it down again', () => {
		const f = made();
		const shield = new Object3D();
		f.strap(shield);
		const faces = () => new Vector3(0, 0, 1).transformDirection(shield.matrixWorld);
		run(f);
		expect(faces().x).toBeGreaterThan(0.9);
		run(f, () => f.ward());
		expect(faces().z).toBeGreaterThan(0.8);
		expect(shield.getWorldPosition(new Vector3()).z).toBeGreaterThan(0.25);
		run(f);
		expect(faces().x).toBeGreaterThan(0.9);
		f.strap(null);
		expect(shield.parent).toBeNull();
	});

	it('draws up its legs in a leap and stands on both feet after it', () => {
		const f = made();
		run(f);
		const stood = ['foot_l', 'foot_r'].map((n) => spot(f, n));
		run(f, () => f.leap());
		for (const n of ['foot_l', 'foot_r']) expect(spot(f, n).y).toBeGreaterThan(0.15);
		run(f);
		['foot_l', 'foot_r'].forEach((n, i) => expect(spot(f, n).distanceTo(stood[i])).toBeLessThan(0.01));
	});
});
