import { AnimationClip, Quaternion, QuaternionKeyframeTrack, Vector3 } from 'three';
import { expect, it } from 'vitest';
import { Foe } from './foe';
import { FOLK, post } from './folk';
import { PROPS } from './props';
import { body as figure } from './skeleton.fixture';

const turned = (x: number, z: number) => new Quaternion().setFromAxisAngle(new Vector3(x, 0, z).normalize(), 0.6).toArray();
/** As one stands who is ready to fight: a foot ahead and the other out to the side. */
const STANCE = new AnimationClip('idle', 1, [new QuaternionKeyframeTrack('thigh_l.quaternion', [0, 1], [...turned(-1, 0.4), ...turned(-1, 0.4)]), new QuaternionKeyframeTrack('thigh_r.quaternion', [0, 1], [...turned(0, -1), ...turned(0, -1)])]);

it('has everyone who sleeps keep their legs on their bed', () => {
	const beds = FOLK.flatMap((who) => {
		const to = [0, 6, 12, 18].map((h) => post(who, h)).find(({ pose }) => pose === 'lie');
		return to ? [{ who, on: to.on! }] : [];
	});
	expect(beds.length).toBeGreaterThan(FOLK.length / 2);
	for (const { who, on } of beds) {
		const foe = new Foe(figure(), STANCE);
		foe.figure.rotation.set(0, 1, 0, 'YXZ');
		foe.update(0, new Vector3(0, 1.6, 3));
		foe.straighten();
		foe.figure.rotation.set(-Math.PI / 2, on.yaw, 0, 'YXZ');
		foe.at.set(on.x, on.y, on.z);
		foe.figure.updateMatrixWorld(true);
		for (const name of ['calf_l', 'calf_r', 'foot_l', 'foot_r', 'ball_l', 'ball_r']) {
			const p = foe.figure.getObjectByName(name)!.getWorldPosition(new Vector3()).sub(foe.at);
			expect(Math.abs(p.x * Math.cos(on.yaw) - p.z * Math.sin(on.yaw)), `${who.id} ${name} aside`).toBeLessThan(PROPS.bunk.w / 2 - 0.1);
			expect(Math.abs(p.y), `${who.id} ${name} high`).toBeLessThan(0.25);
		}
	}
});
