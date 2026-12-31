// Ported from Small Magic 2.2.1 src/fx.js (MIT, © 2026 Patch); see apps/chuckrpg/THIRD-PARTY.md.
import { DataTexture, DoubleSide, DynamicDrawUsage, Float32BufferAttribute, InstancedBufferAttribute, InstancedBufferGeometry, Mesh, NearestFilter, RGFormat, ShaderMaterial, type Vector3 } from 'three';
import { scene as shared } from './psx';
import { RUNES, drawn } from './runes';
import { over } from './sorcery';

/** In the order the shader has them. */
const KINDS = ['flame', 'spark', 'smoke', 'star', 'leaf', 'streak', 'glow', 'rune'] as const;
export type Card = (typeof KINDS)[number];

/** How many pictures the sheet has each way, and how many pixels one is. Runes fill its first rows, then come flames and smoke, one picture to each eighth of their life. */
const SHEET = 8;
const CELL = 32;
const ROWS = { flame: 4, smoke: 5, small: 6, streak: 7 } as const;

const hash = (x: number, y: number) => {
	const n = Math.sin(x * 127.1 + y * 311.7) * 43758.5453;
	return n - Math.floor(n);
};
function grain(x: number, y: number): number {
	const [i, j] = [Math.floor(x), Math.floor(y)];
	const [u, v] = [x - i, y - j].map((f) => f * f * (3 - 2 * f));
	const row = (dj: number) => hash(i, j + dj) + (hash(i + 1, j + dj) - hash(i, j + dj)) * u;
	return row(0) + (row(1) - row(0)) * v;
}
const ease = (from: number, to: number, x: number) => {
	const t = Math.min(1, Math.max(0, (x - from) / (to - from)));
	return t * t * (3 - 2 * t);
};

/** How bright each pixel of the sheet is and how much it covers, 0 to 255 each, the bottom row first. */
export function pictures(): Uint8Array {
	const side = SHEET * CELL;
	const out = new Uint8Array(side * side * 2);
	/** Draws one picture; `of` is given places from -1 to 1. */
	const draw = (column: number, row: number, of: (x: number, y: number) => readonly [bright: number, covers: number]) => {
		for (let y = 0; y < CELL; y++)
			for (let x = 0; x < CELL; x++) {
				const [bright, covers] = of(((x + 0.5) / CELL) * 2 - 1, ((y + 0.5) / CELL) * 2 - 1);
				out.set([bright, covers].map((v) => 255 * Math.min(1, Math.max(0, v))), ((row * CELL + y) * side + column * CELL + x) * 2);
			}
	};
	const ink = drawn(CELL);
	for (let k = 0; k < RUNES.across * RUNES.down; k++) {
		const [column, row] = [k % RUNES.across, RUNES.down - 1 - Math.floor(k / RUNES.across)];
		draw(column, row, (x, y) => {
			const [px, py] = [x, y].map((v) => Math.floor(((v + 1) / 2) * CELL));
			const on = ink[(row * CELL + py) * RUNES.across * CELL + column * CELL + px] > 0.3 ? 1 : 0;
			return [on, on];
		});
	}
	for (let n = 0; n < SHEET; n++) {
		const life = (n + 0.5) / SHEET;
		draw(n, ROWS.flame, (x, y) => {
			const torn = grain(x * 2.1 + 9, y * 2.1 + 9 - life * 2.2) * 0.6 + grain(x * 4.6 + 3, y * 4.6 + 3 - life * 3.6) * 0.4;
			const deep = 1.05 - Math.hypot(x * (1 + Math.max(0, y) * 0.9), y) - (torn - 0.3) * (0.55 + life * 0.8) - life * 0.45;
			return deep > 0.03 ? [Math.ceil(Math.min(1, 0.1 + deep * 1.75 * (1 - life * 0.4)) * 6) / 6, 1] : [0, 0];
		});
		draw(n, ROWS.smoke, (x, y) => {
			const torn = grain(x * 1.9 + 5, y * 1.9 + 5 - life * 0.7) * 0.6 + grain(x * 4.3 + 1, y * 4.3 + 1) * 0.4;
			const thick = 1 - ease(0.45 - life * 0.3, 0.95, Math.hypot(x, y) + (torn - 0.5) * (0.6 + life * 0.7));
			return [Math.round((0.35 + 0.5 * ease(-0.6, 0.8, y + torn - 0.5)) * 4) / 4, thick < 0.15 ? 0 : Math.ceil(thick * 3) / 3];
		});
	}
	draw(0, ROWS.small, (x, y) => {
		const r = Math.hypot(x, y);
		return r < 0.95 ? [r < 0.5 ? 1 : 0.5, 1] : [0, 0];
	});
	for (let n = 0; n < 3; n++)
		draw(1 + n, ROWS.small, (x, y) => {
			const [a, b] = [Math.abs(x), Math.abs(y)];
			const long = 1 - n * 0.3;
			const arm = Math.min(a, b) < 0.13 && Math.max(a, b) < long;
			const heart = a + b < 0.5 * long;
			return heart || arm ? [heart ? 1 : 1 - Math.max(a, b) * 0.6, 1] : [0, 0];
		});
	for (let n = 0; n < 3; n++)
		draw(4 + n, ROWS.small, (x, y) => {
			const on = Math.abs(x) < (1 - y * y) * [0.62, 0.36, 0.14][n];
			return on ? [Math.abs(x) < 0.12 ? 0.55 : 0.9 - 0.15 * n, 1] : [0, 0];
		});
	draw(7, ROWS.small, (x, y) => {
		const light = Math.max(0, 1 - Math.hypot(x, y)) ** 1.8;
		return [Math.round(light * 10) / 10, light];
	});
	for (let n = 0; n < SHEET; n++)
		draw(n, ROWS.streak, (x, y) => {
			const on = Math.abs(x - Math.sin(y * 2.6 + n * 5) * 0.62 * (1 - y * y)) < 0.14 && Math.abs(y) < 0.94;
			return on ? [Math.round((1 - Math.abs(y)) ** 0.7 * 4) / 4, 1] : [0, 0];
		});
	return out;
}

let made: DataTexture | null = null;
function sheet(): DataTexture {
	if (made) return made;
	made = new DataTexture(pictures(), SHEET * CELL, SHEET * CELL, RGFormat);
	made.magFilter = made.minFilter = NearestFilter;
	made.needsUpdate = true;
	return made;
}

const vertexShader = /* glsl */ `
attribute vec4 aAt;
attribute vec4 aLife;
attribute vec4 aTint;
attribute vec3 aSpeed;
uniform vec2 uFogRange;
uniform vec3 uAmbient;
varying vec2 vUv;
varying vec4 vTint;
varying float vKind;
flat varying vec2 vCell;
void main() {
	float life = aLife.x, seed = aLife.y, kind = aLife.z, turn = aLife.w;
	vec2 c = position.xy;
	float half_ = aAt.w * 0.5;
	vec4 view = viewMatrix * vec4(aAt.xyz, 1.0);
	float shown = sin(clamp(life, 0.0, 1.0) * 3.14159);
	vCell = vec2(mod(floor(seed * 32.0), 8.0), 3.0 - floor(seed * 4.0));
	if (kind < 0.5) {
		vCell = vec2(min(7.0, floor(life * 8.0)), ${ROWS.flame}.0);
		shown = 1.0;
	} else if (kind < 1.5) {
		vCell = vec2(0.0, ${ROWS.small}.0);
		shown = 1.0 - life * life;
	} else if (kind < 2.5) {
		vCell = vec2(min(7.0, floor(life * 8.0)), ${ROWS.smoke}.0);
		shown = smoothstep(0.0, 0.1, life) * (1.0 - smoothstep(0.4, 1.0, life));
	} else if (kind < 3.5) vCell = vec2(1.0 + min(2.0, floor(abs(life - 0.4) * 5.0)), ${ROWS.small}.0);
	else if (kind < 4.5) {
		vCell = vec2(4.0 + floor(abs(sin(life * 9.0 + seed * 20.0)) * 2.99), ${ROWS.small}.0);
		shown = 1.0 - smoothstep(0.8, 1.0, life);
	} else if (kind < 5.5) vCell = vec2(floor(seed * 8.0), ${ROWS.streak}.0);
	else if (kind < 6.5) vCell = vec2(7.0, ${ROWS.small}.0);
	// Right before the eye one would be all there is to see.
	if (kind < 4.5 || kind > 5.5) half_ = min(half_, -view.z * (kind > 0.5 && kind < 1.5 ? 0.012 : 0.13));
	vUv = c * 0.5 + 0.5;
	if (kind > 4.5 && kind < 5.5) {
		vec3 along = normalize(aSpeed + vec3(0.0, 1e-4, 0.0));
		vec3 side = normalize(cross(along, cameraPosition - aAt.xyz) + vec3(1e-5, 0.0, 0.0));
		view = viewMatrix * vec4(aAt.xyz + (along * c.y + side * c.x * 0.22) * half_, 1.0);
		// So long a line is a ribbon from near by.
		shown *= smoothstep(0.6, 1.4, -view.z);
	} else if (kind > 0.5 && kind < 1.5) {
		vec2 way = (viewMatrix * vec4(aSpeed, 0.0)).xy;
		float fast = length(way);
		way = fast > 1e-4 ? way / fast : vec2(0.0, 1.0);
		view.xy += (way * c.y * (1.0 + min(fast * 0.25, 4.0)) + vec2(-way.y, way.x) * c.x) * half_;
	} else {
		if (kind < 2.5 && fract(seed * 7.0) > 0.5) vUv.x = 1.0 - vUv.x;
		if (kind < 0.5) c *= vec2(0.8, 1.25);
		view.xy += vec2(cos(turn) * c.x - sin(turn) * c.y, sin(turn) * c.x + cos(turn) * c.y) * half_;
	}
	vKind = kind;
	vTint = aTint;
	if (kind > 1.5 && kind < 2.5 || kind > 3.5 && kind < 4.5) vTint.rgb *= uAmbient * 1.5 + 0.12;
	vTint.a *= shown * (1.0 - smoothstep(uFogRange.x + 4.0, uFogRange.y + 3.0, -view.z)) * smoothstep(0.15, 0.4, -view.z);
	gl_Position = projectionMatrix * view;
}`;
const fragmentShader = /* glsl */ `
uniform sampler2D uSheet;
varying vec2 vUv;
varying vec4 vTint;
varying float vKind;
flat varying vec2 vCell;
void main() {
	vec2 of = texture2D(uSheet, (vCell + clamp(vUv, 0.001, 0.999)) / ${SHEET}.0).rg;
	float much = of.g * vTint.a;
	if (much < 0.01) discard;
	if (vKind < 0.5) {
		vec3 fire = mix(vTint.rgb * vTint.rgb * 0.6, vTint.rgb, smoothstep(0.0, 0.35, of.r));
		fire = mix(fire, mix(vTint.rgb, vec3(1.0, 0.94, 0.62), 0.55), smoothstep(0.35, 0.65, of.r));
		fire = mix(fire, vec3(1.0, 0.97, 0.84), smoothstep(0.7, 1.1, of.r));
		gl_FragColor = vec4(fire * much, much * 0.8);
	} else if (vKind > 1.5 && vKind < 2.5 || vKind > 3.5 && vKind < 4.5) gl_FragColor = vec4(vTint.rgb * of.r * much, much);
	// By day light that only added to the grass would hardly be seen.
	else gl_FragColor = vec4(vTint.rgb * of.r * vTint.a, vKind > 5.5 && vKind < 6.5 ? 0.0 : much * 0.4);
}`;

/** What may be said of one that is added. */
export interface Goes {
	/** How fast it falls ever faster, in metres a second each second, and how much of its speed the air takes, as a share each second. */
	falls?: number;
	drag?: number;
	/** How large it is at its end, of what it was. */
	grows?: number;
	/** How much of it there is, 0 to 1. */
	much?: number;
	/** How it is turned, and how fast it turns, in radians. */
	turn?: number;
	spin?: number;
}

/** A whirl that takes what is within `range` of its foot round it, out to its wall and up. All in metres and seconds. */
export interface Whirl {
	at: Vector3;
	high: number;
	/** How far off its wall is at the foot and at the top. */
	foot: number;
	top: number;
	range: number;
	spin: number;
	lift: number;
	grip: number;
}

/** Draws the speed `v[a..]` of what is at `p[a..]` into a whirl, if that reaches there. */
export function whirl(w: Whirl, p: Float32Array, v: Float32Array, a: number, dt: number): void {
	const h = (p[a + 1] - w.at.y) / w.high;
	const [dx, dz] = [p[a] - w.at.x, p[a + 2] - w.at.z];
	const r = Math.hypot(dx, dz) || 1e-3;
	if (h <= -0.05 || h >= 1 || r >= w.range) return;
	const wall = w.foot + (w.top - w.foot) * Math.max(0, h) ** 1.8;
	const near = 1 - r / w.range;
	const g = Math.min(1, w.grip * dt * (0.25 + near));
	const out = Math.max(-8, Math.min(8, (wall * 1.05 - r) * 1.6));
	const round = w.spin * (0.45 + 0.55 * near);
	v[a] += ((-dz / r) * round + (dx / r) * out - v[a]) * g;
	v[a + 1] += (w.lift * (0.35 + near) - v[a + 1]) * g;
	v[a + 2] += ((dx / r) * round + (dz / r) * out - v[a + 2]) * g;
}

/** Numbers kept of each: its place, speed, how long it has been and is to be, its size and what that comes to, tint and how much, turn and spin, fall, drag, kind and seed. */
const OF = 20;

/** Flames, sparks, smoke, stars, leaves, streaks, glows and runes: small pictures that face the eye, in one draw. */
export class Cards {
	readonly mesh: Mesh<InstancedBufferGeometry, ShaderMaterial>;
	readonly whirls: Whirl[] = [];
	/** How many there are now. */
	count = 0;
	private readonly all: Float32Array;
	private readonly p = new Float32Array(3);
	private readonly v = new Float32Array(3);
	private readonly given: InstancedBufferAttribute[];

	constructor(private readonly most = 240) {
		this.all = new Float32Array(most * OF);
		const g = new InstancedBufferGeometry();
		g.setAttribute('position', new Float32BufferAttribute([-1, -1, 0, 1, -1, 0, 1, 1, 0, -1, 1, 0], 3));
		g.setIndex([0, 1, 2, 0, 2, 3]);
		this.given = ([['aAt', 4], ['aLife', 4], ['aTint', 4], ['aSpeed', 3]] as const).map(([name, n]) => {
			const a = new InstancedBufferAttribute(new Float32Array(most * n), n);
			a.setUsage(DynamicDrawUsage);
			g.setAttribute(name, a);
			return a;
		});
		g.instanceCount = 0;
		this.mesh = new Mesh(g, new ShaderMaterial({ ...over, side: DoubleSide, uniforms: { uSheet: { value: sheet() }, uFogRange: shared.uFogRange, uAmbient: shared.uAmbient }, vertexShader, fragmentShader }));
		this.mesh.frustumCulled = false;
		this.mesh.visible = false;
		this.mesh.renderOrder = 3;
	}

	/** Lets one go from `at` for `long` seconds, `size` metres across; a streak is that long. When there are too many it is not seen. */
	add(kind: Card, at: Vector3, speed: Vector3, long: number, size: number, tint: readonly [number, number, number], { falls = 0, drag = 0, grows = 1, much = 1, turn = kind === 'rune' ? 0 : (Math.random() - 0.5) * 0.6, spin = 0 }: Goes = {}): void {
		if (this.count >= this.most) return;
		this.all.set([at.x, at.y, at.z, speed.x, speed.y, speed.z, 0, long, size, size * grows, tint[0], tint[1], tint[2], much, turn, spin, falls, drag, KINDS.indexOf(kind), Math.random()], this.count++ * OF);
	}

	update(dt: number): void {
		const { all, given, p, v } = this;
		const [at, life, tint, speed] = given.map((a) => a.array);
		for (let n = 0; n < this.count; ) {
			const k = n * OF;
			all[k + 6] += dt;
			if (all[k + 6] >= all[k + 7]) {
				const last = --this.count * OF;
				all.copyWithin(k, last, last + OF);
				continue;
			}
			const slows = Math.exp(-all[k + 17] * dt);
			for (let i = 0; i < 3; i++) [p[i], v[i]] = [all[k + i], all[k + 3 + i]];
			for (const w of this.whirls) whirl(w, p, v, 0, dt);
			for (let i = 0; i < 3; i++) {
				all[k + 3 + i] = v[i] * slows - (i === 1 ? all[k + 16] * dt : 0);
				all[k + i] += all[k + 3 + i] * dt;
				at[n * 4 + i] = all[k + i];
				speed[n * 3 + i] = all[k + 3 + i];
			}
			all[k + 14] += all[k + 15] * dt;
			const gone = all[k + 6] / all[k + 7];
			at[n * 4 + 3] = all[k + 8] + (all[k + 9] - all[k + 8]) * gone;
			life[n * 4] = gone;
			life[n * 4 + 1] = all[k + 19];
			life[n * 4 + 2] = all[k + 18];
			life[n * 4 + 3] = all[k + 14];
			for (let i = 0; i < 4; i++) tint[n * 4 + i] = all[k + 10 + i];
			n++;
		}
		this.mesh.geometry.instanceCount = this.count;
		this.mesh.visible = this.count > 0;
		if (!this.count) return;
		for (const a of given) {
			a.clearUpdateRanges();
			a.addUpdateRange(0, this.count * a.itemSize);
			a.needsUpdate = true;
		}
	}

	dispose(): void {
		this.mesh.geometry.dispose();
		this.mesh.material.dispose();
	}
}
