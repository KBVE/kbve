import { AnimationMixer, DoubleSide, Group, type AnimationAction, type AnimationClip, type Object3D, type SkinnedMesh, type Texture, type Vector3 } from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { clone } from 'three/addons/utils/SkeletonUtils.js';
import { file } from '../files';
import { surface } from '../psx';
import { CASTS } from '../shadow';
import { sorted } from '../sorts';

const FADES = 0.15;

export interface Model {
	scene: Object3D;
	clips: AnimationClip[];
}

/** A small animal's model, its wings seen from both sides. */
export async function animal(name: string, origin?: Vector3): Promise<Model> {
	const gltf = await new GLTFLoader().loadAsync(file(`models/${name}.glb`));
	sorted(gltf.scene, origin);
	gltf.scene.traverse((o) => {
		const mesh = o as SkinnedMesh;
		if (!mesh.isSkinnedMesh) return;
		mesh.material = surface({ map: (mesh.material as unknown as { map: Texture }).map, smooth: true });
		mesh.material.side = DoubleSide;
		mesh.frustumCulled = false;
	});
	return { scene: gltf.scene, clips: gltf.animations };
}

/** One of them as it is drawn. */
export class Puppet {
	readonly root = new Group();
	private readonly skins: SkinnedMesh[] = [];
	private readonly mixer: AnimationMixer;
	private readonly plays: Record<string, AnimationAction>;
	private was: string;
	/** Time not yet played on it. */
	owed = 0;

	constructor({ scene, clips }: Model, first: string, begins = Math.random()) {
		this.root.add(clone(scene));
		this.root.rotation.order = 'YXZ';
		this.root.traverse((o) => (o as SkinnedMesh).isSkinnedMesh && this.skins.push(o as SkinnedMesh));
		this.mixer = new AnimationMixer(this.root);
		this.plays = Object.fromEntries(clips.map((c) => [c.name, this.mixer.clipAction(c)]));
		this.was = first;
		this.plays[first].play().time = begins;
		this.mixer.update(0);
	}

	play(clip: string, dt: number, rate = 1): void {
		const next = this.plays[clip];
		if (clip !== this.was) {
			next.reset().play();
			this.plays[this.was].crossFadeTo(next, FADES, false);
			this.was = clip;
		}
		next.setEffectiveTimeScale(rate);
		this.mixer.update(dt);
	}

	set casts(is: boolean) {
		for (const s of this.skins) s.layers[is ? 'enable' : 'disable'](CASTS);
	}

	dispose(): void {
		this.root.removeFromParent();
		this.mixer.stopAllAction();
		for (const s of this.skins) s.skeleton.dispose();
	}
}
