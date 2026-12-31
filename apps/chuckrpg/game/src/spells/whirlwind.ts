// Ported from Small Magic 2.2.1 src/fx.js (MIT, © 2026 Patch); see apps/chuckrpg/THIRD-PARTY.md.
import { BufferAttribute, BufferGeometry, CylinderGeometry, DoubleSide, Mesh, Points, ShaderMaterial, type Vector3 } from 'three';
import type { Caster, Look, Page, Shine } from '../book';
import { noise } from '../fire';
import type { Game } from '../game';
import { scene as shared } from '../psx';
import { spelldb } from '../rows';
import { WIND, over } from '../sorcery';
import { Arc, Round, Sweep, bare, worthOf, yawOf } from './steel';

const { cast_time_ms, every_ms, power, radius } = spelldb.whirlwind;
const WHOLE = Math.PI * 2;
/** How long it goes on, how long it takes to rise and to die down, and how long the hand takes to begin it, in seconds. */
export const LASTS = cast_time_ms / 1000;
const RISES = 0.35;
const FALLS = 0.6;
const BEGINS = 0.3;
/** How long one turn of the blade takes, how long after it begins it first strikes, and how long until it does again, in seconds. */
const TURN = 0.5;
const FIRST = 0.15;
const EVERY = every_ms / 1000;
/** How high the wind goes, in metres, and how much wider it is there. */
const TALL = 2.5;
const FLARES = 1.35;
/** How far off the caster each sheet of wind is, as a share of its reach, and how fast it goes round, in turns a second. */
const SHEETS = [[0.5, 1.1], [0.95, 0.75]] as const;
const DUST = 240;

/** How many times it has struck `t` seconds after it began. */
export const strikes = (t: number): number => (t < FIRST ? 0 : Math.min(Math.floor((t - FIRST) / EVERY) + 1, Math.ceil((LASTS - FIRST) / EVERY)));
/** How much of it there is by then, 0 to 1. */
export const blows = (t: number): number => Math.max(0, Math.min(1, t / RISES, (LASTS + FALLS - t) / FALLS));

/** Wind that goes round whoever stands in it: sheets of streaks, and dust taken round, out to its wall and up. */
class Devil {
	readonly meshes;
	private readonly uniforms = { uNow: shared.uNow, uNoise: { value: noise() }, uFogRange: shared.uFogRange, uMuch: { value: 0 }, uHigh: { value: 360 } };

	constructor() {
		const sheets = SHEETS.map(([wide, fast], i) => new Mesh(new CylinderGeometry(radius * wide * FLARES, radius * wide, TALL, 40, 5, true).translate(0, TALL / 2, 0), new ShaderMaterial({
			...over,
			side: DoubleSide,
			uniforms: this.uniforms,
			vertexShader: /* glsl */ `
uniform vec2 uFogRange;
varying vec2 vAt;
varying float vClear;
void main() {
	vAt = uv;
	vec4 view = modelViewMatrix * vec4(position, 1.0);
	vClear = 1.0 - smoothstep(uFogRange.x + 4.0, uFogRange.y + 3.0, -view.z);
	gl_Position = projectionMatrix * view;
}`,
			fragmentShader: /* glsl */ `
precision highp sampler3D;
uniform sampler3D uNoise;
uniform float uNow;
uniform float uMuch;
varying vec2 vAt;
varying float vClear;
void main() {
	// Streaks climb as they go round; long ones and broken ones, each row at its own pace.
	float climb = vAt.y * 34.0 - vAt.x * 14.0;
	// So that they meet where the sheet closes.
	float row = mod(floor(climb), 14.0);
	float own = fract(sin(row * 91.7 + ${(i * 17.3).toFixed(1)}) * 4375.85);
	float turn = vAt.x - uNow * ${fast.toFixed(2)} * (0.75 + 0.5 * own);
	float long_ = texture(uNoise, vec3(sin(turn * 6.2831853) * 0.34, cos(turn * 6.2831853) * 0.34, row * 0.137 + ${(i * 0.31).toFixed(2)})).r;
	float torn = texture(uNoise, vec3(sin(turn * 6.2831853) * 1.3, cos(turn * 6.2831853) * 1.3, row * 0.21)).r;
	float across = abs(fract(climb) - 0.5) * 2.0;
	float streak = smoothstep(0.6, 0.72, long_ * 0.72 + torn * 0.34 - across * 0.1) * step(own, 0.62);
	// Less of it before the eyes than about the knees.
	float where = smoothstep(0.0, 0.06, vAt.y) * mix(1.0, 0.3, smoothstep(0.3, 0.62, vAt.y)) * smoothstep(1.0, 0.7, vAt.y);
	float light = streak * where * uMuch * vClear * ${i ? '0.62' : '0.42'};
	light = floor(light * 6.0 + 0.5) / 6.0;
	gl_FragColor = vec4(mix(vec3(${WIND[1]}), vec3(${WIND[0]}), light) * light, light * 0.3);
}`,
		})));
		const g = new BufferGeometry();
		g.setAttribute('position', new BufferAttribute(new Float32Array(DUST * 3), 3));
		g.setAttribute('seed', new BufferAttribute(Float32Array.from({ length: DUST * 4 }, Math.random), 4));
		const dust = new Points(g, new ShaderMaterial({
			...over,
			uniforms: this.uniforms,
			vertexShader: /* glsl */ `
attribute vec4 seed;
uniform float uNow;
uniform float uMuch;
uniform float uHigh;
uniform vec2 uFogRange;
varying vec4 vTint;
void main() {
	float h = fract(seed.x + uNow * (0.28 + 0.3 * seed.z));
	// The wall of it leans out as it goes up, and what is near it goes round fastest.
	float wall = mix(0.55, 1.12, pow(h, 1.8)) * (0.72 + 0.4 * seed.w);
	float a = seed.y * 6.2831853 + uNow * 7.0 * (0.45 + 0.55 * seed.z);
	vec3 p = vec3(sin(a) * wall * ${radius.toFixed(2)}, 0.03 + h * h * ${(TALL * 0.8).toFixed(2)}, cos(a) * wall * ${radius.toFixed(2)});
	vec4 view = modelViewMatrix * vec4(p, 1.0);
	float much = uMuch * smoothstep(0.0, 0.08, h) * smoothstep(1.0, 0.6, h) * (1.0 - smoothstep(uFogRange.x + 4.0, uFogRange.y + 3.0, -view.z));
	vec3 tint = seed.w < 0.3 ? vec3(0.55, 0.62, 0.58) : seed.w < 0.75 ? vec3(0.42, 0.36, 0.27) : vec3(0.24, 0.2, 0.15);
	vTint = vec4(tint * much, much * 0.8);
	gl_Position = much > 0.02 ? projectionMatrix * view : vec4(2.0, 2.0, 2.0, 1.0);
	gl_PointSize = clamp((0.02 + 0.035 * seed.w * seed.w) * projectionMatrix[1][1] * uHigh * 0.5 / gl_Position.w, 1.0, uHigh * 0.012);
}`,
			fragmentShader: /* glsl */ `
varying vec4 vTint;
void main() { gl_FragColor = vTint; }`,
		}));
		this.meshes = [...sheets, dust];
		for (const m of this.meshes) {
			m.frustumCulled = false;
			m.visible = false;
		}
	}

	at(foot: Vector3, much: number, high: number): void {
		[this.uniforms.uMuch.value, this.uniforms.uHigh.value] = [much, high];
		for (const m of this.meshes) {
			m.visible = much > 0;
			m.position.copy(foot);
		}
	}

	dispose(): void {
		for (const { geometry, material } of this.meshes) {
			geometry.dispose();
			material.dispose();
		}
	}
}

/** The blade going round and round with the wind it makes. */
class Whirling implements Look {
	readonly meshes;
	private readonly devil = new Devil();
	private readonly arc = new Arc(radius * 0.92);
	private readonly sweep: Sweep;
	private begun: { yaw: number; t: number } | null = null;

	constructor(private readonly game: Game) {
		this.sweep = new Sweep(game);
		this.meshes = [...this.devil.meshes, this.arc.mesh];
	}

	get turned(): number {
		return this.begun && this.begun.t < LASTS ? (this.begun.t / TURN) * WHOLE : 0;
	}

	looses({ way }: Caster): void {
		this.begun = { yaw: yawOf(way), t: 0 };
	}

	/** Has the wind die down. */
	stops(): void {
		if (this.begun) this.begun.t = Math.max(LASTS, this.begun.t);
	}

	show(dt: number, _now: number, by: Caster, much: number, high: number): Shine | null {
		const { arc, begun, devil, sweep } = this;
		if (begun && (begun.t += dt) > LASTS + FALLS) this.begun = null;
		const t = begun?.t ?? 0;
		const [turns, wind] = [t / TURN, begun ? blows(t) : 0];
		devil.at(by.foot, wind, high);
		// It goes with the view, or it would have the sword ahead of its own trail.
		const yaw = by.own ? this.game.me.yaw : (begun?.yaw ?? 0);
		arc.at(by.foot, yaw, turns * WHOLE, Math.min(4.4, turns * WHOLE), begun && t < LASTS + 0.2 ? Math.min(1, t / 0.1, (LASTS + 0.2 - t) / 0.2) * 0.85 : 0, 0.16);
		if (by.own) sweep.update(dt, much, begun && t < LASTS ? turns % 1 : null);
		return wind ? { at: by.foot.clone().setY(by.foot.y + 1), reach: 5, tint: WIND[1], much: wind * 0.55 } : null;
	}

	dispose(): void {
		this.devil.dispose();
		this.arc.dispose();
	}
}

export const whirlwind: Page<Whirling> = {
	fills: true,
	// What the row calls its cast is how long it spins.
	gathers: BEGINS,
	stands: false,
	look: (game) => new Whirling(game),
	does(game, look) {
		const round = new Round(game);
		let t: number | null = null;
		return {
			no: () => bare(game),
			looses: () => void (t = 0),
			update(dt) {
				round.update(dt);
				if (t === null) return;
				const was = strikes(t);
				t += dt;
				if (game.life.dead !== null || game.rides || bare(game)) {
					t = null;
					round.stops();
					return look.stops();
				}
				if (strikes(t) > was) round.begins(radius, worthOf(power, game.pack.edge), TURN);
				if (t >= LASTS) t = null;
			},
		};
	},
};
