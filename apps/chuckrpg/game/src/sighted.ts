import { LOD, type Camera, type Object3D } from 'three';

/** Things that are drawn or not by where a camera is and looks, asked before any of them is made ready to be: an `onBeforeRender` is too late to save that. */
export class Sighted extends LOD {
	private readonly asks = new Map<Object3D, (camera: Camera) => boolean>();

	/** Adds one that is drawn when `seen` says so. */
	put(one: Object3D, seen: (camera: Camera) => boolean): void {
		this.asks.set(one, seen);
		this.add(one);
	}

	private warm = false;

	/** Called as it comes to be drawn, for every camera. All are drawn the first time, or each would hold up the frame it is first seen in. */
	override update(camera: Camera): void {
		for (const [one, seen] of this.asks) one.visible = seen(camera) || !this.warm;
		this.warm = true;
	}
}
