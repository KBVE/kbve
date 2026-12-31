import { NodeIO, type Document, type Node } from '@gltf-transform/core';
import { ALL_EXTENSIONS } from '@gltf-transform/extensions';
import { AnimationClip, Object3D, QuaternionKeyframeTrack, VectorKeyframeTrack } from 'three';

const read = (name: string): Promise<Document> => new NodeIO().registerExtensions(ALL_EXTENSIONS).read(new URL(`../public/models/${name}.glb`, import.meta.url).pathname);

function bone(n: Node): Object3D {
	const o = new Object3D();
	o.name = n.getName();
	o.position.fromArray(n.getTranslation());
	o.quaternion.fromArray(n.getRotation());
	o.scale.fromArray(n.getScale());
	o.add(...n.listChildren().map(bone));
	return o;
}

const clips = (d: Document): AnimationClip[] =>
	d.getRoot().listAnimations().map((a) => {
		const tracks = a.listChannels().map((c) => {
			const [path, s] = [c.getTargetPath(), c.getSampler()!];
			const [t, v] = [s.getInput()!, s.getOutput()!].map((of) => Array.from({ length: of.getCount() }, (_, i) => of.getElement(i, [])).flat());
			const of = `${c.getTargetNode()!.getName()}.`;
			return path === 'rotation' ? new QuaternionKeyframeTrack(`${of}quaternion`, t, v) : new VectorKeyframeTrack(of + (path === 'scale' ? 'scale' : 'position'), t, v);
		});
		return new AnimationClip(a.getName(), -1, tracks);
	});

/** The bones and the clips of models as the game has them, without their skins. */
export async function rig(name: string, ...more: string[]): Promise<{ body: () => Object3D; clip: (name: string) => AnimationClip; clips: AnimationClip[] }> {
	const [first, ...rest] = await Promise.all([name, ...more].map(read));
	const all = [first, ...rest].flatMap(clips);
	return {
		body: () => new Object3D().add(...first.getRoot().listScenes()[0].listChildren().map(bone)),
		clip: (of) => all.find((c) => c.name === of)!,
		clips: all,
	};
}
