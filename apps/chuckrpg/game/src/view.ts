import { Frustum, Matrix4, Sphere, type Camera, type Vector3 } from 'three';
import type { Game } from './game';
import { BARROWS } from './valley';

/** How near a barrow's door the valley is kept whole, as it is seen from inside as it was left, in metres. */
const DOORWAY = 12;

/** What a camera has in view, as it stood when it was last drawn from. */
export class View {
	private readonly holds = new Frustum();
	private readonly by = new Matrix4();
	private readonly about = new Sphere();
	private all = false;

	constructor(private readonly camera: Camera) {}

	/** Takes where the camera is now. Once a frame, before `has`. `all` while the place may be looked at from elsewhere too. */
	look(all = false): void {
		this.all = all;
		this.holds.setFromProjectionMatrix(this.by.multiplyMatrices(this.camera.projectionMatrix, this.camera.matrixWorldInverse));
	}

	/** Whether any of what is within `r` of `at` is in view. */
	has(at: Vector3, r: number): boolean {
		if (this.all) return true;
		this.about.center.copy(at);
		this.about.radius = r;
		return this.holds.intersectsSphere(this.about);
	}
}

/** Whether the valley may be looked at from elsewhere than by the player: over it before the game, or back out of a barrow. */
export const toured = ({ awake, feet }: Pick<Game, 'awake'> & { feet: { x: number; z: number } }): boolean =>
	!awake || BARROWS.some((b) => Math.hypot(b.x - feet.x, b.z - feet.z) < DOORWAY);
