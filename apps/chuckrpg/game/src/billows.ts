// Ported from Small Magic 2.2.1 src/billows.js (MIT, © 2026 Patch); see apps/chuckrpg/THIRD-PARTY.md.
import { DoubleSide, IcosahedronGeometry, InstancedBufferAttribute, InstancedBufferGeometry, Mesh, ShaderMaterial, Vector3 } from 'three';
import { noise } from './fire';
import { scene as shared } from './psx';

/** How many round masses are in its cap, the stem under that and the skirt along the ground. */
const [CAP, STEM, SKIRT] = [13, 3, 8];
const COUNT = CAP + STEM + SKIRT;
/** How long a blast is seen, in seconds, and how much of its own time that is. */
export const BILLOWS = 1.2;
const LIFE = 8.4;
/** How fast a ball rolls as it flies, in radians a second. */
const ROLLS = 9;

/** Where each mass is in the blast and what it belongs to, then its size, how long it waits, its seed and how high up the stem or far out it is. */
export function masses(random = Math.random): { a: Float32Array; b: Float32Array } {
	const [a, b] = [new Float32Array(COUNT * 4), new Float32Array(COUNT * 4)];
	for (let i = 0; i < COUNT; i++) {
		const t = random() * Math.PI * 2;
		if (i < CAP) {
			const y = -0.3 + 1.3 * random();
			const h = Math.sqrt(Math.max(0, 1 - Math.min(1, y) ** 2));
			a.set([Math.cos(t) * h, y, Math.sin(t) * h, 0], i * 4);
			b.set([0.32 + 0.2 * random(), 0.34 * random(), random(), random()], i * 4);
		} else if (i < CAP + STEM) {
			a.set([random() * 2 - 1, 0, random() * 2 - 1, 1], i * 4);
			b.set([0.2 + 0.09 * random(), 0.05 + 0.25 * random(), random(), 0.1 + 0.8 * ((i - CAP) / STEM)], i * 4);
		} else {
			a.set([Math.cos(t), 0, Math.sin(t), 2], i * 4);
			b.set([0.16 + 0.1 * random(), 0.24 * random(), random(), random()], i * 4);
		}
	}
	return { a, b };
}

const head = /* glsl */ `
precision highp sampler3D;
uniform sampler3D uNoise;
/** How wide it is, how high its cap stands and how old it is. */
uniform vec3 uBall;
uniform vec3 uMiddle;
varying vec3 vOn;
varying vec3 vNormal_;
varying vec3 vWorld;
varying vec4 vOf;
float lumps(vec3 q, float seed) { return textureLod(uNoise, q * 0.42 + seed * 3.1, 0.0).r * 0.65 + textureLod(uNoise, q * 0.95 + seed * 1.7, 0.0).g * 0.35; }`;
const vertexShader = /* glsl */ `${head}
uniform vec3 uWay;
attribute vec4 aAt;
attribute vec4 aOf;
void main() {
	float wide = uBall.x, high = uBall.y, age = uBall.z, kind = aAt.w, seed = aOf.z;
	float forth = smoothstep(aOf.y, aOf.y + 0.4, age);
	vec3 mid = uMiddle;
	float r = wide * aOf.x * (0.3 + 0.7 * forth);
	vec3 way = normalize(vec3(aAt.x, 0.0, aAt.z) + vec3(1e-3, 0.0, 0.0));
	float turn = -age * (0.75 + 0.5 * fract(seed * 5.1));
	if (kind < 0.5) mid += vec3(0.0, high, 0.0) + vec3(aAt.x, aAt.y * 0.6, aAt.z) * wide * 0.66 * forth + vec3(0.0, max(0.0, age - 1.5) * 0.09 * wide, 0.0);
	else if (kind < 1.5) {
		mid += vec3(aAt.x * wide * 0.13, high * aOf.w * forth, aAt.z * wide * 0.13);
		way = vec3(cos(seed * 40.0), 0.0, sin(seed * 40.0));
	} else if (kind < 2.5) mid += vec3(aAt.x, 0.0, aAt.z) * (wide * (0.5 + 0.62 * aOf.w) * forth + age * 0.1 * wide) + vec3(0.0, wide * (0.15 + 0.3 * aOf.w), 0.0);
	else {
		r = wide;
		way = uWay;
		turn = age;
	}
	vec3 n = normalize(position);
	vec3 axis = normalize(vec3(-way.z, 0.0, way.x) + vec3(0.0, 1e-4, 0.0));
	vec3 q = n * cos(turn) + cross(axis, n) * sin(turn) + axis * dot(axis, n) * (1.0 - cos(turn));
	vec3 at = mid + n * r * (0.55 + 0.85 * lumps(q, seed));
	float since = max(age - aOf.y, 0.0);
	float heat = kind > 2.5 ? 1.0 : exp(-since * (0.26 + 0.26 * fract(seed * 3.3)) * (kind > 1.5 ? 1.7 : kind > 0.5 ? 1.25 : 1.0));
	vOn = q;
	vNormal_ = n;
	vWorld = at;
	vOf = vec4(heat, seed, kind, since);
	gl_Position = projectionMatrix * viewMatrix * vec4(at, 1.0);
}`;
const fragmentShader = /* glsl */ `${head}
uniform vec3 uAmbient;
uniform vec3 uFog;
uniform vec2 uFogRange;
vec3 fire(float hot) {
	vec3 c = mix(vec3(0.5, 0.05, 0.0), vec3(1.0, 0.3, 0.03), smoothstep(0.0, 0.32, hot));
	c = mix(c, vec3(1.0, 0.64, 0.14), smoothstep(0.28, 0.62, hot));
	return mix(c, vec3(1.0, 0.93, 0.62), smoothstep(0.62, 0.98, hot));
}
void main() {
	float age = uBall.z, heat = vOf.x, seed = vOf.y, kind = vOf.z;
	// In blocks, as a picture on it would be.
	vec3 q = (floor(vOn * 18.0) + 0.5) / 18.0, w = (floor(vWorld * 48.0) + 0.5) / 48.0;
	float lump = lumps(q, seed);
	float drift = textureLod(uNoise, w * 0.45 - vec3(0.0, age * 0.1, 0.0) + seed, 0.0).b;
	vec3 n = normalize(vNormal_);
	float far = distance(cameraPosition, vWorld);
	if (far < 0.5) discard;
	if (kind > 2.5) {
		// A crust that is dark where it stands out, with fire in its cracks.
		float hot = smoothstep(0.62, 0.36, lump);
		gl_FragColor = vec4(mix(vec3(0.2, 0.05, 0.02), fire(floor(hot * 5.0) / 5.0), step(0.2, hot)), 0.0);
		return;
	}
	float from = kind > 1.5 ? 1.0 : kind > 0.5 ? 2.0 : 2.4, to = kind > 1.5 ? 3.4 : kind > 0.5 ? 5.6 : 7.4;
	float gone = smoothstep(from, to, age + (seed - 0.5) * 1.6);
	if ((drift * 0.7 + lump * 0.3 - 0.25) * 2.0 < gone * 1.05) discard;
	float inner = max(dot(n, normalize(uMiddle + vec3(0.0, uBall.y * 0.7, 0.0) - vWorld)), 0.0);
	float swell = (lump - 0.5) * 1.6;
	float hot = heat * 1.2 + exp(-vOf.w * 2.6) * 0.7 + inner * heat * 0.55 - max(swell, 0.0) * 1.5 * (1.0 - heat * 0.75) - min(swell, 0.0) * 0.9 * heat + (drift - 0.5) * 0.6 * heat;
	if (hot > 0.27) {
		gl_FragColor = vec4(fire(hot > 0.95 ? 0.9 : hot > 0.62 ? 0.55 : hot > 0.42 ? 0.3 : 0.1), 0.0);
		return;
	}
	// Smoke thins at its edges and as it cools, in a weave of holes.
	vec2 cell = mod(gl_FragCoord.xy, 4.0);
	vec2 c = floor(cell * 0.5), f = mod(floor(cell), 2.0);
	float weave = (mod(f.x * 2.0 + f.y * 3.0, 4.0) * 4.0 + mod(c.x * 2.0 + c.y * 3.0, 4.0) + 0.5) / 16.0;
	float face = abs(dot(n, normalize(cameraPosition - vWorld)));
	if (smoothstep(0.1, 0.85, face + (lump - 0.5) * 0.9) * (0.9 - 0.75 * smoothstep(0.0, 0.8, gone)) * smoothstep(5.8, 3.0, age) < weave) discard;
	float lit = n.y * 0.75 + (drift - 0.5) * 0.9 + (lump - 0.5) * 1.3 + 0.5;
	vec3 smoke = mix(vec3(0.07, 0.06, 0.055), vec3(0.4, 0.36, 0.32), clamp(floor(lit * 9.0) / 8.0, 0.0, 1.0)) * (uAmbient * 1.4 + 0.2);
	smoke = mix(smoke, vec3(0.42, 0.1, 0.03), step(0.05, heat) * step(0.45, inner));
	gl_FragColor = vec4(mix(smoke, uFog, smoothstep(uFogRange.x, uFogRange.y, far)), 1.0);
}`;

function look(a: Float32Array, b: Float32Array, detail: number): Mesh<InstancedBufferGeometry, ShaderMaterial> {
	const g = new InstancedBufferGeometry();
	g.setAttribute('position', new IcosahedronGeometry(1, detail).getAttribute('position'));
	g.setAttribute('aAt', new InstancedBufferAttribute(a, 4));
	g.setAttribute('aOf', new InstancedBufferAttribute(b, 4));
	g.instanceCount = a.length / 4;
	const mesh = new Mesh(g, new ShaderMaterial({ side: DoubleSide, uniforms: { uNoise: { value: noise() }, uBall: { value: new Vector3() }, uMiddle: { value: new Vector3() }, uWay: { value: new Vector3(0, 0, 1) }, uAmbient: shared.uAmbient, uFog: shared.uFog, uFogRange: shared.uFogRange }, vertexShader, fragmentShader }));
	mesh.frustumCulled = false;
	mesh.visible = false;
	return mesh;
}

/** What a fireball that was gathered whole is: a ball that rolls as it flies, and where it bursts, billows of fire that roll over, cool to smoke and are eaten away. */
export class Billows {
	readonly blast = look(masses().a, masses().b, 2);
	readonly ball = look(new Float32Array([0, 0, 0, 3]), new Float32Array([1, 0, 0.37, 0]), 2);
	private t = BILLOWS;
	private wide = 1;
	private high = 1;

	/** Bursts at `at`, `wide` metres every way, over ground that is `high` metres under it. */
	bursts(at: Vector3, wide: number, high: number): void {
		[this.t, this.wide, this.high] = [0, wide, Math.min(high, wide * 1.3)];
		this.blast.material.uniforms.uMiddle.value.copy(at).y -= this.high;
	}

	/** Has it seen in flight, `r` metres in radius, going `way`; null once it has landed. */
	rolls(at: Vector3 | null, way?: Vector3, r = 0, now = 0): void {
		this.ball.visible = !!at;
		if (!at) return;
		const { uBall, uMiddle, uWay } = this.ball.material.uniforms;
		uMiddle.value.copy(at);
		if (way) uWay.value.copy(way);
		uBall.value.set(r, 0, (now * ROLLS) % (Math.PI * 2));
	}

	update(dt: number): void {
		this.t = Math.min(BILLOWS, this.t + dt);
		this.blast.visible = this.t < BILLOWS;
		if (!this.blast.visible) return;
		const age = (this.t / BILLOWS) * LIFE;
		this.blast.material.uniforms.uBall.value.set(this.wide * (0.55 + 0.45 * (1 - Math.exp(-age * 1.6))), Math.max(this.high, this.wide * 0.5) * (0.7 + 0.5 * (1 - Math.exp(-age * 0.5))), age);
	}

	dispose(): void {
		for (const m of [this.blast, this.ball]) {
			m.geometry.dispose();
			m.material.dispose();
		}
	}
}
