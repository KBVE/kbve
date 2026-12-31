import { BufferAttribute, BufferGeometry, Mesh, ShaderMaterial, type Vector3 } from 'three';
import { scene as shared } from './psx';
import { over } from './sorcery';

/** Marks there can be at once. Past it the oldest go. */
const MOST = 16;
/** Half how wide each is, and how far over the ground it lies, in metres. */
const HALF = 0.75;
const OFF = 0.035;
/** How long one is seen, in seconds. */
const LASTS = 9;
/** Squares along each side, so that it bends with the ground. */
const PARTS = 3;

/** Where lightning came down: a black star on the ground whose cracks glow and go cold. */
export class Scorches {
	readonly mesh: Mesh<BufferGeometry, ShaderMaterial>;
	private readonly gone = new Float32Array(MOST).fill(-Infinity);
	private next = 0;

	constructor() {
		const g = new BufferGeometry();
		const corners = (PARTS + 1) ** 2;
		for (const [name, n] of [['position', 3], ['uv', 2], ['aBorn', 2]] as const) g.setAttribute(name, new BufferAttribute(new Float32Array(MOST * corners * n), n));
		const index: number[] = [];
		for (let i = 0; i < MOST; i++) for (let z = 0; z < PARTS; z++) for (let x = 0; x < PARTS; x++) index.push(...[0, PARTS + 1, 1, 1, PARTS + 1, PARTS + 2].map((k) => i * corners + z * (PARTS + 1) + x + k));
		g.setIndex(index);
		this.mesh = new Mesh(
			g,
			new ShaderMaterial({
				...over,
				polygonOffset: true,
				polygonOffsetFactor: -2,
				polygonOffsetUnits: -4,
				uniforms: { uNow: shared.uNow, uFogRange: shared.uFogRange },
				vertexShader: /* glsl */ `
attribute vec2 aBorn;
uniform vec2 uFogRange;
varying vec2 vAt;
varying vec2 vBorn;
varying float vClear;
void main() {
	vAt = uv;
	vBorn = aBorn;
	vec4 view = viewMatrix * vec4(position, 1.0);
	vClear = 1.0 - smoothstep(uFogRange.x + 4.0, uFogRange.y + 3.0, -view.z);
	gl_Position = projectionMatrix * view;
}`,
				fragmentShader: /* glsl */ `
uniform float uNow;
varying vec2 vAt;
varying vec2 vBorn;
varying float vClear;
float dice(vec2 p) { return fract(sin(dot(p, vec2(12.9898, 78.233)) + vBorn.y * 7.0) * 43758.5453); }
void main() {
	float t = uNow - vBorn.x;
	float left = 1.0 - smoothstep(${(LASTS * 0.5).toFixed(1)}, ${LASTS.toFixed(1)}, t);
	if (t < 0.0 || left <= 0.0) discard;
	vec2 p = (floor(vAt * 40.0) + 0.5) / 20.0 - 1.0;
	float r = length(p), turn = atan(p.y, p.x) / 6.2831853 + 0.5;
	// Rays of many lengths, broken up toward their ends.
	float rays = 13.0, ray = turn * rays, id = mod(floor(ray), rays);
	float spike = 0.35 + 0.6 * dice(vec2(id, 3.0));
	float off = abs(fract(ray) - 0.5) * 2.0;
	float black = step(r, spike * (1.0 - off * 0.75) + (dice(p) - 0.5) * 0.22);
	black = max(black, step(r, 0.3 + (dice(p + 9.0) - 0.5) * 0.16));
	float vein = step(off, 0.3) * step(r, spike * 0.85) * step(0.45, dice(p + 4.0));
	float hot = max(vein, step(r, 0.13)) * (1.0 - smoothstep(0.05, 1.3, t + r * 0.7));
	vec3 glow = mix(vec3(0.75, 0.2, 0.05), vec3(0.8, 0.85, 1.0), step(0.7, hot)) * step(0.12, hot) * (0.35 + hot * 0.65);
	gl_FragColor = vec4(glow, black * 0.72 * left) * vClear;
}`,
			}),
		);
		this.mesh.frustumCulled = false;
		this.mesh.visible = false;
	}

	/** `ground` says how high it is at a place. */
	add({ x, z }: Vector3, now: number, ground: (x: number, z: number) => number): void {
		const g = this.mesh.geometry;
		const [p, uv, born] = [g.getAttribute('position'), g.getAttribute('uv'), g.getAttribute('aBorn')];
		const n = this.next++ % MOST;
		const seed = Math.random();
		let k = n * (PARTS + 1) ** 2;
		for (let j = 0; j <= PARTS; j++)
			for (let i = 0; i <= PARTS; i++, k++) {
				const [u, v] = [i / PARTS, j / PARTS];
				const [ax, az] = [x + (u * 2 - 1) * HALF, z + (v * 2 - 1) * HALF];
				p.setXYZ(k, ax, ground(ax, az) + OFF, az);
				uv.setXY(k, u, v);
				born.setXY(k, now, seed);
			}
		p.needsUpdate = uv.needsUpdate = born.needsUpdate = true;
		this.gone[n] = now + LASTS;
	}

	update(now: number): void {
		this.mesh.visible = this.gone.some((t) => t > now);
	}
}
