import { Quaternion, Vector3, type Object3D } from 'three';
import { bend } from './ragdoll';

const position = (o: Object3D) => o.getWorldPosition(new Vector3());

/** A leg that can be sent somewhere, over whatever its clip has it doing. */
export class Kick {
	private readonly bones: Object3D[];
	private readonly own: Quaternion[];

	constructor(figure: Object3D, side: 'l' | 'r') {
		this.bones = ['thigh', 'calf', 'foot', 'ball'].map((name) => figure.getObjectByName(`${name}_${side}`)!);
		this.own = this.bones.map((b) => b.quaternion.clone());
	}

	/** Gives the bones back as the clip had them. The mixer only writes those its clip has moved. */
	rest(): void {
		this.bones.forEach((b, i) => b.quaternion.copy(this.own[i]));
	}

	/** Notes how the clip has them. */
	keep(): void {
		this.bones.forEach((b, i) => this.own[i].copy(b.quaternion));
	}

	/** Hangs it straight down from the hip, the toes toward `ahead`. */
	straight(ahead: Vector3): void {
		const [thigh, calf, foot] = this.bones;
		thigh.parent!.updateWorldMatrix(true, true);
		const [hip, knee, ankle] = [thigh, calf, foot].map(position);
		this.to(hip.clone().setY(hip.y - hip.distanceTo(knee) - knee.distanceTo(ankle)), ahead, 1, ahead);
	}

	/** Brings the ankle `much` of the way to `at`, the knee up and toward `ahead`, and the toes round to point along `toes`: by default up, the sole facing ahead. */
	to(at: Vector3, ahead: Vector3, much: number, toes = new Vector3(0, 1, 0).addScaledVector(ahead, 0.15)): void {
		const [thigh, calf, foot, ball] = this.bones;
		thigh.parent!.updateWorldMatrix(true, true);
		const [hip, knee, ankle] = [thigh, calf, foot].map(position);
		const [a, b] = [hip.distanceTo(knee), knee.distanceTo(ankle)];
		const way = ankle.clone().lerp(at, much).sub(hip);
		const far = Math.min(way.length(), (a + b) * 0.995);
		way.normalize();
		const along = (a * a - b * b + far * far) / (2 * far);
		const out = new Vector3(0, 1, 0).addScaledVector(ahead, 0.6);
		out.addScaledVector(way, -out.dot(way)).normalize();
		const to = way.clone().multiplyScalar(along).addScaledVector(out, Math.sqrt(Math.max(0, a * a - along * along)));
		const turn = (bone: Object3D, from: Vector3, into: Vector3, share = 1) => {
			bend(bone, new Quaternion().slerp(new Quaternion().setFromUnitVectors(from.normalize(), into.normalize()), share));
			bone.updateWorldMatrix(false, true);
		};
		turn(thigh, knee.clone().sub(hip), to.clone());
		const bent = position(calf);
		turn(calf, position(foot).sub(bent), hip.addScaledVector(way, far).sub(bent));
		turn(foot, position(ball).sub(position(foot)), toes.clone(), much);
	}
}
