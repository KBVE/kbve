import { Object3D, Vector3 } from 'three';

/** Each bone, what it hangs from, and where it is. */
export const BONES: [string, string, number, number, number][] = [
	['pelvis', '', 0, 0.95, 0], ['spine_02', 'pelvis', 0, 1.05, 0], ['spine_03', 'spine_02', 0, 1.15, 0], ['spine_04', 'spine_03', 0, 1.25, 0], ['neck_01', 'spine_04', 0, 1.45, 0], ['head', 'neck_01', 0, 1.55, 0],
	...['l', 'r'].flatMap((s, i): [string, string, number, number, number][] => {
		const k = i ? -1 : 1;
		return [
			[`upperarm_${s}`, 'spine_04', 0.17 * k, 1.4, 0], [`lowerarm_${s}`, `upperarm_${s}`, 0.22 * k, 1.12, 0], [`hand_${s}`, `lowerarm_${s}`, 0.24 * k, 0.87, 0.03], [`middle_03_${s}`, `hand_${s}`, 0.24 * k, 0.78, 0.04],
			[`thigh_${s}`, 'pelvis', 0.1 * k, 0.92, 0], [`calf_${s}`, `thigh_${s}`, 0.11 * k, 0.5, 0.02], [`foot_${s}`, `calf_${s}`, 0.12 * k, 0.08, 0], [`ball_${s}`, `foot_${s}`, 0.12 * k, 0.03, 0.12],
		];
	}),
];

/** A bare skeleton standing at `x`, `z`. */
export function body(x = 0, z = 0): Object3D {
	const root = new Object3D();
	const all = new Map<string, { o: Object3D; at: Vector3 }>([['', { o: root, at: new Vector3() }]]);
	for (const [name, under, ...p] of BONES) {
		const o = new Object3D();
		o.name = name;
		const parent = all.get(under)!;
		const at = new Vector3(...p);
		o.position.copy(at).sub(parent.at);
		parent.o.add(o);
		all.set(name, { o, at });
	}
	root.position.set(x, 0, z);
	return root;
}
