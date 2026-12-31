// Marks that spells leave on the ground: scorch where fire lands, rime where ice shatters.
import { DoubleSide, DynamicDrawUsage, Float32BufferAttribute, InstancedBufferAttribute, InstancedBufferGeometry, Mesh, ShaderMaterial, Vector3 } from 'three';
import { THROUGH, nearer } from './circle';
import { noise } from './fire';
import type { Game } from './game';
import { LAMPS, scene as shared } from './psx';
import { over } from './sorcery';

/** What a spell asks to be marked: how far out from `at`, in metres, on what faces `normal` or else on the ground below, and in how many seconds. */
export interface Blot {
	kind: 'scorch' | 'rime';
	at: Vector3;
	r: number;
	normal?: Vector3;
	waits?: number;
}

/** How many there can be at once. Past it the oldest go. */
const MOST = 72;
/** How long each stays, in seconds. */
const STAYS = { scorch: 24, rime: 7 };
/** How far below what is to be marked the ground may be, in metres, and how deep water may be that is. */
const BELOW = 1.7;
const WET = 0.04;

const vertexShader = /* glsl */ `
attribute vec4 aAt;
attribute vec4 aU;
attribute vec4 aV;
uniform float uNow;
uniform float uThrough;
uniform vec3 uAmbient;
uniform vec4 uLamps[${LAMPS}];
uniform vec3 uLampColors[${LAMPS}];
uniform vec2 uFogRange;
varying vec2 vOn;
varying vec3 vLight;
varying float vThere;
varying float vClear;
flat varying float vR;
flat varying float vRime;
flat varying float vSeed;
${nearer}
void main() {
	vR = aAt.w;
	vOn = position.xy * vR;
	vec3 at = aAt.xyz + aU.xyz * vOn.x + aV.xyz * vOn.y;
	vec3 n = cross(aU.xyz, aV.xyz);
	vRime = step(aV.w, 0.0);
	vSeed = fract(aU.w * 7.31);
	float since = uNow - aU.w;
	vThere = smoothstep(0.0, 0.12, since) * (1.0 - smoothstep(0.55, 1.0, since / abs(aV.w)));
	vLight = uAmbient;
	for (int i = 0; i < ${LAMPS}; i++) {
		vec3 to = uLamps[i].xyz - at;
		float far = length(to);
		float near = max(0.0, 1.0 - far / max(uLamps[i].w, 1e-3));
		vLight += uLampColors[i] * near * near * max(0.0, dot(n, to / max(far, 1e-3)));
	}
	vec4 view = viewMatrix * vec4(at, 1.0);
	vClear = 1.0 - smoothstep(uFogRange.x, uFogRange.y, -view.z);
	gl_Position = vThere > 0.0 ? projectionMatrix * view : vec4(2.0, 2.0, 2.0, 1.0);
	if (vThere > 0.0) gl_Position.z = nearer(view, uThrough);
}`;
const fragmentShader = /* glsl */ `
precision highp sampler3D;
uniform sampler3D uNoise;
varying vec2 vOn;
varying vec3 vLight;
varying float vThere;
varying float vClear;
flat varying float vRime;
flat varying float vSeed;
flat varying float vR;
void main() {
	vec2 on = (floor(vOn / 0.028) + 0.5) * 0.028;
	float r = length(on) / vR;
	float grain = textureLod(uNoise, vec3(on * 0.55, vSeed), 0.0).r, fine = textureLod(uNoise, vec3(on * 2.3, vSeed + 0.3), 0.0).g;
	float left = 1.0 - vThere;
	if (vRime > 0.5) {
		float ray = pow(abs(cos(atan(on.y, on.x) * 4.0 + grain * 7.0)), 3.0) * 0.4;
		float thick = 1.0 - smoothstep(0.3, 0.75, r - ray + (fine - 0.5) * 0.5) - left * 1.1;
		if (thick < 0.1 || fine + thick * 0.8 < 0.68) discard;
		float much = floor(0.3 + min(thick, 0.8) * 4.0) / 4.0 * 0.75 * vClear;
		gl_FragColor = vec4(mix(vec3(0.42, 0.6, 0.74), vec3(0.74, 0.87, 0.95), floor(clamp(thick + (fine - 0.5) * 1.5, 0.0, 1.0) * 3.0) / 3.0) * min(vLight + 0.05, 1.0) * much, much);
	} else {
		float thick = 1.0 - smoothstep(0.25, 0.95, r + (grain - 0.5) * 0.9) - left * 0.9;
		if (thick < 0.1 + (fine - 0.5) * 0.5) discard;
		float much = floor(clamp(thick, 0.2, 0.85) * 4.0 + 0.5) / 4.0 * 0.92 * vClear;
		gl_FragColor = vec4(vec3(0.045, 0.035, 0.03) * vLight * much, much);
	}
}`;

const [N, U, V] = [new Vector3(), new Vector3(), new Vector3()];

/** Marks lying on the ground or against a wall, in one draw. */
export class Blots {
	readonly mesh: Mesh<InstancedBufferGeometry, ShaderMaterial>;
	private next = 0;
	/** When the last of them is gone. */
	private until = 0;

	constructor() {
		const g = new InstancedBufferGeometry();
		g.setAttribute('position', new Float32BufferAttribute([-1, -1, 0, 1, -1, 0, 1, 1, 0, -1, 1, 0], 3));
		g.setIndex([0, 1, 2, 0, 2, 3]);
		for (const name of ['aAt', 'aU', 'aV']) g.setAttribute(name, new InstancedBufferAttribute(new Float32Array(MOST * 4).fill(-1e3), 4).setUsage(DynamicDrawUsage));
		g.instanceCount = MOST;
		this.mesh = new Mesh(g, new ShaderMaterial({ ...over, side: DoubleSide, uniforms: { uNoise: { value: noise() }, uNow: shared.uNow, uThrough: { value: 0 }, uAmbient: shared.uAmbient, uLamps: shared.uLamps, uLampColors: shared.uLampColors, uFogRange: shared.uFogRange }, vertexShader, fragmentShader }));
		this.mesh.frustumCulled = false;
		this.mesh.visible = false;
	}

	/** Marks what lies at `at` and faces `normal`, `r` metres every way, from `from` on, in seconds. */
	lay(kind: Blot['kind'], at: Vector3, normal: Vector3, r: number, from: number): void {
		N.copy(normal).normalize();
		U.set(Math.random() - 0.5, Math.random() - 0.5, Math.random() - 0.5).cross(N).normalize();
		V.crossVectors(N, U);
		const n = this.next++ % MOST;
		const [a, u, v] = ['aAt', 'aU', 'aV'].map((name) => this.mesh.geometry.getAttribute(name) as InstancedBufferAttribute);
		a.setXYZW(n, at.x + N.x * 0.02, at.y + N.y * 0.02, at.z + N.z * 0.02, r);
		u.setXYZW(n, U.x, U.y, U.z, from);
		v.setXYZW(n, V.x, V.y, V.z, STAYS[kind] * (kind === 'rime' ? -1 : 1));
		for (const one of [a, u, v]) one.needsUpdate = true;
		this.until = Math.max(this.until, from + STAYS[kind]);
	}

	clear(): void {
		this.until = 0;
		const u = this.mesh.geometry.getAttribute('aU') as InstancedBufferAttribute;
		for (let n = 0; n < MOST; n++) u.setW(n, -1e3);
		u.needsUpdate = true;
	}

	show(now: number, outside: boolean): void {
		this.mesh.visible = now < this.until;
		this.mesh.material.uniforms.uThrough.value = outside ? THROUGH.grass : THROUGH.floor;
	}
}

/** Where a mark comes to lie on the ground under `at`, and which way that faces; null where it is too far down or under water. */
export function under(level: Pick<Game['ground'], 'ground' | 'wade'>, at: Vector3): { at: Vector3; normal: Vector3 } | null {
	const high = (dx: number, dz: number) => level.ground({ x: at.x + dx, z: at.z + dz }, 0.02, at.y);
	const y = high(0, 0);
	if (at.y - y > BELOW || (level.wade?.(at) ?? 0) > WET) return null;
	const normal = new Vector3(high(-0.25, 0) - high(0.25, 0), 0.5, high(0, -0.25) - high(0, 0.25)).normalize();
	// At the edge of a step it lies flat on what is under its middle.
	return { at: new Vector3(at.x, y, at.z), normal: normal.y > 0.7 ? normal : new Vector3(0, 1, 0) };
}

/** Marks what `game.blots` asks for. All of it is gone where the player goes from one place to another. */
export function blotting(game: Game): (now: number) => void {
	const all = new Blots();
	game.stage.world.add(all.mesh);
	game.self.push(all.mesh);
	game.later.push(all.mesh);
	let place = game.outside;
	return (now) => {
		if (place !== game.outside) {
			place = game.outside;
			all.clear();
		}
		for (const { kind, at, r, normal, waits = 0 } of game.blots.splice(0)) {
			const on = normal ? { at, normal } : under(game.ground, at);
			if (on) all.lay(kind, on.at, on.normal, r, now + waits);
		}
		all.show(now, place);
	};
}
