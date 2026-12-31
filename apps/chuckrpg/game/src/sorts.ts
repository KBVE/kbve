import { Sphere, Vector3, type Object3D, type SkinnedMesh } from 'three';

/** About where the middle of someone on their feet is, and of their hair, from the ground between their feet, in metres. */
export const MIDDLE = new Vector3(0, 0.9, 0);
export const HEAD = new Vector3(0, 1.65, 0);

/**
 * Has a skinned mesh sorted by `middle`, in its own space. With no sphere three poses every corner of it to find one, on the frame that first draws it
 * and even where it is never culled. The sphere is endless, so that no pose is left out by it.
 */
export function sorts<T extends SkinnedMesh>(mesh: T, middle = MIDDLE): T {
	mesh.boundingSphere = new Sphere(middle.clone(), Infinity);
	return mesh;
}

/** The same for each skinned mesh of a model, and so for each copy of it. */
export function sorted<T extends Object3D>(model: T, middle = MIDDLE): T {
	model.traverse((o) => (o as SkinnedMesh).isSkinnedMesh && sorts(o as SkinnedMesh, middle));
	return model;
}
