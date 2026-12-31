import { AnimationClip, Object3D, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Foe, contact, type Blade } from './foe';
import { Slash, aimed, touched } from './limbs';

/** Someone standing with their arms at their sides, two metres from the eye. */
function body(): Foe {
	const root = new Object3D();
	root.position.z = -1.6;
	const bone = (name: string, parent: Object3D, x: number, y: number) => {
		const b = new Object3D();
		b.name = name;
		parent.updateWorldMatrix(true, false);
		b.position.copy(parent.worldToLocal(new Vector3(x, y, -1.6)));
		parent.add(b);
		return b;
	};
	let trunk: Object3D = root;
	for (const [name, y] of [['pelvis', 0.95], ['spine_02', 1.05], ['spine_03', 1.15], ['spine_04', 1.25], ['neck_01', 1.45], ['head', 1.55]] as const) trunk = bone(name, trunk, 0, y);
	for (const [s, k] of [['l', 1], ['r', -1]] as const) {
		const chest = root.getObjectByName('spine_04')!;
		bone(`middle_03_${s}`, bone(`hand_${s}`, bone(`lowerarm_${s}`, bone(`upperarm_${s}`, chest, 0.2 * k, 1.4), 0.25 * k, 1.12), 0.27 * k, 0.86), 0.27 * k, 0.74);
		bone(`ball_${s}`, bone(`foot_${s}`, bone(`calf_${s}`, bone(`thigh_${s}`, root.getObjectByName('pelvis')!, 0.1 * k, 0.92), 0.1 * k, 0.5), 0.1 * k, 0.08), 0.1 * k, 0.02);
	}
	return new Foe(root, new AnimationClip('idle', 1, []));
}

const eye = new Vector3(0, 1.62, 0);
/** A blade lying over what is seen at `x`, between two heights, on the body. */
const over = (x: number, low: number, high: number): Blade => {
	const [base, tip] = [low, high].map((y) => new Vector3(x, y, -1.6).sub(eye).multiplyScalar(0.4).add(eye));
	return { base, tip };
};
const at = (f: Foe, name: string) => f.limbs.find((l) => l.name === name)!;
const toward = (x: number, y: number) => new Vector3(x, y, -1.6).sub(eye).normalize();

describe('a slash', () => {
	it('cuts every limb it crosses once, and the one looked at hardest', () => {
		const f = body();
		const s = new Slash({});
		const look = toward(0, 1.3);
		const frames = [0.5, 0.25, 0, -0.25, -0.5].map((x) => over(x, 1.3, 1.32));
		const cut = frames.slice(1).flatMap((b, i) => s.through(eye, look, frames[i], b, f.limbs));
		expect(cut.map((c) => [c.limb.name, c.harm])).toEqual([['upperarm_l', 0.5], ['chest', 1], ['upperarm_r', 0.5]]);
		expect(s.through(eye, look, frames[0], frames[4], f.limbs)).toEqual([]);
	});

	it('cuts nothing behind a wall, and only what shows of someone half behind one', () => {
		const frames = [0.5, 0.25, 0, -0.25, -0.5].map((x) => over(x, 1.3, 1.32));
		const swing = (sees: (at: Vector3) => boolean) => {
			const [f, s] = [body(), new Slash({})];
			return frames.slice(1).flatMap((b, i) => s.through(eye, toward(0, 1.3), frames[i], b, f.limbs, sees)).map((c) => c.limb.name);
		};
		expect(swing(() => false)).toEqual([]);
		expect(swing((p) => p.x < 0)).toEqual(['chest', 'upperarm_r']);
		const feet = { x: 0, y: 0, z: -1.6 };
		expect(contact(eye, frames[0], frames[4], feet, () => false)).toBeNull();
		expect(contact(eye, frames[0], frames[4], feet, (p) => p.x < 0)!.x).toBeLessThan(0);
	});

	it('goes to the legs when it is swung at them', () => {
		const f = body();
		const cut = new Slash({}).through(eye, toward(0.1, 0.7), over(0.4, 0.6, 0.64), over(-0.4, 0.6, 0.64), f.limbs);
		expect(cut.map((c) => c.limb.name).sort()).toEqual(['thigh_l', 'thigh_r']);
	});

	it('cuts a line through what is looked at, however much of the body the blade covers', () => {
		const swing = (y: number) => {
			const f = body();
			const s = new Slash({});
			const frames = [0.5, 0.25, 0, -0.25, -0.5].map((x) => over(x, -0.2, 1.8));
			return frames.slice(1).flatMap((b, i) => s.through(eye, toward(0, y), frames[i], b, f.limbs)).map((c) => c.limb.name);
		};
		expect(swing(1.3)).toEqual(['upperarm_l', 'chest', 'upperarm_r']);
		expect(swing(0.3)).toEqual(['shin_l', 'shin_r']);
	});

	it('waits to go through a limb, and cuts the one it came nearest only once it is past', () => {
		const f = body();
		const slash = new Slash({});
		expect(slash.met).toBe(false);
		expect(slash.through(eye, toward(0, 1.3), over(0.4, 1.3, 1.35), over(0.36, 1.3, 1.35), f.limbs)).toEqual([]);
		expect(slash.met).toBe(true);
		expect(slash.settle().map((c) => c.limb.name)).toEqual(['upperarm_l']);
		expect(slash.settle()).toEqual([]);
	});

	it('does not meet anyone behind, near or far', () => {
		for (const z of [-2.8, -18]) {
			const past = new Vector3(0, 0, z);
			const [a, b] = [over(0.4, 0.9, 1.35), over(-0.4, 0.9, 1.35)].map(({ base, tip }) => ({ base: base.add(past), tip: tip.add(past) }));
			const slash = new Slash({});
			expect(slash.through(eye.clone().add(past), toward(0, 1.3), a, b, body().limbs)).toEqual([]);
			expect(slash.met).toBe(false);
		}
	});

	it('knows what is looked at', () => {
		const f = body();
		f.limbs.forEach((l) => l.follow());
		for (const [x, y, name] of [[0, 1.6, 'head'], [0.26, 1, 'forearm_l'], [-0.1, 0.3, 'shin_r']] as const) expect(aimed(eye, toward(x, y), f.limbs)?.name).toBe(name);
	});
});

describe('a ball', () => {
	it('meets the first limb in its way, at its skin', () => {
		const f = body();
		const c = touched(new Vector3(0.23, 1.25, 0), new Vector3(0.23, 1.25, -4), 0.08, f.limbs)!;
		expect(c.limb.name).toBe('upperarm_l');
		expect(c.at.z).toBeGreaterThan(-1.6);
		expect(touched(new Vector3(1, 1.2, 0), new Vector3(1, 1.2, -4), 0.08, f.limbs)).toBeNull();
	});
});

describe('a limb', () => {
	const run = (f: Foe, seconds: number, each = () => {}) => {
		for (let i = 0; i < seconds * 60; i++) {
			f.update(1 / 60, new Vector3(0, 1.55, 3));
			each();
		}
	};
	const hand = (f: Foe) => f.figure.getObjectByName('hand_l')!.getWorldPosition(new Vector3());

	it('is thrown the way it is cut, and comes back', () => {
		const f = body();
		run(f, 0.1);
		const rest = hand(f);
		f.cut(at(f, 'upperarm_l'), 0.5, new Vector3(1, 0, 0));
		let most = 0;
		run(f, 3, () => (most = Math.max(most, hand(f).x - rest.x)));
		expect(most).toBeGreaterThan(0.08);
		expect(hand(f).distanceTo(rest)).toBeLessThan(0.005);
	});

	it('hangs straight down once it is past use, and only that one', () => {
		const f = body();
		const arm = at(f, 'upperarm_l');
		for (let i = 0; i < 9; i++) f.cut(arm, 1, new Vector3(1, 0, 0));
		expect([arm.health, arm.hurt]).toEqual([0, 1]);
		run(f, 6);
		const slope = (name: string) => {
			const l = at(f, name).follow();
			return Math.abs(l.b.x - l.a.x) / l.a.distanceTo(l.b);
		};
		expect(slope('upperarm_l')).toBeLessThan(0.05);
		expect(slope('upperarm_r')).toBeGreaterThan(0.15);
	});
});
