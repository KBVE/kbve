import { BufferAttribute, BufferGeometry, TextureLoader, type Texture } from 'three';
import MADE from './lobster.json';
import { file } from './files';

/** The lobster as bake/lobster.mjs leaves it, in metres, its middle at the origin. */
export function lobster(): BufferGeometry {
	const g = new BufferGeometry().setAttribute('position', new BufferAttribute(Float32Array.from(MADE.at, (v) => v / 1000), 3)).setAttribute('uv', new BufferAttribute(Float32Array.from(MADE.uv, (v) => v / 1000), 2)).setIndex(MADE.index);
	g.computeVertexNormals();
	return g;
}

export const lobsterPage = (): Texture => new TextureLoader().load(file('textures/lobster.png'));
