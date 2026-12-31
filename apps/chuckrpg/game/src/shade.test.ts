import { Bone, BoxGeometry, Float32BufferAttribute, Group, MeshBasicMaterial, ShaderLib, Skeleton, SkinnedMesh, Uint16BufferAttribute, type ShaderMaterial } from 'three';
import { expect, it } from 'vitest';
import { CUTS, LIFT, shadeOf } from './day';

it('a small body throws its shadow by one like it, that is only the sun’s to see and nearer to that', () => {
	const g = new BoxGeometry(0.1, 0.2, 0.2);
	const n = g.getAttribute('position').count;
	g.setAttribute('skinIndex', new Uint16BufferAttribute(new Array(n * 4).fill(0), 4));
	g.setAttribute('skinWeight', new Float32BufferAttribute(new Array(n * 4).fill(0).map((_, i) => +(i % 4 === 0)), 4));
	const [root, bone, skin] = [new Group(), new Bone(), new SkinnedMesh(g, new MeshBasicMaterial())];
	skin.scale.setScalar(2);
	root.add(bone, skin);
	skin.bind(new Skeleton([bone]));
	const shade = shadeOf(skin);
	expect(shade.parent).toBe(root);
	expect(shade.skeleton).toBe(skin.skeleton);
	expect(shade.scale.x).toBe(2);
	expect(shade.layers.mask).toBe(1 << CUTS);
	const shader = { vertexShader: ShaderLib.basic.vertexShader };
	(shade.material as ShaderMaterial).onBeforeCompile(shader as never, null as never);
	const by = Number(/gl_Position\.z -= ([\d.]+)/.exec(shader.vertexShader)![1]);
	// Not wholly as far, or what it stands on would be dark all about its feet.
	expect(by / 2 / LIFT).toBeGreaterThan(0.9);
	expect(by / 2 / LIFT).toBeLessThan(1);
});
