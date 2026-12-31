// After Small Magic (patch.gg/blendi/small-magic, by permission of its makers); see apps/chuckrpg/THIRD-PARTY.md.
import { BufferAttribute, BufferGeometry, Mesh, ShaderMaterial, Vector3 } from 'three';
import type { Caster, Look, Page, Shine } from '../book';
import type { Game } from '../game';
import { scene as shared } from '../psx';
import { spelldb } from '../rows';
import { EARTH, Motes, over } from '../sorcery';
import { Arc, Round, Sweep, bare, worthOf, yawOf } from './steel';

const { power, radius } = spelldb.cleave;
const WHOLE = Math.PI * 2;
/** How long the blade takes to go all the way round, how long its light and the dust it raises are seen after, in seconds. */
const TURN = 0.42;
const FADES = 0.3;
const DUST = 0.6;
/** How far the arc dips, in metres. */
const DIPS = 0.3;
/** How far past the ring the dust runs, as a share of it, and how far over the floor all of it lies, in metres. */
const REACH = 1.35;
const LIFT = 0.05;
/** How much nearer than it is it is taken to be among grass, in metres. */
const GRASS = 0.9;
const SPOKES = 40;
const BANDS = 7;
/** How far they go before it is laid over the floor again, in metres. */
const MOVES = 0.05;

/** Where the blade is `t` seconds after it is let go, 0 to 1 of its way: it is quickest in the middle. */
export function swung(t: number): number {
	const k = Math.min(1, Math.max(0, t / TURN));
	return k * k * (3 - 2 * k) * 0.6 + k * 0.4;
}

/** The ring on the floor that a blow will reach to, laid over it as it lies there: `uFill` is how far the wind-up has got, and `uGone` how long since the blow, 0 to 1. */
class Ring {
	readonly mesh: Mesh<BufferGeometry, ShaderMaterial>;
	private readonly laid = new Vector3(NaN);

	constructor(private readonly game: Game) {
		const g = new BufferGeometry();
		const [on, index]: number[][] = [[0, 0], []];
		for (let b = 1; b <= BANDS; b++) for (let s = 0; s < SPOKES; s++) on.push(...[Math.sin, Math.cos].map((f) => (f((s / SPOKES) * WHOLE) * b * REACH) / BANDS));
		for (let s = 0; s < SPOKES; s++) {
			const n = (s + 1) % SPOKES;
			index.push(0, 1 + s, 1 + n);
			for (let b = 1; b < BANDS; b++) {
				const [i, o] = [1 + (b - 1) * SPOKES, 1 + b * SPOKES];
				index.push(i + s, o + s, i + n, i + n, o + s, o + n);
			}
		}
		g.setAttribute('uv', new BufferAttribute(new Float32Array(on), 2));
		g.setAttribute('position', new BufferAttribute(new Float32Array((on.length / 2) * 3), 3));
		g.setIndex(index);
		this.mesh = new Mesh(g, new ShaderMaterial({
			...over,
			uniforms: { uNow: shared.uNow, uFogRange: shared.uFogRange, uFill: { value: 0 }, uGone: { value: 0 }, uOver: { value: 0 } },
			vertexShader: /* glsl */ `
uniform vec2 uFogRange;
uniform float uOver;
varying vec2 vAt;
varying float vClear;
void main() {
	vAt = uv;
	vec4 view = modelViewMatrix * vec4(position, 1.0);
	vClear = 1.0 - smoothstep(uFogRange.x + 4.0, uFogRange.y + 3.0, -view.z);
	gl_Position = projectionMatrix * view;
	// As if it were nearer, so that it is seen over the grass it lies in.
	vec4 near = projectionMatrix * vec4(view.xy, min(view.z + uOver, -0.1), 1.0);
	gl_Position.z = near.z / near.w * gl_Position.w;
}`,
			fragmentShader: /* glsl */ `
uniform float uNow;
uniform float uFill;
uniform float uGone;
varying vec2 vAt;
varying float vClear;
float line(float d, float at, float wide) { return step(abs(d - at), wide); }
void main() {
	float d = length(vAt);
	float turn = atan(vAt.y, vAt.x) / 6.2831853 + 0.5;
	float light;
	vec3 tint;
	if (uGone > 0.0) {
		// The dust of the blow runs out past the ring.
		float front = 0.25 + 1.1 * (1.0 - pow(1.0 - uGone, 3.0));
		float grain = fract(sin(dot(floor(vec2(turn * 90.0, d * 14.0)), vec2(12.9898, 78.233))) * 43758.5453);
		light = smoothstep(front - 0.34, front, d) * step(d, front) * step(0.35, grain) * pow(1.0 - uGone, 1.5) * 0.7;
		tint = vec3(1.0, 0.78, 0.5);
	} else {
		// The edge is drawn round as it winds up, notched like a blade's rest, and fills from the middle.
		float late = smoothstep(0.7, 1.0, uFill) * (sin(uNow * 26.0) * 0.5 + 0.5);
		float drawn = step(turn, uFill * 1.25);
		float notch = step(0.16, fract(turn * 36.0 + uNow * 0.4));
		light = line(d, 0.975, 0.014) * drawn * (0.75 + 0.25 * late);
		light += line(d, 0.9, 0.022) * drawn * notch * 0.45;
		float front = uFill;
		light += smoothstep(front - 0.2, front, d) * step(d, front) * (0.14 + 0.14 * late);
		light += line(d, front, 0.01) * 0.4;
		light *= step(d, 1.0) * smoothstep(0.0, 0.08, uFill);
		tint = mix(vec3(1.0, 0.42, 0.16), vec3(1.0, 0.8, 0.5), late * 0.6);
	}
	light *= vClear;
	gl_FragColor = vec4(tint * light, light * 0.3);
}`,
		}));
		this.mesh.frustumCulled = false;
		this.mesh.visible = false;
	}

	at(foot: Vector3, fill: number, gone: number): void {
		const { game, laid, mesh } = this;
		mesh.visible = (fill > 0 || gone > 0) && gone < 1;
		if (!mesh.visible) return;
		[mesh.material.uniforms.uFill.value, mesh.material.uniforms.uGone.value] = [fill, gone];
		mesh.material.uniforms.uOver.value = game.outside ? GRASS : 0;
		if (laid.distanceTo(foot) < MOVES) return;
		laid.copy(foot);
		const [on, p] = ['uv', 'position'].map((k) => mesh.geometry.getAttribute(k) as BufferAttribute);
		for (let i = 0; i < on.count; i++) {
			const [x, z] = [foot.x + on.getX(i) * radius, foot.z + on.getY(i) * radius];
			const y = game.ground.ground({ x, z }, 0.05, foot.y + 0.6);
			// Over a drop it goes on level.
			p.setXYZ(i, x, (Math.abs(y - foot.y) > 1.2 ? foot.y : y) + LIFT, z);
		}
		p.needsUpdate = true;
	}

	dispose(): void {
		this.mesh.geometry.dispose();
		this.mesh.material.dispose();
	}
}

/** A ring on the floor while the sword is drawn back, and then one arc of steel all the way round. */
class Cleaving implements Look {
	readonly meshes;
	private readonly ring: Ring;
	private readonly arc = new Arc(radius);
	private readonly motes = new Motes();
	private readonly sweep: Sweep;
	private blow: { foot: Vector3; yaw: number; t: number } | null = null;

	constructor(game: Game) {
		this.ring = new Ring(game);
		this.sweep = new Sweep(game);
		this.meshes = [this.ring.mesh, this.arc.mesh, this.motes.mesh];
	}

	get turned(): number {
		const { blow } = this;
		return blow && blow.t < TURN ? swung(blow.t) * WHOLE : 0;
	}

	looses({ foot, way }: Caster): void {
		this.blow = { foot: foot.clone(), yaw: yawOf(way), t: 0 };
		for (let i = 0; i < 46; i++) {
			const a = Math.random() * WHOLE;
			const out = new Vector3(Math.sin(a), 0, Math.cos(a));
			this.motes.add(foot.clone().addScaledVector(out, radius * (0.4 + 0.5 * Math.random())).setY(foot.y + 0.08), out.multiplyScalar(1.5 + Math.random() * 2).add(new Vector3(-out.z, 0.8 + Math.random() * 1.4, out.x)), 0.4 + Math.random() * 0.5, 0.012 + Math.random() * 0.016, EARTH[i % 2], 5);
		}
	}

	show(dt: number, _now: number, by: Caster, much: number, high: number): Shine | null {
		const { arc, blow, motes, ring, sweep } = this;
		if (blow) blow.t += dt;
		const t = blow?.t ?? 0;
		const swings = blow !== null && t < TURN + FADES;
		if (blow) {
			const gone = swung(t);
			arc.at(by.foot, blow.yaw, gone * WHOLE, 1.6 + gone * 2.6, swings ? 1 - Math.max(0, (t - TURN) / FADES) : 0, DIPS);
			ring.at(blow.foot, 0, Math.min(1, Math.max(0.001, (t - TURN * 0.3) / DUST)));
			if (t > TURN + DUST) this.blow = null;
		} else {
			arc.at(by.foot, 0, 0, 1, 0, 0);
			ring.at(by.foot, much, 0);
		}
		if (by.own) sweep.update(dt, blow ? 0 : much, blow && t < TURN ? swung(t) : null);
		motes.update(dt, high);
		const light = swings ? 1.1 * (1 - t / (TURN + FADES)) : much * 0.45;
		return light > 0 ? { at: by.foot.clone().setY(by.foot.y + 1), reach: 5, tint: blow ? [1, 0.9, 0.75] : [1, 0.5, 0.25], much: light } : null;
	}

	dispose(): void {
		this.ring.dispose();
		this.arc.dispose();
		this.motes.mesh.geometry.dispose();
		this.motes.mesh.material.dispose();
	}
}

export const cleave: Page<Cleaving> = {
	fills: true,
	stands: false,
	look: (game) => new Cleaving(game),
	does(game) {
		const round = new Round(game);
		return {
			no: () => bare(game),
			looses: () => round.begins(radius, worthOf(power, game.pack.edge), TURN),
			update: (dt) => round.update(dt),
		};
	},
};
