import { query, removeEntity, type World } from './bitecs';
import { MAX_ENTITIES } from './components';

export const Transform3 = {
	px: new Float32Array(MAX_ENTITIES),
	py: new Float32Array(MAX_ENTITIES),
	pz: new Float32Array(MAX_ENTITIES),
	dx: new Float32Array(MAX_ENTITIES),
	dy: new Float32Array(MAX_ENTITIES),
	dz: new Float32Array(MAX_ENTITIES),
};

export const LightEmitter = {
	r: new Float32Array(MAX_ENTITIES),
	g: new Float32Array(MAX_ENTITIES),
	b: new Float32Array(MAX_ENTITIES),
	baseIntensity: new Float32Array(MAX_ENTITIES),
	range: new Float32Array(MAX_ENTITIES),
	flickerPhase: new Float32Array(MAX_ENTITIES),
	flickerAmp: new Float32Array(MAX_ENTITIES),
};

export const MeshRef = {
	modelId: new Uint8Array(MAX_ENTITIES),
};

export const Collider = {
	hx: new Float32Array(MAX_ENTITIES),
	hz: new Float32Array(MAX_ENTITIES),
};

export const Stone = {
	seed: new Float32Array(MAX_ENTITIES),
	size: new Float32Array(MAX_ENTITIES),
	hardness: new Float32Array(MAX_ENTITIES),
	ore: new Uint8Array(MAX_ENTITIES),
};

export const Prop = {
	kind: new Uint8Array(MAX_ENTITIES),
	ownerEid: new Int32Array(MAX_ENTITIES),
};

type NumStore = { [index: number]: number };

export function despawnWhere<C extends Record<string, NumStore>>(
	world: World,
	comp: C,
	field: keyof C,
	value: number,
): number {
	const doomed: number[] = [];
	const store = comp[field];
	for (const eid of query(world, [comp])) {
		if (store[eid] === value) doomed.push(eid);
	}
	for (const eid of doomed) removeEntity(world, eid);
	return doomed.length;
}
