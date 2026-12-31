import { AnimationClip, Bone, Group, PropertyBinding, Quaternion, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Bee, named, reach, type Played } from './bee';
import { hatch, type Flight } from './insect';
import { rig as model } from './rig.fixture';

/** A rig with the bones a bee is posed by, all pointing along +z as the real one is turned to. */
function rig(): Group {
	const bone = (name: string, z: number, y = 0) => Object.assign(new Bone(), { name }).translateZ(z).translateY(y);
	const body = bone('body_jnt3', 0);
	const head = bone('head_Jnt4', 0.4);
	const tail = bone('abdomen_root_jnt31', 0);
	const end = bone('abdomen_jnt0132', -1);
	head.add(bone('l_antenna_jnt0111', 0.2, 0.1), bone('r_antenna_jnt0116', 0.2, 0.1));
	tail.add(end);
	body.add(head, tail);
	return new Group().add(body);
}
const clips = Object.fromEntries((['fly', 'sit', 'rise', 'land'] as Played[]).map((m) => [m, new AnimationClip(m, 1, [])])) as Record<Played, AnimationClip>;
const flying = (over: Partial<Flight>): Flight => Object.assign(hatch(0, 0, () => 0, () => 0.5), { mode: 'fly', y: 1, yaw: 0 }, over);
const tip = (bee: Bee, name: string) => {
	bee.root.updateMatrixWorld(true);
	return named(bee.root, name)!.getWorldPosition(new Vector3());
};

describe('a bee', () => {
	it('swings its tail out of a turn, and lets it hang as it climbs', () => {
		const bee = new Bee(rig(), clips, 0);
		const f = flying({});
		for (let i = 0; i < 20; i++) {
			f.yaw += 0.05;
			bee.place(f);
			bee.pose(f, 1 / 60, null, 0, i / 60);
		}
		// Turning toward +x, its tail is left behind on the -x side of where it points.
		const end = tip(bee, 'abdomen_jnt01').sub(bee.root.position).applyQuaternion(bee.root.quaternion.clone().invert());
		expect(end.x).toBeGreaterThan(0.05);
		const up = new Bee(rig(), clips, 0);
		const g = flying({ vy: 1 });
		for (let i = 0; i < 30; i++) {
			up.place(g);
			up.pose(g, 1 / 60, null, 0, i / 60);
		}
		expect(tip(up, 'abdomen_jnt01').y - up.root.position.y).toBeLessThan(-0.05);
	});

	it('is left with every bone where its pose has it', () => {
		const bee = new Bee(rig(), clips, 0);
		const f = flying({ vy: 0.6 });
		for (let i = 0; i < 9; i++) {
			f.yaw += 0.05;
			bee.place(f);
			bee.pose(f, 1 / 60, new Vector3(3, 1, 0.5), 0.4, i / 60);
		}
		const all: number[][] = [];
		bee.root.traverse((o) => void all.push(o.matrixWorld.toArray()));
		bee.root.updateMatrixWorld(true);
		bee.root.traverse((o) => void all.shift()!.forEach((v, i) => expect(v).toBeCloseTo(o.matrixWorld.elements[i], 9)));
	});

	it('turns its head to who is near, but not round behind it', () => {
		const bee = new Bee(rig(), clips, 0);
		const f = flying({ mode: 'sit' });
		bee.place(f);
		bee.pose(f, 1 / 60, new Vector3(3, 1, 0.5), 0, 0);
		const head = named(bee.root, 'head_Jnt')!;
		const looks = new Vector3(0, 0, 1).applyQuaternion(head.getWorldQuaternion(new Quaternion()));
		expect(looks.x).toBeGreaterThan(0.5);
		expect(looks.z).toBeGreaterThan(0.6);
	});

	it('beats its wings harder as it climbs than as it glides down', () => {
		const beat = (vy: number) => {
			const bee = new Bee(rig(), clips, 0);
			const f = flying({ vy });
			bee.place(f);
			bee.pose(f, 1 / 60, null, 0, 0);
			return bee.mixer.clipAction(clips.fly).timeScale;
		};
		expect(beat(0.8)).toBeGreaterThan(beat(0));
		expect(beat(-0.6)).toBeLessThan(beat(0));
	});

	it('bends a leg so that its foot comes to where it is to rest', () => {
		const bones = [0, 1, 2].map(() => new Bone());
		const foot = new Bone();
		bones[1].position.x = 1;
		bones[2].position.x = 1;
		foot.position.x = 1;
		bones[0].add(bones[1]);
		bones[1].add(bones[2]);
		bones[2].add(foot);
		new Group().add(bones[0]).rotateY(0.4).updateMatrixWorld(true);
		const target = new Vector3(1.6, -1.4, 0.3);
		const before = foot.getWorldPosition(new Vector3()).distanceTo(target);
		const after = reach(bones, foot, target, 4, 0.8);
		expect(before).toBeGreaterThan(1.5);
		expect(after).toBeLessThan(0.05);
	});
});

describe('the bee that is baked', () => {
	it('has every bone the game turns or stands it by', async () => {
		const { body } = await model('bee');
		const root = body();
		root.traverse((o) => void (o.name = PropertyBinding.sanitizeNodeName(o.name)));
		for (const name of ['body_jnt', 'head_Jnt', 'abdomen_root_jnt', 'l_antenna_jnt01', 'r_antenna_jnt01']) expect(named(root, name), name).not.toBeNull();
		for (const leg of ['l_foreleg', 'l_middle', 'l_hindleg', 'r_foreleg', 'r_middle', 'r_hindleg']) {
			const [hip, knee, shin, foot] = ['01', '03', '04', '010'].map((j) => named(root, `${leg}_jnt${j}`)!);
			for (const [up, down] of [[hip, knee], [knee, shin], [shin, foot]]) expect(up.getObjectById(down.id), leg).toBe(down);
		}
	});
});
