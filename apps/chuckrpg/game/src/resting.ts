import { Scene, type Object3D } from 'three';

/** Has a thing that works out for itself where its parts are be left out when its place does so for all. */
export const alone = <T extends Object3D>(thing: T): T => (Object.assign(thing.userData, { alone: true }), thing);

/** Has a thing that nothing moves between the shadows of its place and the picture of it be worked out once for both. Not for a body that a spell may cut, as what comes off it is new. */
export const settles = <T extends Object3D>(thing: T): T => (Object.assign(thing.userData, { settles: true }), thing);

/** Has a thing that is never moved, with all that is in it by now, be worked out here and not again. What is put in it later is, unless its `matrixAutoUpdate` is off. */
export const stays = <T extends Object3D>(thing: T): T => {
	thing.updateMatrixWorld(true);
	thing.traverse((o) => void (o.matrixAutoUpdate = false));
	return Object.assign(thing.userData, { stays: true }), thing;
};

/** Shows someone or not. Out of sight and `far`, too far off for their `shadow` to be seen, they rest: their bones are left as they are, and it is put away, as it is drawn from the same bones. */
export function show(thing: Object3D, is: boolean, far: boolean, shadow?: Object3D): void {
	thing.visible = is;
	const rests = !is && far;
	thing.userData.rests = rests;
	if (shadow) shadow.visible = !rests;
}

/** A place that leaves the parts of those who rest where they are. */
export class Land extends Scene {
	private turn = 0;
	private settled = false;
	private whole = false;

	override updateMatrixWorld(force?: boolean): void {
		if (force) return super.updateMatrixWorld(true);
		if (this.settled && this.whole) return;
		// A matrix that was set by hand is passed on only by force, as a scene does.
		for (const thing of this.children) {
			const own = thing.userData;
			if (own.alone || (!thing.visible && own.rests) || (this.settled && own.settled === this.turn)) continue;
			thing.updateMatrixWorld(!own.stays);
			if (own.settles) own.settled = this.turn;
		}
	}

	/** Works out where all is for its shadows, and leaves out what `settles` until it is `drawn`, or all of it if the `last` has moved. */
	settle(last = false): void {
		this.settled = false;
		this.whole = last;
		this.turn++;
		this.updateMatrixWorld();
		this.settled = true;
	}

	/** Call it once the picture that goes with the shadows is made. */
	drawn(): void {
		this.settled = false;
	}
}
