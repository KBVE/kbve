import { BufferAttribute, BufferGeometry, ShaderMaterial, Vector3, Vector4 } from 'three';
import { BLOCK, CELL, type Spot } from './dungeon';
import { AROUND } from './modules';
import type { Block } from './props';
import { LAMPS, scene as shared } from './psx';

/** How far below the floor water stands, and how far below it the deepest of its bed is, in metres. */
export const STANDS = 0.07;
const DEEP = 0.4;
/** How much slower someone walks where it is at its deepest. */
const SLOWS = 0.45;
/** How finely its surface is cut, to a cell. */
const CUTS = 3;

/** Where a block has water: its cells, and how far down the floor is worn at each corner of its grid, 0 to 1. */
export interface Pools {
	cells: Uint8Array;
	deep: Float32Array;
}

/** Fills some of the low places of a cave, each at least two cells wide. `many` and `most` are how many there are at most, and how many cells each has. */
export function pools(roll: (n: number) => number, bx: number, bz: number, made: Block, keep: (x: number, z: number) => boolean, many: number, most: number): Pools | undefined {
	const { open, ledges } = made;
	const cell = ({ x, z }: Spot) => (Math.floor(z / CELL) - bz * BLOCK) * BLOCK + Math.floor(x / CELL) - bx * BLOCK;
	const taken = new Set([...made.props.filter((p) => p.kind !== 'spire'), ...made.heaps].map(cell));
	const low = (x: number, z: number) => {
		const i = z * BLOCK + x;
		return x > 0 && z > 0 && x < BLOCK - 1 && z < BLOCK - 1 && open[i] === 1 && !taken.has(i) && !keep(x, z) && !ledges?.lift[i] && !ledges?.lean[i];
	};
	const cells = new Uint8Array(BLOCK * BLOCK);
	const four = (x: number, z: number) => [[x, z], [x + 1, z], [x, z + 1], [x + 1, z + 1]];
	const free = Array.from({ length: BLOCK * BLOCK }, (_, i) => [i % BLOCK, Math.floor(i / BLOCK)]).filter(([x, z]) => four(x, z).every(([a, b]) => low(a, b)));
	for (let n = 0; n < many && free.length; n++) {
		const pool = new Set<number>();
		const fill = ([x, z]: number[]) => four(x, z).forEach(([a, b]) => pool.add(b * BLOCK + a));
		fill(free[roll(free.length)]);
		for (let t = 0; t < 40 && pool.size < most; t++) {
			const next = free.filter(([x, z]) => four(x, z).filter(([a, b]) => pool.has(b * BLOCK + a)).length >= 2);
			fill(next[roll(next.length)]);
		}
		for (const i of pool) cells[i] = 1;
	}
	if (!cells.includes(1)) return undefined;
	const wide = BLOCK + 1;
	const deep = new Float32Array(wide * wide);
	for (let z = 1; z < BLOCK; z++)
		for (let x = 1; x < BLOCK; x++) {
			const about = four(x - 1, z - 1).map(([a, b]) => b * BLOCK + a);
			// Up to rock it is as deep as anywhere, and toward dry floor or a ramp it shelves.
			const shut = (i: number) => cells[i] === 1 || !open[i] || (!!ledges?.lift[i] && !ledges.lean[i]);
			if (about.some((i) => cells[i]) && about.every(shut)) deep[z * wide + x] = 1;
		}
	return { cells, deep };
}

/** How far down the floor of a block is worn at a place in it, in cells from its corner, in metres. */
export function dip({ deep }: Pools, x: number, z: number): number {
	const [i, j] = [Math.min(BLOCK - 1, Math.max(0, Math.floor(x))), Math.min(BLOCK - 1, Math.max(0, Math.floor(z)))];
	const [u, v] = [x - i, z - j];
	const at = (a: number, b: number) => deep[(j + b) * (BLOCK + 1) + i + a];
	const t = (at(0, 0) * (1 - u) + at(1, 0) * u) * (1 - v) + (at(0, 1) * (1 - u) + at(1, 1) * u) * v;
	return DEEP * t * t * (3 - 2 * t);
}

/** What share of their pace someone keeps in water so deep. */
export const wading = (deep: number): number => 1 - SLOWS * Math.min(1, deep / (DEEP - STANDS));

/** The surface of a block's water. It goes on into the rock round it, and is cut off where the floor comes up through it. */
export function sheet(p: Pools, bx: number, bz: number): BufferGeometry {
	const [position, deep]: [number[], number[]] = [[], []];
	// The rock may be worn back further than its cells.
	const near = (x: number, z: number) => p.cells[z * BLOCK + x] || AROUND.some(([dx, dz]) => p.cells[(z + dz) * BLOCK + x + dx]);
	for (let z = 0; z < BLOCK; z++)
		for (let x = 0; x < BLOCK; x++) {
			if (!near(x, z)) continue;
			for (let j = 0; j < CUTS; j++)
				for (let i = 0; i < CUTS; i++) {
					const four = [[0, 0], [0, 1], [1, 1], [0, 0], [1, 1], [1, 0]].map(([a, b]) => [x + (i + a) / CUTS, z + (j + b) / CUTS]);
					const depths = four.map(([a, b]) => dip(p, a, b) - STANDS);
					if (depths.every((d) => d <= 0)) continue;
					four.forEach(([a, b], k) => {
						position.push((bx * BLOCK + a) * CELL, -STANDS, (bz * BLOCK + b) * CELL);
						deep.push(depths[k]);
					});
				}
		}
	const g = new BufferGeometry();
	g.setAttribute('position', new BufferAttribute(new Float32Array(position), 3));
	g.setAttribute('aDeep', new BufferAttribute(new Float32Array(deep), 1));
	g.setIndex(deep.map((_, i) => i));
	return g;
}

/** The round surface of the water in a well, `r` metres across the half, over stones that are nearer it at its edge. */
export function disc(r: number, y: number, round: number): BufferGeometry {
	const [position, deep, index]: [number[], number[], number[]] = [[0, y, 0], [0.2], []];
	for (const [of, d] of [[0.7, 0.13], [1, 0.05]])
		for (let k = 0; k < round; k++) {
			position.push(Math.cos((k / round) * Math.PI * 2) * r * of, y, Math.sin((k / round) * Math.PI * 2) * r * of);
			deep.push(d);
		}
	for (let k = 0; k < round; k++) {
		const [a, b] = [1 + k, 1 + ((k + 1) % round)];
		index.push(0, b, a, a, b, a + round, b, b + round, a + round);
	}
	const g = new BufferGeometry().setAttribute('position', new BufferAttribute(new Float32Array(position), 3)).setAttribute('aDeep', new BufferAttribute(new Float32Array(deep), 1));
	g.setIndex(index);
	return g;
}

/** How many rings there are at once, and how long one is seen, in seconds. */
const RINGS = 16;
const LASTS = 2.4;

/** The rings on all water: where each began, when, and how strong it was. */
export class Rings {
	readonly uniform = { value: Array.from({ length: RINGS }, () => new Vector4(0, 0, -99, 0)) };
	private next = 0;

	add({ x, z }: Spot, now: number, much: number): void {
		this.uniform.value[this.next].set(x, z, now, much);
		this.next = (this.next + 1) % RINGS;
	}

	/** How many can be seen. */
	live(now: number): number {
		return this.uniform.value.filter((r) => now - r.z < LASTS).length;
	}
}

/** What rings on water add to how it leans, and how high they stand there, to a place `at`. */
export const ringed = /* glsl */ `
uniform vec4 uRings[${RINGS}];
vec3 ringed(vec2 at, float now) {
	vec3 all = vec3(0.0);
	for (int i = 0; i < ${RINGS}; i++) {
		float age = now - uRings[i].z;
		if (age < 0.0 || age > ${LASTS.toFixed(1)}) continue;
		vec2 from = at - uRings[i].xy;
		float far = length(from);
		float off = far - age * 0.75 - 0.05;
		float high = uRings[i].w * exp(-age * 1.5) * exp(-off * off * 70.0) * sin(off * 34.0);
		all += vec3(from / max(far, 0.01) * high * 0.3, high);
	}
	return all;
}`;

/** Black water: nothing of it shows but its rings and the fires on it, and as much of its own colour as `body` has. */
export const water = (rings: Rings, body: readonly [number, number, number] = [0, 0, 0]): ShaderMaterial =>
	new ShaderMaterial({
		transparent: true,
		depthWrite: false,
		uniforms: { uFog: shared.uFog, uFogRange: shared.uFogRange, uNow: shared.uNow, uLamps: shared.uLamps, uLampColors: shared.uLampColors, uRings: rings.uniform, uBody: { value: new Vector3(...body) } },
		vertexShader: /* glsl */ `
attribute float aDeep;
varying vec3 vAt;
varying float vDeep;
varying float vFar;
void main() {
	vAt = (modelMatrix * vec4(position, 1.0)).xyz;
	vDeep = aDeep;
	vec4 view = viewMatrix * vec4(vAt, 1.0);
	vFar = -view.z;
	gl_Position = projectionMatrix * view;
}`,
		fragmentShader: /* glsl */ `
uniform vec3 uFog;
uniform vec2 uFogRange;
uniform float uNow;
uniform vec3 uBody;
uniform vec4 uLamps[${LAMPS}];
uniform vec3 uLampColors[${LAMPS}];
${ringed}
varying vec3 vAt;
varying float vDeep;
varying float vFar;
const mat4 BAYER = mat4(0., 12., 3., 15., 8., 4., 11., 7., 2., 14., 1., 13., 10., 6., 9., 5.);
void main() {
	if (vDeep <= 0.0) discard;
	// It is never quite still.
	vec2 lean = 0.012 * vec2(sin(vAt.x * 5.1 + vAt.z * 2.3 + uNow * 0.9) + sin(vAt.z * 7.7 - uNow * 1.3), sin(vAt.z * 4.7 - vAt.x * 2.9 + uNow * 1.1) + sin(vAt.x * 8.3 + uNow * 0.7));
	vec3 rings = ringed(vAt.xz, uNow);
	lean += rings.xy;
	float ring = rings.z;
	vec3 n = normalize(vec3(lean.x, 1.0, lean.y));
	vec3 eye = cameraPosition - vAt;
	float near = pow(max(0.0, 1.0 - length(eye) / 7.0), 1.5);
	eye = normalize(eye);
	float skims = pow(1.0 - max(0.0, dot(n, eye)), 3.0);
	vec3 color = vec3(0.012, 0.016, 0.02) + vec3(0.2, 0.22, 0.2) * near * (0.1 * skims + max(0.0, ring) * 2.6);
	for (int i = 0; i < ${LAMPS}; i++) {
		vec3 to = uLamps[i].xyz - vAt;
		float lit = max(0.0, 1.0 - length(to) / max(uLamps[i].w, 0.001));
		vec3 mid = normalize(normalize(to) + eye);
		color += uLampColors[i] * lit * (pow(max(0.0, dot(n, mid)), 180.0) * 0.8 + pow(max(0.0, dot(n, mid)), 24.0) * 0.07 + 0.05 * max(0.0, ring) + uBody * (0.6 + 0.4 * to.y / max(length(to), 0.001)));
	}
	float fog = smoothstep(uFogRange.x, uFogRange.y, vFar);
	color = mix(color, uFog, fog);
	ivec2 p = ivec2(gl_FragCoord.xy) & 3;
	gl_FragColor = vec4(floor(color * 127.0 + (BAYER[p.x][p.y] + 0.5) / 16.0) / 127.0, mix(0.5, 0.95, smoothstep(0.0, 0.16, vDeep)) );
}`,
	});
