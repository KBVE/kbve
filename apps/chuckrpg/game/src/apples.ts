import { BufferAttribute, BufferGeometry, TextureLoader, type Texture } from 'three';
import MADE from './apples.json';
import { file } from './files';
import type { Ref } from './pack';
import type { Tag } from './things';

/** Every apple, in the order bake/apples.mjs lays their skins side by side. */
export const APPLES = ['apple', 'green-apple', 'golden-apple', 'blue-apple'] as const satisfies readonly Ref[];
export type Apple = (typeof APPLES)[number];
export const isApple = (ref: Ref): ref is Apple => (APPLES as readonly Ref[]).includes(ref);

/** Gives a red one's shape another's skin. */
export function skinned(g: BufferGeometry, ref: Apple): BufferGeometry {
	const uv = g.getAttribute('uv').clone();
	for (let i = 0; i < uv.count; i++) uv.setX(i, uv.getX(i) + APPLES.indexOf(ref) / APPLES.length);
	return g.setAttribute('uv', uv);
}

/** An apple, in metres, its middle at the origin. */
export function apple(ref: Apple): BufferGeometry {
	const g = new BufferGeometry().setAttribute('position', new BufferAttribute(Float32Array.from(MADE.at, (v) => v / 10000), 3)).setAttribute('uv', new BufferAttribute(Float32Array.from(MADE.uv, (v) => v / 10000), 2)).setIndex(MADE.index);
	g.computeVertexNormals();
	return skinned(g, ref);
}

/** A red one where the bake set the kit's own, `was`, each turned its own way, and open to the sky as that is. */
export function seated({ id, x, y, z }: Tag, was: BufferGeometry): BufferGeometry {
	const g = apple('apple').rotateY(id % 6);
	g.computeBoundingBox();
	const sky = was.getAttribute('aOpen');
	const open = Array.from({ length: sky.count }, (_, i) => sky.getX(i)).reduce((a, b) => a + b, 0) / sky.count;
	return g.translate(x, y - g.boundingBox!.min.y, z).setAttribute('aOpen', new BufferAttribute(new Float32Array(g.getAttribute('position').count).fill(open), 1));
}

let page: Texture | null = null;
export const applePage = (): Texture => (page ??= new TextureLoader().load(file('textures/apples.png')));
