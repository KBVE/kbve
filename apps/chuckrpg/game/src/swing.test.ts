import { AnimationClip, Quaternion, QuaternionKeyframeTrack, Vector3, VectorKeyframeTrack } from 'three';
import { describe, expect, it } from 'vitest';
import { Foe } from './foe';
import { cutAt } from './sever';
import { body } from './skeleton.fixture';
import { COMES, hop, LANDS, PAST, type Blow } from './swing';
import { apart } from './systems/foes';

const DT = 1 / 60;
const away = new Vector3(0, 1.5, 50);
/** An arm that swings back, then out ahead, then down. */
const arm = (side: string) => {
	const turns = [0, 1, -1.5, 0].flatMap((x) => new Quaternion().setFromAxisAngle(new Vector3(1, 0, 0), x).toArray());
	return new AnimationClip(side, 1, [new QuaternionKeyframeTrack(`upperarm_${side}.quaternion`, [0, 0.2, 0.3, 1], turns)]);
};
const blow = (side: string): Blow => ({ clip: arm(side), back: 0.2, lands: 0.3, past: 0.35, left: side === 'l' });
const style = { guard: new AnimationClip('guard', 1, []), sword: [blow('r')], bare: [blow('l'), blow('r')] };
const stand = (bare = style.bare) => new Foe(body(), new AnimationClip('idle', 1, []), undefined, new AnimationClip('walk', 1, []), { ...style, bare });
const part = (f: Foe, name: string) => f.figure.getObjectByName(name)!.getWorldPosition(new Vector3());
const limb = (f: Foe, name: string) => f.limbs.find((l) => l.name === name)!;

describe('a body', () => {
	it('goes the way it is told, facing that way, and stands once it is not told', () => {
		const f = stand();
		f.figure.rotation.y = Math.PI;
		for (let i = 0; i < 60; i++) {
			f.walk(new Vector3(1, 0, 0), 1.5);
			f.update(DT, away);
		}
		expect(f.at.x).toBeGreaterThan(1.2);
		expect(Math.abs(f.at.z)).toBeLessThan(0.01);
		expect(Math.sin(f.figure.rotation.y)).toBeCloseTo(1, 3);
		for (let i = 0; i < 60; i++) f.update(DT, away);
		const { x } = f.at;
		expect(x).toBeLessThan(1.6);
		for (let i = 0; i < 30; i++) f.update(DT, away);
		expect(f.at.x).toBeCloseTo(x, 6);
	});

	it('faces someone without leaving where it is', () => {
		const f = stand();
		for (let i = 0; i < 60; i++) {
			f.face(new Vector3(-2, 0, 0));
			f.update(DT, away);
		}
		expect(Math.sin(f.figure.rotation.y)).toBeCloseTo(-1, 3);
		expect(f.at.length()).toBeLessThan(1e-6);
	});

	it('is off the floor in a blow that is jumped into, and has a foot on it once it is down', () => {
		const long = 1;
		const leap: Blow = { clip: new AnimationClip('leap', long, [new VectorKeyframeTrack('pelvis.position', [0, long], [0, 1.2, 0, 0, 1.2, 0])]), back: 0.6, lands: 0.68, past: 0.75, up: [0.3, 0.64] };
		const f = new Foe(body(), new AnimationClip('idle', 1, []), undefined, new AnimationClip('walk', 1, []), { ...style, bare: [leap] });
		const low = () => Math.min(...['ball_l', 'ball_r'].map((n) => part(f, n).y));
		const heights = Array.from({ length: 66 }, (_, i) => {
			f.raise(i / 66, 0, 0.5);
			f.update(1.1 / 66, away);
			return low();
		});
		expect(Math.max(...heights)).toBeGreaterThan(0.2);
		expect(Math.abs(heights[60])).toBeLessThan(0.02);
	});

	it('looks into the nearest eyes before it, and may do so while it faces elsewhere', () => {
		const f = stand();
		const [near, far, behind] = [new Vector3(1.5, 1.5, 2), new Vector3(-2, 1.5, 4), new Vector3(0, 1.5, -1)];
		expect(f.whom([far, near, behind])).toBe(near);
		expect(f.whom([behind, far])).toBe(far);
		expect(f.whom([away, behind])).toBe(away);
		const turned = (glances: boolean) => {
			const g = stand();
			g.glances = glances;
			const nose = () => new Vector3(0, 0, 1).applyQuaternion(g.figure.getObjectByName('head')!.getWorldQuaternion(new Quaternion()));
			g.update(DT, away);
			const before = nose();
			for (let i = 0; i < 90; i++) {
				g.face(new Vector3(0, 0, 50));
				g.update(DT, near);
			}
			return before.angleTo(nose());
		};
		expect(turned(true)).toBeGreaterThan(0.4);
		expect(turned(false)).toBeLessThan(0.05);
	});

	it('winds up, lands when the blow does, and is back as it stood', () => {
		const f = stand([blow('r')]);
		f.update(DT, away);
		const rest = part(f, 'hand_r');
		const at: Record<string, Vector3> = {};
		for (let i = 1; i <= 66; i++) {
			const t = i / 66;
			f.raise(t);
			f.update(DT, away);
			if (Math.abs(t - COMES) < 0.008) at.back = part(f, 'hand_r');
			if (Math.abs(t - LANDS) < 0.008) at.lands = part(f, 'hand_r');
		}
		expect(at.back.z).toBeLessThan(-0.2);
		expect(at.lands.z).toBeGreaterThan(0.3);
		for (let i = 0; i < 150; i++) f.update(DT, away);
		expect(part(f, 'hand_r').distanceTo(rest)).toBeLessThan(0.01);
	});

	it('loses a blow that is knocked out of it before it lands', () => {
		const f = stand([blow('r')]);
		for (let i = 1; i <= 30; i++) {
			f.raise(i / 66);
			f.update(DT, away);
		}
		let most = -1;
		for (let i = 0; i < 90; i++) {
			f.update(DT, away);
			most = Math.max(most, part(f, 'hand_r').z);
		}
		expect(most).toBeLessThan(0.1);
	});

	it('takes its blows in turn, without the left hand once that is gone', () => {
		const f = stand();
		const struck = (step: number) => {
			for (let i = 1; i <= 66; i++) {
				f.raise(i / 66, step);
				f.update(DT, away);
				if (Math.abs(i / 66 - LANDS) < 0.008) {
					const hand = part(f, 'hand_l').z > part(f, 'hand_r').z ? 'left' : 'right';
					rest(f);
					return hand;
				}
			}
		};
		const rest = (g: Foe) => {
			for (let i = 0; i < 120; i++) g.update(DT, away);
		};
		expect([struck(0), struck(1), struck(0)]).toEqual(['left', 'right', 'left']);
		f.lose(cutAt('hand_l', 0), new Vector3(1, 0, 0));
		expect([struck(0), struck(1)]).toEqual(['right', 'right']);
	});

	it('has an edge only while its arm comes down, and keeps its blow in what it strikes', () => {
		const f = stand([blow('r')]);
		const out: number[] = [];
		for (let i = 1; i <= 66; i++) {
			f.raise(i / 66);
			f.update(DT, away);
			if (f.edge()) out.push(i / 66);
		}
		expect(out[0]).toBeCloseTo(COMES, 1);
		expect(out.at(-1)).toBeCloseTo(PAST, 1);
		expect(f.struck).toBe(1);
		for (let i = 0; i < 60; i++) f.update(DT, away);
		for (let i = 1; i <= 40; i++) {
			f.raise(i / 66);
			f.update(DT, away);
		}
		const held = part(f, 'hand_r');
		f.stopped = 0.07;
		f.raise(40 / 66);
		f.update(DT, away);
		expect(part(f, 'hand_r').distanceTo(held)).toBeLessThan(0.05);
		expect(f.struck).toBe(2);
	});

	it('steps back and aside from someone without taking its eyes off them', () => {
		const f = stand();
		for (const [x, z] of [[0, -1], [1, 0], [-1, 0]]) {
			for (let i = 0; i < 60; i++) f.update(DT, away);
			const from = f.at.clone();
			for (let i = 0; i < 30; i++) {
				f.walk(new Vector3(x, 0, z), 1);
				f.face(new Vector3(f.at.x, 0, 50));
				f.update(DT, away);
			}
			expect(f.at.clone().sub(from).dot(new Vector3(x, 0, z))).toBeCloseTo(0.5, 1);
			expect(Math.abs(f.figure.rotation.y)).toBeLessThan(0.05);
		}
	});

	it('cannot strike with a right arm that is past use or not all there, but can without the left', () => {
		const way = new Vector3(1, 0, 0);
		const f = stand();
		expect(f.armed).toBe(true);
		f.lose(cutAt('upperarm_l', 0.5), way);
		expect(f.armed).toBe(true);
		limb(f, 'forearm_r').health = 0;
		expect(f.armed).toBe(false);
		const g = stand();
		g.lose(cutAt('hand_r', 0), way);
		expect(g.armed).toBe(false);
		g.update(DT, away);
		const rest = part(g, 'lowerarm_r');
		for (let i = 0; i < 30; i++) {
			g.raise(0.5);
			g.update(DT, away);
		}
		expect(part(g, 'lowerarm_r').distanceTo(rest)).toBeLessThan(0.01);
	});

	it('does not stand in another, even in the very same place', () => {
		const at = [new Vector3(), new Vector3(), new Vector3(0.1, 0, 0), new Vector3(5, 0, 0)];
		for (let i = 0; i < 60; i++) apart(at);
		for (const [i, a] of at.entries()) for (const b of at.slice(i + 1)) expect(a.distanceTo(b)).toBeGreaterThan(0.47);
		expect(at[3].x).toBe(5);
	});
});

describe('a blow that is jumped into', () => {
	const high = (f: Foe) => f.figure.getObjectByName('pelvis')!.getWorldPosition(new Vector3()).y;

	it('goes up and is down again, and no higher than it should', () => {
		expect([hop(-0.1), hop(0), hop(1), hop(1.2)]).toEqual([0, 0, 0, 0]);
		expect(hop(0.5)).toBeCloseTo(0.2);
	});

	it('takes the whole body off the floor, and leaves it there after', () => {
		const run = (up?: [number, number]) => {
			const f = stand([{ ...blow('r'), up }]);
			return Array.from({ length: 80 }, (_, i) => {
				f.raise(i < 50 ? i / 50 : null, 0);
				f.update(DT, away);
				f.figure.updateMatrixWorld(true);
				return high(f);
			});
		};
		const [flat, leaps] = [run(), run([0.1, 0.3])];
		const off = leaps.map((y, i) => y - flat[i]);
		expect(Math.max(...off)).toBeGreaterThan(0.1);
		expect(Math.max(...off)).toBeLessThan(0.21);
		expect(off[0]).toBeCloseTo(0);
		expect(off.at(-1)).toBeCloseTo(0);
	});
});
