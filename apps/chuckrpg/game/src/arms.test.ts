import { join } from 'node:path';
import { NodeIO, type Node } from '@gltf-transform/core';
import { ALL_EXTENSIONS } from '@gltf-transform/extensions';
import { Object3D, Quaternion, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Arm, GRIPPING, OPEN, clearance, facing } from './arms';
import { Hands, RELAXES, STRIKES } from './moves';
import { HANDLE, SLANT } from './sword';

/** A bare arm held out ahead in a handshake, its fingers bent a little toward the palm. */
function rig(): Object3D {
	const root = new Object3D();
	for (const [side, s] of [['r', 1], ['l', -1]] as const) {
		const add = (parent: Object3D, name: string, x: number, y: number, z: number) => {
			const o = new Object3D();
			o.name = `${name}_${side}`;
			o.position.set(x * s, y, z);
			parent.add(o);
			return o;
		};
		const lower = add(add(root, 'upperarm', 0.16, -0.2, 0), 'lowerarm', 0.02, -0.1, -0.26);
		add(lower, 'lowerarm_twist_02', 0, 0.02 / 3, -0.25 / 3);
		add(lower, 'lowerarm_twist_01', 0, 0.04 / 3, -0.5 / 3);
		const hand = add(lower, 'hand', 0, 0.02, -0.25);
		['index', 'middle', 'ring', 'pinky'].forEach((f, i) => {
			add(add(add(hand, `${f}_01`, 0, 0.03 - i * 0.02, -0.09), `${f}_02`, -0.005, 0, -0.04), `${f}_03`, -0.01, 0, -0.025);
		});
		add(add(add(hand, 'thumb_01', -0.02, 0.03, -0.02), 'thumb_02', -0.01, 0.01, -0.04), 'thumb_03', -0.02, 0.005, -0.03);
	}
	return root;
}

const at = (o: Object3D) => o.getWorldPosition(new Vector3());

describe('an arm', () => {
	for (const side of ['l', 'r'] as const) {
		it(`puts the ${side} wrist where the pose asks and keeps its bones' lengths`, () => {
			const root = rig();
			const arm = new Arm(root, side);
			const bone = (n: string) => root.getObjectByName(`${n}_${side}`)!;
			const before = at(bone('upperarm')).distanceTo(at(bone('lowerarm')));
			const aim = arm.aim({ at: [0.1, -0.1, -0.4], point: [0, 0.5, -1], palm: [-1, 0, 0], curl: 0 });
			arm.apply(aim.at, aim.turn, 0);
			expect(at(arm.hand).distanceTo(aim.at)).toBeLessThan(1e-4);
			expect(Math.sign(at(arm.hand).x)).toBe(side === 'r' ? 1 : -1);
			expect(at(bone('upperarm')).distanceTo(at(bone('lowerarm')))).toBeCloseTo(before, 5);
			const knuckles = at(bone('middle_01')).sub(at(arm.hand)).normalize();
			expect(knuckles.dot(new Vector3(0, 0.5, -1).normalize())).toBeGreaterThan(0.99);
		});
		it(`closes the ${side} fist toward its palm`, () => {
			const root = rig();
			const arm = new Arm(root, side);
			const aim = arm.aim({ at: [0.15, -0.2, -0.35], point: [0, 0, -1], palm: [-1, 0, 0], curl: 1 });
			const tip = root.getObjectByName(`middle_03_${side}`)!;
			arm.apply(aim.at, aim.turn, 0);
			const open = at(tip);
			arm.apply(aim.at, aim.turn, 1);
			expect((at(tip).x - open.x) * (side === 'r' ? -1 : 1)).toBeGreaterThan(0.02);
		});
	}

	it('never bends a wrist past its limits, whatever it is asked', () => {
		const root = rig();
		const bone = (n: string) => root.getObjectByName(`${n}_r`)!;
		for (const limits of [GRIPPING, OPEN]) {
			const arm = new Arm(root, 'r', limits);
			const most = Math.hypot(Math.max(limits.flex, limits.extend), Math.max(limits.radial, limits.ulnar)) + 0.01;
			for (let i = 0; i < 200; i++) {
				const way = new Vector3(Math.sin(i * 1.7), Math.sin(i * 2.9), Math.cos(i * 1.3)).normalize();
				const palm = new Vector3(Math.cos(i * 0.7), Math.sin(i * 1.1), Math.sin(i * 3.1)).cross(way).normalize();
				arm.apply(new Vector3(0.15, -0.15, -0.38), facing(way, palm), 1);
				const fore = at(arm.hand).sub(at(bone('lowerarm'))).normalize();
				const knuckles = at(bone('middle_01')).sub(at(arm.hand)).normalize();
				expect(fore.angleTo(knuckles)).toBeLessThan(most);
			}
		}
	});

	it('rolls the forearm a little near the elbow and more near the wrist', () => {
		const root = rig();
		const arm = new Arm(root, 'r');
		const bones = ['lowerarm_twist_02_r', 'lowerarm_twist_01_r'].map((n) => root.getObjectByName(n)!);
		const rest = bones.map((b) => b.quaternion.clone());
		arm.apply(new Vector3(0.15, -0.15, -0.38), facing(new Vector3(0, 0, -1), new Vector3(0, -1, 0)), 0);
		const rolls = bones.map((b, i) => rest[i].angleTo(b.quaternion));
		expect(rolls[0]).toBeGreaterThan(0.1);
		expect(rolls[1] / rolls[0]).toBeCloseTo(2, 1);
	});

	it('says where a handle would run in its hand, without its own fist changing', () => {
		const [root, other] = [rig(), rig()];
		const [arm, held] = [new Arm(root, 'l'), new Arm(other, 'l')];
		const fist = [...arm.fist.values()].map((q) => q.clone());
		const round = arm.grasp(0.016, 0.3);
		[...arm.fist.values()].forEach((q, i) => expect(q.angleTo(fist[i])).toBeLessThan(1e-6));
		held.hold(new Object3D(), 0.016, 0.3);
		const aim = arm.aim({ at: [0.15, -0.15, -0.38], point: [0, 0.8, -1], palm: [-1, 0, 0], curl: 1 });
		arm.apply(aim.at, aim.turn, 1);
		arm.apply(aim.at, aim.turn, 1, round, 1);
		held.apply(aim.at, aim.turn, 1);
		for (const r of [root, other]) r.updateWorldMatrix(true, true);
		expect(at(held.grip).distanceTo(round.at.clone().applyQuaternion(aim.turn).add(aim.at))).toBeLessThan(1e-3);
		for (const f of ['index_03', 'pinky_03', 'thumb_03']) expect(at(root.getObjectByName(`${f}_l`)!).distanceTo(at(other.getObjectByName(`${f}_l`)!))).toBeLessThan(1e-4);
	});

	it('closes every finger onto a handle without passing through it', () => {
		const root = rig();
		const arm = new Arm(root, 'r');
		const radius = 0.016;
		arm.hold(new Object3D(), radius, 0.4);
		const aim = arm.aim({ at: [0.15, -0.15, -0.38], point: [0, 0.2, -1], palm: [-1, 0, 0], curl: 1 });
		arm.apply(aim.at, aim.turn, 1);
		root.updateWorldMatrix(true, true);
		const axis = new Vector3(0, 1, 0).applyQuaternion(arm.grip.getWorldQuaternion(new Quaternion()));
		for (const f of ['index', 'middle', 'ring', 'pinky']) {
			const p = [1, 2, 3].map((n) => at(root.getObjectByName(`${f}_0${n}_r`)!));
			const gap = Math.min(clearance(p[0], p[1], at(arm.grip), axis), clearance(p[1], p[2], at(arm.grip), axis));
			expect(gap).toBeGreaterThan(radius);
			expect(gap).toBeLessThan(radius + 0.015);
		}
	});

	it('stays finite when the hand is asked for out of reach', () => {
		const root = rig();
		const arm = new Arm(root, 'r');
		arm.apply(new Vector3(0, 0, -5), new Quaternion(), 1);
		expect(at(arm.hand).toArray().every(Number.isFinite)).toBe(true);
	});

	it('faces -Z along what it is given', () => {
		const q = facing(new Vector3(1, 0, 0), new Vector3(0, 1, 0));
		expect(new Vector3(0, 0, -1).applyQuaternion(q).x).toBeCloseTo(1);
	});
});

describe('a move', () => {
	const ready = () => {
		const root = rig();
		return new Hands(new Arm(root, 'l'), new Arm(root, 'r'));
	};
	const run = (hands: Hands, seconds: number) => {
		for (let t = 0; t < seconds; t += 0.02) hands.update(0.02, 0, false);
	};

	it.each([['a spell is held', true, false], ['they are on guard', false, true]])('stands still with all else while %s', (_, holding, blocking) => {
		const hands = ready();
		hands.holding = holding;
		for (let i = 0; i < 20; i++) hands.update(0.02, 1, blocking, 0.3);
		const now = () => [hands.move?.name, hands.move?.t, hands.charge, hands.right.hand.getWorldPosition(new Vector3()).toArray(), hands.left.hand.getWorldPosition(new Vector3()).toArray()];
		const was = now();
		expect(was[0]).toBe(holding ? 'cast' : undefined);
		for (let i = 0; i < 300; i++) hands.update(0, 1, blocking, 0.3);
		expect(now()).toEqual(was);
	});

	it('puts the left hand where it reaches, walking or not, and leaves the right alone', () => {
		const [hands, other] = [ready(), ready()];
		const aim = hands.left.aim({ at: [0.1, -0.1, -0.4], point: [0, 0.9, -0.3], palm: [0, -0.3, -0.95], curl: 0 });
		hands.touch = { aim: () => aim, out: 1 };
		for (let t = 0; t < 0.5; t += 0.02) for (const h of [hands, other]) h.update(0.02, 1, false);
		expect(at(hands.left.hand).distanceTo(aim.at)).toBeLessThan(1e-4);
		expect(at(hands.right.hand).distanceTo(at(other.right.hand))).toBeLessThan(1e-9);
		hands.touch = null;
		for (const h of [hands, other]) h.update(0.02, 1, false);
		expect(at(hands.left.hand).distanceTo(at(other.left.hand))).toBeLessThan(1e-9);
	});

	it('runs once and comes back to rest, whatever else is pressed', () => {
		const hands = ready();
		hands.start('swing');
		run(hands, 0.1);
		hands.start('cast');
		expect(hands.move?.name).toBe('swing');
		run(hands, STRIKES[0].length);
		expect(hands.move).toBeNull();
	});

	it('goes on to the next strike when pressed again, and from there after a rest', () => {
		const hands = ready();
		hands.start('swing');
		for (let n = 1; n <= STRIKES.length; n++) {
			run(hands, 0.1);
			hands.start('swing');
			while (hands.move!.plan === STRIKES[n - 1]) hands.update(0.02, 0, false);
			expect(hands.move!.plan).toBe(STRIKES[n % STRIKES.length]);
		}
		run(hands, 2);
		hands.start('swing');
		expect(hands.move!.plan).toBe(STRIKES[1]);
	});

	it('comes from the side it is told, starting or following on, as many times as it is', () => {
		const hands = ready();
		const right = { left: 1, right: -1 };
		for (const side of ['left', 'left', 'right', 'left', 'right', 'right'] as const) {
			hands.side = () => side;
			hands.start('swing');
			const was = hands.move!.plan;
			if (hands.move!.t > 0) while (hands.move!.plan === was && hands.move!.t > 0.05) hands.update(0.01, 0, false);
			run(hands, 0.14);
			const from = at(hands.right.hand).x;
			run(hands, 0.18);
			expect(Math.sign(at(hands.right.hand).x - from)).toBe(right[side]);
		}
	});

	it('never jumps the sword hand between one frame and the next', () => {
		const hands = ready();
		hands.update(0.01, 0, false);
		let before = at(hands.right.hand);
		hands.start('swing');
		for (let i = 0; i < 300; i++) {
			if (i % 20 === 0 && i < 120) hands.start('swing');
			hands.update(1 / 120, 0, false);
			const after = at(hands.right.hand);
			expect(after.distanceTo(before)).toBeLessThan(0.16);
			before = after;
		}
	});
});

describe('the sword in the hands of the game', async () => {
	const doc = await new NodeIO().registerExtensions(ALL_EXTENSIONS).read(join(import.meta.dirname, '../public/models/character.glb'));
	const built = (n: Node): Object3D => {
		const o = new Object3D();
		o.name = n.getName();
		o.position.fromArray(n.getTranslation());
		o.quaternion.fromArray(n.getRotation());
		o.scale.fromArray(n.getScale());
		for (const c of n.listChildren()) o.add(built(c));
		return o;
	};
	const ready = () => {
		const root = new Object3D();
		root.add(...doc.getRoot().listScenes()[0].listChildren().map(built));
		root.rotation.y = Math.PI;
		root.position.set(0, -1.62, 0.02);
		const hands = new Hands(new Arm(root, 'l'), new Arm(root, 'r', GRIPPING));
		hands.right.hold(new Object3D(), HANDLE, SLANT);
		return { root, hands };
	};

	it('asks no more of the wrist than a grip has, at rest, on guard and hanging', () => {
		const { hands } = ready();
		const deg = (r: number) => (r * 180) / Math.PI;
		for (const blocking of [false, true])
			for (let t = 0; t < 12; t += 0.05) {
				hands.update(0.05, 0, blocking);
				if (t < 1 || (t > RELAXES - 0.1 && t < RELAXES + 2)) continue;
				const { flex, side } = hands.right.strain;
				expect(flex).toBeLessThanOrEqual(deg(GRIPPING.flex));
				expect(flex).toBeGreaterThanOrEqual(-deg(GRIPPING.extend));
				expect(side).toBeLessThanOrEqual(deg(GRIPPING.radial));
				expect(side).toBeGreaterThanOrEqual(-deg(GRIPPING.ulnar));
			}
	});

	it('hangs with the arms once there is nothing to do, and is back up to strike or ward', () => {
		const { hands } = ready();
		const wrists = () => [hands.left, hands.right].map((a) => at(a.hand).y);
		const run = (seconds: number, blocking = false) => {
			for (let t = 0; t < seconds; t += 0.02) hands.update(0.02, 0, blocking);
		};
		run(RELAXES - 0.1);
		for (const y of wrists()) expect(y).toBeGreaterThan(-0.2);
		run(3);
		for (const y of wrists()) expect(y).toBeLessThan(-0.7);
		run(0.4, true);
		for (const y of wrists()) expect(y).toBeGreaterThan(-0.25);
		run(RELAXES + 3);
		hands.start('swing');
		while (!hands.cutting) hands.update(0.01, 0, false);
		expect(wrists()[1]).toBeGreaterThan(-0.35);
		run(1);
		for (const y of wrists()) expect(y).toBeGreaterThan(-0.2);
	});

	it('lies in the palm with the thumb over the fingers', () => {
		const { root, hands } = ready();
		hands.update(0.05, 0, false);
		root.updateWorldMatrix(true, true);
		const bone = (n: string) => at(root.getObjectByName(`${n}_r`)!);
		const { grip } = hands.right;
		const axis = new Vector3(0, 1, 0).applyQuaternion(grip.getWorldQuaternion(new Quaternion()));
		const off = (n: string) => clearance(bone(n), bone(n), at(grip), axis);
		for (const f of ['index_03', 'middle_03']) {
			expect(off(f)).toBeGreaterThan(HANDLE);
			expect(off(f)).toBeLessThan(HANDLE + 0.02);
			expect(bone('thumb_03').distanceTo(bone(f))).toBeLessThan(0.05);
		}
	});
});
