import { BufferAttribute, BufferGeometry, Mesh, ShaderMaterial, Vector3 } from 'three';
import { scene as shared } from './psx';
import { STORM, over } from './sorcery';

/** Bolts there can be at once. Past it the oldest go. */
const MOST = 12;
/** How many stretches the bolt itself has, a power of two; and how many branches it has and stretches each of them. */
const TRUNK = 64;
const FORKS = 5;
const FORK = 8;
/** What runs out over the ground from its foot. */
const CREEPS = 4;
const CREEP = 4;
/** How far aside the bolt is thrown at most, and how long a branch is, in metres: one from the sky would else be all long straight lines. */
const ASIDE = 1.7;
const LONGEST = 2.6;
const EACH = TRUNK + FORKS * FORK + CREEPS * CREEP;
/** How long it keeps one shape, in seconds, and how bright it is in each it has. */
const KEEPS = 0.05;
const BEATS = [1, 0.45, 1, 0.8, 0.3];

interface Bolt {
	from: Vector3;
	to: Vector3;
	wide: number;
	forks: boolean;
	t: number;
	beat: number;
	beats: number;
}

const any = () => Math.random() - 0.5;

/** Lays `out` from `a` to `b`, thrown aside at each halving by up to `off` metres, and less each time. Its length less one is a power of two. */
export function jagged(out: Vector3[], a: Vector3, b: Vector3, off: number, random = Math.random): void {
	const n = out.length - 1;
	out[0].copy(a);
	out[n].copy(b);
	for (let step = n; step > 1; step /= 2, off *= 0.64)
		for (let i = 0; i < n; i += step) {
			const p = out[i + step / 2].lerpVectors(out[i], out[i + step], 0.5);
			p.x += (random() - 0.5) * 2 * off;
			p.y += (random() - 0.5) * 0.8 * off;
			p.z += (random() - 0.5) * 2 * off;
		}
}

/** Lightning: jagged and forked, in three flat bands of light with hard edges, in one draw. */
export class Bolts {
	readonly mesh: Mesh<BufferGeometry, ShaderMaterial>;
	private readonly all: Bolt[] = Array.from({ length: MOST }, () => ({ from: new Vector3(), to: new Vector3(), wide: 0, forks: false, t: 0, beat: 0, beats: 0 }));
	private readonly trunk = Array.from({ length: TRUNK + 1 }, () => new Vector3());
	private readonly fork = Array.from({ length: FORK + 1 }, () => new Vector3());
	private readonly creep = Array.from({ length: CREEP + 1 }, () => new Vector3());
	private readonly end = new Vector3();
	private next = 0;

	constructor() {
		const g = new BufferGeometry();
		const corners = MOST * EACH * 4;
		for (const [name, n] of [['position', 3], ['aTo', 3], ['aSide', 2], ['aMuch', 2]] as const) g.setAttribute(name, new BufferAttribute(new Float32Array(corners * n), n));
		const side = g.getAttribute('aSide');
		const index = new Uint16Array(MOST * EACH * 6);
		for (let s = 0; s < MOST * EACH; s++) {
			[[-1, 0], [1, 0], [-1, 1], [1, 1]].forEach(([x, y], k) => side.setXY(s * 4 + k, x, y));
			index.set([0, 1, 2, 2, 1, 3].map((k) => s * 4 + k), s * 6);
		}
		g.setIndex(new BufferAttribute(index, 1));
		const look = new ShaderMaterial({
			...over,
			side: 2,
			uniforms: { uHigh: { value: 360 }, uFogRange: shared.uFogRange, uCore: { value: new Vector3(...STORM[0]) }, uMid: { value: new Vector3(...STORM[1]) }, uOuter: { value: new Vector3(...STORM[2]) } },
			vertexShader: /* glsl */ `
attribute vec3 aTo;
attribute vec2 aSide;
attribute vec2 aMuch;
uniform float uHigh;
uniform vec2 uFogRange;
varying float vSide;
varying float vMuch;
void main() {
	vec3 a = (viewMatrix * vec4(position, 1.0)).xyz, b = (viewMatrix * vec4(aTo, 1.0)).xyz;
	vec3 at = mix(a, b, aSide.y);
	vec3 along = b - a;
	vec3 across = normalize(cross(along, at) + vec3(1e-6, 0.0, 0.0));
	// Its heart is never under a pixel wide, nor does one right before the eye fill the view.
	float wide = aMuch.x > 0.0 ? max(min(aMuch.x, 0.022 * length(at)), 4.0 * max(0.1, -at.z) / (projectionMatrix[1][1] * uHigh)) : 0.0;
	at += across * aSide.x * wide + normalize(along + vec3(0.0, 1e-6, 0.0)) * (aSide.y - 0.5) * wide * 0.5;
	vSide = aSide.x;
	vMuch = aMuch.y * (1.0 - 0.6 * smoothstep(uFogRange.x + 8.0, uFogRange.y + 8.0, -at.z));
	gl_Position = projectionMatrix * vec4(at, 1.0);
}`,
			fragmentShader: /* glsl */ `
uniform vec3 uCore;
uniform vec3 uMid;
uniform vec3 uOuter;
varying float vSide;
varying float vMuch;
void main() {
	float off = abs(vSide);
	if (off < 0.36) gl_FragColor = vec4(mix(uMid, uCore, vMuch), vMuch);
	else if (off < 0.66) gl_FragColor = vec4(uMid * 0.75, 0.35) * vMuch;
	else gl_FragColor = vec4(uOuter * 0.55, 0.0) * vMuch;
}`,
		});
		this.mesh = new Mesh(g, look);
		this.mesh.frustumCulled = false;
		this.mesh.visible = false;
	}

	/** One goes from one place to another, `wide` metres across its light, for so many beats. */
	strike(from: Vector3, to: Vector3, wide: number, forks = true, beats = BEATS.length): void {
		const n = this.next++ % MOST;
		const b = this.all[n];
		b.from.copy(from);
		b.to.copy(to);
		Object.assign(b, { wide, forks, t: 0, beat: 0, beats });
		this.shape(n);
	}

	private line(n: number, points: Vector3[], wide: number, much: number): number {
		const g = this.mesh.geometry;
		const [p, to, m] = [g.getAttribute('position'), g.getAttribute('aTo'), g.getAttribute('aMuch')];
		for (let i = 1; i < points.length; i++, n++)
			for (let k = n * 4; k < n * 4 + 4; k++) {
				const [a, b] = [points[i - 1], points[i]];
				p.setXYZ(k, a.x, a.y, a.z);
				to.setXYZ(k, b.x, b.y, b.z);
				m.setXY(k, wide, much);
			}
		return n;
	}

	private shape(n: number): void {
		const { creep, end, fork, trunk } = this;
		const { beat, beats, forks, from, to, wide } = this.all[n];
		const m = this.mesh.geometry.getAttribute('aMuch');
		for (let k = n * EACH * 4; k < (n + 1) * EACH * 4; k++) m.setXY(k, 0, 0);
		for (const name of ['position', 'aTo', 'aMuch']) this.mesh.geometry.getAttribute(name).needsUpdate = true;
		if (beat >= beats) return;
		const long = from.distanceTo(to);
		const much = BEATS[beat % BEATS.length];
		jagged(trunk, from, to, Math.min(ASIDE, long * 0.13));
		let s = this.line(n * EACH, trunk, wide, much);
		if (!forks) return;
		for (let i = 0; i < FORKS; i++) {
			const root = trunk[Math.floor(TRUNK * (0.12 + 0.65 * Math.random()))];
			const reach = Math.min(LONGEST, long * (0.12 + 0.2 * Math.random()));
			end.set(any(), -0.35 - 0.4 * Math.random(), any()).setLength(reach).add(root);
			jagged(fork, root, end, reach * 0.16);
			s = this.line(s, fork, wide * 0.5, much * 0.8);
		}
		for (let i = 0; i < CREEPS; i++) {
			const a = ((i + Math.random()) / CREEPS) * Math.PI * 2;
			const reach = 0.4 + 0.7 * Math.random();
			end.set(to.x + Math.sin(a) * reach, to.y + 0.05, to.z + Math.cos(a) * reach);
			jagged(creep, to, end, reach * 0.2);
			for (const p of creep) p.y = Math.max(to.y + 0.03, p.y);
			s = this.line(s, creep, wide * 0.4, much * 0.8);
		}
	}

	/** `high` is how many pixels high the picture is. */
	update(dt: number, high: number): void {
		this.mesh.material.uniforms.uHigh.value = high;
		let live = false;
		this.all.forEach((b, n) => {
			if (b.beat >= b.beats) return;
			b.t += dt;
			const beat = Math.floor(b.t / KEEPS);
			if (beat !== b.beat) {
				b.beat = beat;
				this.shape(n);
			}
			live ||= beat < b.beats;
		});
		this.mesh.visible = live;
	}
}
