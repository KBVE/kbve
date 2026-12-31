import { AnimationClip, Object3D, Vector3 } from 'three';
import { Beast } from './beast';

/** Its joints as it stands, each with what it hangs from. */
const JOINTS: [string, string, number, number, number][] = [
	['Bone', '', 0, 1.58, -1], ['Bone001', 'Bone', 0, 1.64, -0.5], ['Bone002', 'Bone001', 0, 1.72, 0.04], ['Bone005', 'Bone002', 0, 1.62, 0.66], ['neck', 'Bone005', 0, 1.52, 0.95],
	['headtop', 'neck', 0, 1.66, 1.49], ['headtop_end', 'headtop', 0, 1.24, 2.42],
	['Tail', 'Bone', 0, 1.55, -1], ['Tail001', 'Tail', 0, 1.4, -1.43], ['Tail010', 'Tail001', 0, 1.18, -1.67], ['Tail008', 'Tail010', 0.09, 0.96, -1.77], ['Tail017', 'Tail008', 0.68, 0.38, -2.57],
	...['l', 'r'].flatMap((s, i): [string, string, number, number, number][] => {
		const k = i ? -1 : 1;
		const toe = i ? 'legr4' : 'legl032';
		return [[`hand${s}1`, 'Bone002', 0.43 * k, 1.72, 0.36], [`hand${s}2`, `hand${s}1`, 0.47 * k, 1.18, 0.91], [`hand${s}4`, `hand${s}2`, 0.48 * k, 0.44, 0.43], [`leg${s}2`, 'Bone', 0.4 * k, 1.48, -0.82], [`leg${s}3`, `leg${s}2`, 0.36 * k, 0.74, -0.39], [toe, `leg${s}3`, 0.3 * k, 0.31, -0.62]];
	}),
];
const CLIPS = Object.entries({ Fall: 5.75, IdleGround: 6.63, RiseUp: 3.65, Roar: 6.52, Walk: 2.5 }).map(([name, long]) => new AnimationClip(name, long, []));
const HALL = { lo: { x: -10.8, z: -10.8 }, hi: { x: 10.8, z: 10.8 } };

/** One without its skin, for tests. */
export function beast(): Beast {
	const root = new Object3D();
	const all = new Map<string, { o: Object3D; at: Vector3 }>([['', { o: root, at: new Vector3() }]]);
	for (const [name, under, ...p] of JOINTS) {
		const [o, at, parent] = [new Object3D(), new Vector3(...p), all.get(under)!];
		o.name = name;
		o.position.copy(at).sub(parent.at);
		parent.o.add(o);
		all.set(name, { o, at });
	}
	return new Beast(root, CLIPS, HALL);
}
