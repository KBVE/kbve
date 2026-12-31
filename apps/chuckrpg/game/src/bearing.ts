import { Matrix4, Mesh, Quaternion, type Object3D } from 'three';
import { unseen } from './shadow';

/** Gives the body that throws the player's shadow the arms they see, and the sword in them. */
export class Bearing {
	/** Throws the sword's shadow. */
	readonly sword: Mesh;
	private readonly arms: { from: Object3D; to: Object3D; under: [Object3D, Object3D][] }[];
	private readonly hand: Object3D;
	/** The left hand of the body on the floor. */
	readonly left: Object3D;
	/** Where the sword is in the hand. */
	readonly held: Matrix4;

	/** `own` is the arms as the player sees them, already holding `blade`, and `body` the one on the floor. */
	constructor(
		own: Object3D,
		body: Object3D,
		blade: Mesh,
	) {
		this.arms = ['upperarm_l', 'upperarm_r'].map((name) => {
			const [from, to] = [own, body].map((o) => o.getObjectByName(name)!);
			const under: [Object3D, Object3D][] = [];
			to.traverse((bone) => {
				const seen = bone !== to && from.getObjectByName(bone.name);
				if (seen) under.push([seen, bone]);
			});
			return { from, to, under };
		});
		this.hand = body.getObjectByName('hand_r')!;
		this.left = body.getObjectByName('hand_l')!;
		own.updateWorldMatrix(true, true);
		this.held = own.getObjectByName('hand_r')!.matrixWorld.clone().invert().multiply(blade.matrixWorld);
		this.sword = unseen(new Mesh(blade.geometry, blade.material));
		this.sword.frustumCulled = false;
		this.sword.matrixAutoUpdate = false;
	}

	/** `view` is the way the player looks, which is what their arms are posed by. Call it once both bodies are posed. */
	update(view: Quaternion): void {
		const [way, up] = [new Quaternion(), new Quaternion()];
		for (const { from, to, under } of this.arms) {
			way.copy(view).multiply(from.getWorldQuaternion(up));
			to.quaternion.copy(to.parent!.getWorldQuaternion(up).invert().multiply(way));
			for (const [seen, bone] of under) bone.quaternion.copy(seen.quaternion);
		}
		this.hand.updateWorldMatrix(true, false);
		this.sword.matrix.multiplyMatrices(this.hand.matrixWorld, this.held);
	}
}
