import { Document, type Node } from '@gltf-transform/core';
import { Matrix4, Quaternion, Vector3 } from 'three';
import { expect, it } from 'vitest';
// @ts-expect-error a bake is plain js
import { fold, still } from '../bake/fold.mjs';

/** A neck that turns, a skull on it that never does, bound turned off how it stands, and an ear on the skull that does. */
function rig() {
	const doc = new Document();
	const buffer = doc.createBuffer();
	const accessor = (type: 'SCALAR' | 'VEC3' | 'VEC4' | 'MAT4', array: Float32Array<ArrayBuffer> | Uint16Array<ArrayBuffer>) => doc.createAccessor().setType(type).setArray(array).setBuffer(buffer);
	const [neck, skull, ear] = ['neck', 'skull', 'ear'].map((n) => doc.createNode(n).setTranslation([0, 1, 0]));
	const tilt = new Quaternion().setFromAxisAngle(new Vector3(1, 0, 0), 0.4);
	skull.setRotation(tilt.toArray() as [number, number, number, number]);
	neck.addChild(skull.addChild(ear));
	const at = new Map<Node, Matrix4>();
	let over = new Matrix4();
	for (const n of [neck, skull, ear]) at.set(n, (over = over.clone().multiply(new Matrix4().compose(new Vector3(0, 1, 0), new Quaternion(...n.getRotation()), new Vector3(1, 1, 1)))));
	const points = [0.5, 1, 1.5, 2, 2.5, 3];
	const prim = doc
		.createPrimitive()
		.setAttribute('POSITION', accessor('VEC3', new Float32Array(points.flatMap((y) => [0.2, y, 0.1]))))
		.setAttribute('NORMAL', accessor('VEC3', new Float32Array(points.flatMap(() => [1, 0, 0]))))
		.setAttribute('JOINTS_0', accessor('VEC4', new Uint16Array(points.flatMap(() => [0, 1, 2, 0]))))
		.setAttribute('WEIGHTS_0', accessor('VEC4', new Float32Array(points.flatMap((_, i) => [[1, 0, 0, 0], [0.5, 0.5, 0, 0], [0, 1, 0, 0], [0.2, 0.5, 0.3, 0], [0, 0.5, 0.5, 0], [0, 0, 1, 0]][i]))));
	const skin = doc.createSkin().setInverseBindMatrices(accessor('MAT4', new Float32Array([neck, skull, ear].flatMap((n) => at.get(n)!.clone().invert().toArray()))));
	for (const n of [neck, skull, ear]) skin.addJoint(n);
	const node = doc.createNode('horse').setMesh(doc.createMesh().addPrimitive(prim)).setSkin(skin);
	doc.createScene().addChild(node).addChild(neck);
	const clip = doc.createAnimation('Idle');
	const turns = (n: Node, axis: Vector3, by: number, from = new Quaternion()) => {
		const keys = [0, by].flatMap((a) => from.clone().multiply(new Quaternion().setFromAxisAngle(axis, a)).toArray());
		const s = doc.createAnimationSampler().setInput(accessor('SCALAR', new Float32Array([0, 1]))).setOutput(accessor('VEC4', new Float32Array(keys)));
		clip.addSampler(s).addChannel(doc.createAnimationChannel().setTargetNode(n).setTargetPath('rotation').setSampler(s));
	};
	turns(neck, new Vector3(0, 0, 1), 0.8);
	turns(skull, new Vector3(0, 0, 1), 0, tilt);
	turns(ear, new Vector3(0, 0, 1), 1.2);
	return { doc, node, clip };
}

/** Where each point of the skin is at the last key. */
function skinned({ node, clip, doc }: ReturnType<typeof rig>): Vector3[] {
	const at = new Map<Node, Matrix4>();
	const walk = (n: Node, over: Matrix4) => {
		const turn = clip.listChannels().find((c) => c.getTargetNode() === n)?.getSampler()!.getOutput()!.getElement(1, []) ?? n.getRotation();
		at.set(n, over.clone().multiply(new Matrix4().compose(new Vector3(...n.getTranslation()), new Quaternion(...turn), new Vector3(...n.getScale()))));
		n.listChildren().forEach((c) => walk(c, at.get(n)!));
	};
	doc.getRoot().listScenes()[0].listChildren().forEach((n) => walk(n, new Matrix4()));
	const joints = node.getSkin()!.listJoints();
	const p = node.getMesh()!.listPrimitives()[0];
	const get = (of: string, i: number) => p.getAttribute(of)!.getElement(i, []);
	return Array.from({ length: p.getAttribute('POSITION')!.getCount() }, (_, i) => {
		const sum = new Vector3();
		get('JOINTS_0', i).forEach((j, k) => {
			const bind = new Matrix4().fromArray(node.getSkin()!.getInverseBindMatrices()!.getElement(j, []));
			sum.addScaledVector(new Vector3(...get('POSITION', i)).applyMatrix4(bind).applyMatrix4(at.get(joints[j])!), get('WEIGHTS_0', i)[k]);
		});
		return sum;
	});
}

it('takes a bone that never moves out of a rig, and the skin is where it was, with what hung on it', () => {
	const r = rig();
	const was = skinned(r);
	const [neck, skull, ear] = r.node.getSkin()!.listJoints();
	// It rests otherwise than its clip begins.
	neck.setRotation([0, 0, Math.sin(0.3), Math.cos(0.3)]);
	const rests = ear.getWorldTranslation();
	expect(skull.listChildren()).toEqual([ear]);
	const names: Set<string> = still(r.doc, [r.node], r.clip, 0.0005);
	expect([...names]).toEqual(['skull']);
	expect(fold(r.doc, [r.node], r.clip, (n: string) => !names.has(n), true)).toEqual([3, 2]);
	expect(r.clip.listChannels().map((c) => c.getTargetNode()!.getName())).toEqual(['neck', 'ear']);
	expect(ear.getParentNode()).toBe(neck);
	ear.getWorldTranslation().forEach((v, k) => expect(v).toBeCloseTo(rests[k], 5));
	skinned(r).forEach((v, i) => expect(v.distanceTo(was[i])).toBeLessThan(1e-3));
});
