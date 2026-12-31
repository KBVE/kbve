import { NodeIO } from '@gltf-transform/core';
import { ALL_EXTENSIONS } from '@gltf-transform/extensions';
import { describe, expect, it } from 'vitest';
import { FOLK } from './folk';
import { FRIENDS, STRANGERS, stranger } from './looks';

describe('hair', async () => {
	const doc = await new NodeIO().registerExtensions(ALL_EXTENSIONS).read(new URL('../public/models/hair.glb', import.meta.url).pathname);
	const nodes = new Map(doc.getRoot().listNodes().filter((n) => n.getMesh()).map((n) => [n.getName(), n]));
	const bones = doc.getRoot().listSkins()[0].listJoints().map((j) => j.getName());

	it('is there in every cut and beard anyone has', () => {
		for (const look of [...FOLK.map((f) => f.look), ...Array.from({ length: STRANGERS + FRIENDS }, (_, n) => stranger(n))])
			for (const name of [look.cut, look.grows]) if (name) expect([...nodes.keys()]).toContain(name);
	});

	it('goes with the head, and only what hangs low with the neck and back', () => {
		for (const [name, node] of nodes)
			for (const p of node.getMesh()!.listPrimitives()) {
				const [at, joints, weights] = ['POSITION', 'JOINTS_0', 'WEIGHTS_0'].map((a) => p.getAttribute(a)!);
				for (let i = 0; i < at.getCount(); i++) {
					const w = weights.getElement(i, [0, 0, 0, 0]);
					const on = joints.getElement(i, [0, 0, 0, 0]).reduce((sum, b, k) => sum + (/^(head|neck|spine)/.test(bones[b]) ? w[k] : 0), 0);
					expect(on, `${name} ${i}`).toBeCloseTo(1, 1);
				}
			}
	});

	it('says which of its triangles each hat covers, and how thick it is over the head', () => {
		for (const [name, node] of nodes) {
			const { under, scalp } = node.getExtras() as { under: Record<string, string>; scalp: string };
			expect(Object.keys(under).sort(), name).toEqual(['bycocket', 'hooded-cloak', 'ranger-hood']);
			const triangles = node.getMesh()!.listPrimitives().reduce((n, p) => n + p.getIndices()!.getCount() / 3, 0);
			for (const bits of Object.values(under)) expect(Buffer.from(bits, 'base64').length, name).toBe(Math.ceil(triangles / 8));
			const thick = Buffer.from(scalp, 'base64');
			expect(thick.length, name).toBe(64 * 64 * 2);
			expect(Math.max(...thick), name).toBeGreaterThan(150);
		}
	});
});
