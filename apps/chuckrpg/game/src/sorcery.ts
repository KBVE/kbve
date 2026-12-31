import { AddEquation, BufferAttribute, BufferGeometry, CustomBlending, CylinderGeometry, DoubleSide, Mesh, OneFactor, OneMinusSrcAlphaFactor, PlaneGeometry, Points, ShaderMaterial, Vector3, ZeroFactor } from 'three';
import { noise } from './fire';
import { scene as shared } from './psx';
import { spelldb } from './rows';

export const SPELLS = ['blood-spike', 'fireball', 'mending-light', 'frost-nova', 'ice-shard', 'lightning-bolt', 'heal', 'holy-shield', 'summon-minion', 'venom-bolt', 'ignite', 'barrier', 'whirlwind', 'cleave', 'rally', 'enrage', 'raise-dead', 'bone-spear', 'corpse-burst', 'dark-mending', 'dismiss'] as const;
export type Spell = (typeof SPELLS)[number];
/** Those with a file of their own in `spells`, by way of `book.ts`. */
export type Written = Exclude<Spell, 'blood-spike' | 'fireball' | 'mending-light' | 'frost-nova'>;

const { fireball, 'frost-nova': nova } = spelldb;
/** What the game reads of a spell's row. */
interface Row {
	mana_cost?: number;
	cast_time_ms?: number;
	cooldown_ms?: number;
}
const each = (of: (row: Row) => number) => Object.fromEntries(SPELLS.map((s) => [s, of(spelldb[s] as Row)])) as Record<Spell, number>;
/** What a spell takes of the mana there is; what a body does of itself takes none. */
export const COSTS = each((r) => r.mana_cost ?? 0);
/** How long the hand itself takes to come out, in seconds: no spell is let go sooner. */
const REACHES = 0.28;
/** How long each takes to gather, in seconds. */
export const GATHERS = each((r) => Math.max(REACHES, (r.cast_time_ms ?? 0) / 1000));
/** How long each must rest before it is cast again, in seconds. */
export const RESTS = each((r) => (r.cooldown_ms ?? 0) / 1000);
/** How little of a fireball can be thrown: less than this goes out in the hand. */
export const LEAST = 0.3;
/** What a sword's blow is worth of a spell's power, and how much of a fireball's lands at once and not in burning. */
export const BLOW = 4;
const LANDS = 0.5;

/** What a fireball gathered so far does: blows to whom it meets and to each beside it, how long it burns them, in seconds, and what it costs. */
export function blast(gathered: number): { worth: number; splash: number; burns: number; cost: number } {
	const worth = (fireball.power / BLOW) * LANDS * gathered;
	return { worth, splash: worth * fireball.splash.share, burns: (fireball.burn_ms / 1000) * gathered, cost: fireball.mana_cost * gathered };
}

/** What the cold does: how far round it reaches, in metres, how many blows it is worth, and how long it holds them, in seconds. */
export const COLD = { reach: nova.radius, worth: nova.power / BLOW, holds: nova.duration_ms / 1000 };

/** Light laid over the scene: what alpha it leaves tells `Shade` where not to darken. */
export const over = {
	transparent: true,
	depthWrite: false,
	blending: CustomBlending,
	blendEquation: AddEquation,
	blendSrc: OneFactor,
	blendDst: OneMinusSrcAlphaFactor,
	blendSrcAlpha: ZeroFactor,
	blendDstAlpha: OneMinusSrcAlphaFactor,
} as const;

export const FIRE = [[1, 0.72, 0.3], [1, 0.3, 0.02], [0.55, 0.05, 0]] as const;
export const ICE = [[0.85, 0.96, 1], [0.35, 0.68, 1], [0.06, 0.2, 0.5]] as const;
export const STORM = [[0.95, 0.95, 1], [0.55, 0.6, 1], [0.2, 0.12, 0.6]] as const;
export const VENOM = [[0.85, 1, 0.5], [0.35, 0.85, 0.12], [0.06, 0.3, 0.02]] as const;
export const EARTH = [[1, 0.88, 0.6], [0.72, 0.5, 0.22], [0.28, 0.16, 0.06]] as const;
export const ARCANE = [[0.95, 0.85, 1], [0.66, 0.38, 1], [0.24, 0.08, 0.5]] as const;
export const WIND = [[0.95, 1, 0.97], [0.6, 0.82, 0.76], [0.18, 0.32, 0.3]] as const;
export const BLOOD = [[1, 0.5, 0.4], [0.85, 0.08, 0.06], [0.3, 0.01, 0.02]] as const;
export const HOLY = [[1, 0.95, 0.75], [1, 0.72, 0.28], [0.5, 0.26, 0.04]] as const;
export const SHADOW = [[0.72, 1, 0.84], [0.06, 0.62, 0.42], [0, 0.14, 0.13]] as const;
/** Three shades of light, from the heart of it out. */
export type Shades = readonly (readonly [number, number, number])[];
/** How far a ball's tail reaches, in its radii. */
const TAIL = 4.5;

/** A ball of fire, looked through step by step: its mesh's scale is its radius. With `uAge` over 0 it bursts, and is gone at 1. */
export class Orb {
	readonly mesh: Mesh<PlaneGeometry, ShaderMaterial>;

	constructor([core, mid, outer]: Shades) {
		const look = new ShaderMaterial({
			...over,
			uniforms: { uFogRange: shared.uFogRange, uNow: shared.uNow, uNoise: { value: noise() }, uTail: { value: new Vector3() }, uAge: { value: 0 }, uCore: { value: new Vector3(...core) }, uMid: { value: new Vector3(...mid) }, uOuter: { value: new Vector3(...outer) } },
			vertexShader: /* glsl */ `
uniform vec2 uFogRange;
varying vec3 vEye;
varying vec3 vAt;
varying float vClear;
const float WIDE = ${(TAIL + 1.5).toFixed(1)};
void main() {
	vec3 middle = modelMatrix[3].xyz;
	float big = length(modelMatrix[0].xyz);
	vec3 eye = cameraPosition - middle;
	float far = length(eye);
	vec3 to = eye / far;
	vec3 side = normalize(vec3(to.z, 0.0, -to.x) + vec3(1e-5, 0.0, 0.0));
	vAt = (side * position.x + cross(to, side) * position.y) * WIDE;
	vEye = eye / big;
	// Nearer and as much smaller, so that a wall it bursts on does not cut it in two.
	float off = min(big, far * 0.5);
	vec4 view = viewMatrix * vec4(middle + to * off + vAt * big * (1.0 - off / far), 1.0);
	vClear = 1.0 - smoothstep(uFogRange.x + 4.0, uFogRange.y + 3.0, -view.z);
	gl_Position = projectionMatrix * view;
}`,
			fragmentShader: /* glsl */ `
precision highp sampler3D;
uniform sampler3D uNoise;
uniform float uNow;
uniform float uAge;
uniform vec3 uTail;
uniform vec3 uCore;
uniform vec3 uMid;
uniform vec3 uOuter;
varying vec3 vEye;
varying vec3 vAt;
varying float vClear;
const int STEPS = 18;
void main() {
	vec3 way = normalize(vAt - vEye);
	float tail = length(uTail);
	vec3 back = tail > 0.01 ? uTail / tail : vec3(0.0, 1.0, 0.0);
	// The ball and its tail lie in a sphere about the middle of both.
	vec3 from = vEye - back * tail * 0.5;
	float reach = 1.55 + tail * 0.5;
	float b = dot(from, way), c = dot(from, from) - reach * reach;
	float d = b * b - c;
	if (d <= 0.0) discard;
	d = sqrt(d);
	float near = max(0.0, -b - d), far = -b + d;
	if (far <= near) discard;
	float step_ = (far - near) / float(STEPS);
	float start = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
	vec3 color = vec3(0.0);
	float alpha = 0.0;
	for (int i = 0; i < STEPS; i++) {
		vec3 p = vEye + way * (near + (float(i) + start) * step_);
		float along = tail > 0.01 ? max(0.0, dot(p, back)) : 0.0;
		// What trails behind it is drawn out and narrows.
		float t = along / (1.0 + tail);
		vec3 q = p - back * (along - t);
		float r = length(q) + t * 0.55;
		vec3 at = p * 0.21 - back * uNow * (0.35 + tail * 0.35) + uNow * 0.07;
		float eaten = texture(uNoise, at).r * 0.7 + texture(uNoise, at * 2.7).r * 0.3 - 0.5;
		float edge = smoothstep(1.5, uAge > 0.0 ? 0.8 : 1.15, r);
		r += eaten * (0.7 + t);
		float thick = smoothstep(1.0, 0.35, r);
		if (uAge > 0.0) thick = smoothstep(1.0, 0.7, r) * smoothstep(uAge * 1.5 - 0.3, uAge * 1.5 + 0.1, r + eaten * 1.6) * (1.0 - smoothstep(0.5, 1.0, uAge));
		thick *= edge;
		if (thick <= 0.0) continue;
		float heat = uAge > 0.0 ? thick * (1.0 - uAge * 0.85) : thick * (1.0 - t * 0.6);
		vec3 tint = mix(mix(uOuter, uMid, smoothstep(0.05, 0.4, heat)), uCore, smoothstep(0.45, 0.85, heat));
		float part = (1.0 - exp(-thick * step_ * mix(5.0, 2.2, step(1e-4, uAge)))) * (1.0 - alpha);
		color += tint * part;
		alpha += part;
	}
	color = 1.0 - exp(-color * 3.2);
	float halo = uAge > 0.0 ? 0.0 : pow(max(0.0, 1.0 - length(vAt) / 2.6), 3.0) * 0.55;
	gl_FragColor = vec4(color + uMid * halo * (1.0 - alpha), alpha) * vClear;
}`,
		});
		this.mesh = new Mesh(new PlaneGeometry(2, 2), look);
		this.mesh.frustumCulled = false;
		this.mesh.visible = false;
	}

	/** Shows it `r` metres in radius, its tail toward `tail` for as many of its radii as that is long. */
	at(place: Vector3, r: number, tail?: Vector3, age = 0): void {
		this.mesh.visible = r > 1e-3 && age < 1;
		this.mesh.position.copy(place);
		this.mesh.scale.setScalar(Math.max(1e-3, r));
		const { uTail, uAge } = this.mesh.material.uniforms;
		if (tail) uTail.value.copy(tail).clampLength(0, TAIL);
		else uTail.value.set(0, 0, 0);
		uAge.value = age;
	}
}

const MOTES = 220;

interface Mote {
	at: Vector3;
	speed: Vector3;
	left: number;
	long: number;
	size: number;
	falls: number;
	tint: readonly [number, number, number];
}

/** Sparks and motes of light, each a square of a few pixels. */
export class Motes {
	readonly mesh: Points<BufferGeometry, ShaderMaterial>;
	private readonly all: Mote[] = Array.from({ length: MOTES }, () => ({ at: new Vector3(), speed: new Vector3(), left: 0, long: 1, size: 0, falls: 0, tint: [1, 1, 1] }));
	private next = 0;

	constructor() {
		const g = new BufferGeometry();
		for (const [name, n] of [['position', 3], ['color', 3], ['size', 1]] as const) g.setAttribute(name, new BufferAttribute(new Float32Array(MOTES * n), n));
		const look = new ShaderMaterial({
			...over,
			uniforms: { uHigh: { value: 360 }, uFogRange: shared.uFogRange },
			vertexShader: /* glsl */ `
attribute vec3 color;
attribute float size;
uniform float uHigh;
uniform vec2 uFogRange;
varying vec3 vTint;
void main() {
	vec4 view = viewMatrix * vec4(position, 1.0);
	vTint = color * (1.0 - smoothstep(uFogRange.x + 4.0, uFogRange.y + 3.0, -view.z));
	gl_Position = size > 0.0 ? projectionMatrix * view : vec4(2.0, 2.0, 2.0, 1.0);
	// Right before the eye it would be a tile and not a spark.
	gl_PointSize = clamp(size * projectionMatrix[1][1] * uHigh * 0.5 / gl_Position.w, 1.0, uHigh * 0.014);
}`,
			fragmentShader: /* glsl */ `
varying vec3 vTint;
void main() {
	gl_FragColor = vec4(vTint, 0.0);
}`,
		});
		this.mesh = new Points(g, look);
		this.mesh.frustumCulled = false;
		this.mesh.visible = false;
	}

	add(at: Vector3, speed: Vector3, long: number, size: number, tint: readonly [number, number, number], falls = 0): void {
		const m = this.all[this.next++ % MOTES];
		m.at.copy(at);
		m.speed.copy(speed);
		Object.assign(m, { left: long, long, size, falls, tint });
	}

	/** Lets `n` go every way from `at`, thrown on by `way`. */
	burst(at: Vector3, way: Vector3, n: number, fast: number): void {
		const any = () => (Math.random() - 0.5) * 2 * fast;
		for (let i = 0; i < n; i++) this.add(at, new Vector3(any(), any() + fast * 0.4, any()).add(way), 0.35 + Math.random() * 0.7, 0.012 + Math.random() * 0.02, FIRE[Math.random() < 0.4 ? 0 : 1], 7);
	}

	update(dt: number, high: number): void {
		this.mesh.visible = this.all.some((m) => m.left > 0);
		if (!this.mesh.visible) return;
		this.mesh.material.uniforms.uHigh.value = high;
		const [p, c, s] = ['position', 'color', 'size'].map((name) => this.mesh.geometry.getAttribute(name) as BufferAttribute);
		this.all.forEach((m, i) => {
			if (m.left > 0) {
				m.left -= dt;
				m.speed.y -= m.falls * dt;
				m.at.addScaledVector(m.speed, dt);
			}
			const much = Math.max(0, m.left / m.long);
			p.setXYZ(i, m.at.x, m.at.y, m.at.z);
			c.setXYZ(i, m.tint[0] * much, m.tint[1] * much, m.tint[2] * much);
			s.setX(i, m.left > 0 ? m.size : 0);
		});
		for (const a of [p, c, s]) a.needsUpdate = true;
	}
}

/** How wide the ring under one who mends is, and how high the light stands, in metres. */
const RING = 1.3;
const STANDS = 2.4;

/** The light one who mends stands in: a ring on the floor, and what rises from it. `uMuch` is how far it has gathered, and `uDone` how long ago it filled, 0 to 1. */
export class Halo {
	readonly ring: Mesh<PlaneGeometry, ShaderMaterial>;
	readonly column: Mesh<CylinderGeometry, ShaderMaterial>;
	private readonly uniforms = { uNow: shared.uNow, uNoise: { value: noise() }, uMuch: { value: 0 }, uDone: { value: 0 } };

	constructor() {
		const vertexShader = /* glsl */ `
varying vec2 vUv;
void main() {
	vUv = uv;
	gl_Position = projectionMatrix * viewMatrix * modelMatrix * vec4(position, 1.0);
}`;
		const look = (fragmentShader: string) => new ShaderMaterial({ ...over, side: DoubleSide, uniforms: this.uniforms, vertexShader, fragmentShader });
		this.ring = new Mesh(new PlaneGeometry(RING * 3, RING * 3).rotateX(-Math.PI / 2), look(/* glsl */ `
uniform float uNow;
uniform float uMuch;
uniform float uDone;
varying vec2 vUv;
float line(float r, float at, float wide) { return smoothstep(wide, 0.0, abs(r - at)); }
void main() {
	vec2 p = (vUv - 0.5) * 3.0;
	float r = length(p);
	float turn = atan(p.y, p.x) / 6.2831853 + 0.5;
	float drawn = smoothstep(0.0, 0.03, uMuch * 1.03 - turn);
	float light = line(r, 1.0, 0.035) * drawn + line(r, 0.8, 0.02) * drawn * 0.7;
	// Strokes between the two rings, as of letters, that turn slowly.
	float n = 18.0, cell = turn * n + uNow * 0.35;
	float id = mod(floor(cell), n), in_ = fract(cell);
	float bar = step(abs(in_ - 0.5), 0.07) + step(abs(in_ - 0.5), 0.26) * step(abs(r - (0.84 + 0.12 * fract(id * 0.618))), 0.012);
	light += min(1.0, bar) * step(0.82, r) * step(r, 0.98) * drawn * 0.8;
	float six = abs(fract((turn - uNow * 0.03) * 6.0) - 0.5);
	light += smoothstep(0.03, 0.0, abs(r * cos(six * 1.0472) - 0.62)) * uMuch * 0.6;
	light += 0.28 * uMuch * smoothstep(1.1, 0.0, r);
	// Filled, it runs out over the floor.
	light = light * (1.0 - uDone) + line(r, 0.4 + uDone * 1.05, 0.12) * (1.0 - uDone) * step(0.001, uDone) * 1.4;
	gl_FragColor = vec4(mix(vec3(1.0, 0.62, 0.2), vec3(1.0, 0.92, 0.7), light * 0.6) * light, 0.0);
}`));
		this.column = new Mesh(new CylinderGeometry(RING * 0.8, RING, STANDS, 28, 1, true).translate(0, STANDS / 2, 0), look(/* glsl */ `
precision highp sampler3D;
uniform sampler3D uNoise;
uniform float uNow;
uniform float uMuch;
uniform float uDone;
varying vec2 vUv;
void main() {
	float a = vUv.x * 6.2831853;
	vec3 at = vec3(cos(a) * 0.9, vUv.y * 0.12 - uNow * 0.16, sin(a) * 0.9);
	float streak = smoothstep(0.52, 0.8, texture(uNoise, at).r);
	float high = uMuch * 0.75 + uDone * 0.6;
	float light = (streak * 0.5 + 0.07) * smoothstep(high, high * 0.2, vUv.y) * smoothstep(0.0, 0.04, vUv.y) * uMuch * (1.0 - uDone);
	gl_FragColor = vec4(vec3(1.0, 0.74, 0.34) * light, 0.0);
}`));
		for (const m of [this.ring, this.column]) {
			m.frustumCulled = false;
			m.visible = false;
		}
	}

	at(foot: Vector3, much: number, done = 0): void {
		this.ring.visible = this.column.visible = much > 0 && done < 1;
		this.uniforms.uMuch.value = much;
		this.uniforms.uDone.value = done;
		this.ring.position.copy(foot).y += 0.04;
		this.column.position.copy(foot);
	}
}
