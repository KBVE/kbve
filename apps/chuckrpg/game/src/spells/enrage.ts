import { CylinderGeometry, DoubleSide, Mesh, PlaneGeometry, ShaderMaterial, Vector3 } from 'three';
import type { Caster, Look, Page, Shine } from '../book';
import { course } from '../ails';
import { noise } from '../fire';
import { Struck, type Game } from '../game';
import type { Limb } from '../limbs';
import { scene as shared } from '../psx';
import { spelldb } from '../rows';
import { trunk } from '../smite';
import { BLOOD, BLOW, Motes, over } from '../sorcery';

const { duration_ms, power } = spelldb.enrage;
/** How long the fury lasts, in seconds. */
export const LASTS = duration_ms / 1000;
/** How long a wound bleeds after the last blow, and how long from one loss of blood to the next, in seconds. */
export const { long: BLEEDS, every: EVERY } = course('bleed');
/** Less than a whole blow, which would take a limb off. */
const MOST = 0.9;
/** How many drops are seen at each, in cubic metres of blood. */
const DROPS = 3e-5;
/** How quickly it comes and goes, in seconds. */
const COMES = 0.25;
const GOES = 1.2;
/** How long a heartbeat takes at first and at the end, in seconds. */
const BEATS = [0.62, 0.95] as const;
const any = () => Math.random() - 0.5;

/** How much of the fury there is `t` seconds in, 0 to 1. */
export const fury = (t: number): number => Math.max(0, Math.min(1, t / COMES, (LASTS - t) / GOES));

/** How hard the heart beats, 0 to 1, `k` of the way from one beat to the next: twice, the second weaker. */
export function beat(k: number): number {
	const knock = (at: number, much: number) => (k >= at ? much * Math.exp(-(k - at) * 11) * Math.min(1, (k - at) / 0.03) : 0);
	return Math.min(1, knock(0, 1.25) + knock(0.27, 0.8));
}

interface Wound {
	limb: Limb;
	/** How many sword blows it is still worth, how much longer it bleeds, and until it next tells, in seconds. */
	owed: number;
	left: number;
	next: number;
}

/** The wounds that bleed, by whom they are on. */
export class Bleeding<T extends object> {
	readonly all = new Map<T, Wound>();

	/** Another blow on someone: it adds what it is worth, and all of it bleeds from there. */
	opens(on: T, limb: Limb, worth: number): void {
		const had = this.all.get(on);
		this.all.set(on, { limb, owed: (had?.owed ?? 0) + worth, left: BLEEDS, next: had?.next ?? EVERY });
	}

	/** `drips` is told each loss of blood, and says whether that one still bleeds. */
	update(dt: number, drips: (on: T, limb: Limb, worth: number) => boolean): void {
		for (const [on, w] of this.all) {
			w.left -= dt;
			if ((w.next -= dt) > 0) continue;
			w.next += EVERY;
			const worth = Math.min(MOST, w.owed / (Math.max(0, Math.round(w.left / EVERY)) + 1));
			w.owed -= worth;
			if (!drips(on, w.limb, worth) || w.owed < 1e-6) this.all.delete(on);
		}
	}
}

/** Red that closes in from the edges of the player's own view, and beats. */
function closing(uniforms: ShaderMaterial['uniforms']): Mesh<PlaneGeometry, ShaderMaterial> {
	const mesh = new Mesh(new PlaneGeometry(2, 2), new ShaderMaterial({
		...over,
		depthTest: false,
		uniforms,
		vertexShader: /* glsl */ `
varying vec2 vAt;
void main() {
	vAt = position.xy;
	gl_Position = vec4(position.xy, 0.0, 1.0);
}`,
		fragmentShader: /* glsl */ `
precision highp sampler3D;
uniform sampler3D uNoise;
uniform float uNow;
uniform float uMuch;
uniform float uBeat;
varying vec2 vAt;
void main() {
	vec2 p = vAt * vec2(1.0, 0.94);
	float r = pow(pow(abs(p.x), 2.6) + pow(abs(p.y), 2.6), 1.0 / 2.6);
	// Veins of it reach in, further as the heart beats.
	vec2 way = normalize(p + 1e-4);
	float vein = texture(uNoise, vec3(way * 1.1, r * 0.22 - uNow * 0.05)).r * 0.6 + texture(uNoise, vec3(way * 3.1, r * 0.4 - uNow * 0.09)).r * 0.4 - 0.5;
	float edge = r + vein * 0.55 + uBeat * 0.1;
	float deep = smoothstep(0.84, 1.22, edge) * uMuch;
	// In steps, with the odd dots between them that a screen of few colours has.
	float dot_ = fract(dot(floor(gl_FragCoord.xy), vec2(0.5, 0.25))) - 0.375;
	deep = floor(deep * 7.0 + 0.5 + dot_) / 7.0;
	float lit = deep * (0.16 + 0.3 * uBeat);
	gl_FragColor = vec4(vec3(0.75, 0.03, 0.02) * lit, deep * (0.62 + 0.2 * uBeat));
}`,
	}));
	mesh.renderOrder = 50;
	return mesh;
}

/** Red that goes up off somebody like heat. */
function haze(uniforms: ShaderMaterial['uniforms'], wide: number, tall: number): Mesh<CylinderGeometry, ShaderMaterial> {
	return new Mesh(new CylinderGeometry(wide * 0.75, wide, tall, 20, 4, true).translate(0, tall / 2, 0), new ShaderMaterial({
		...over,
		side: DoubleSide,
		uniforms,
		vertexShader: /* glsl */ `
uniform vec2 uFogRange;
varying vec2 vAt;
varying float vClear;
varying float vFace;
void main() {
	vAt = uv;
	vec4 view = modelViewMatrix * vec4(position, 1.0);
	vFace = abs(normalize((modelViewMatrix * vec4(normal, 0.0)).xyz).z);
	vClear = 1.0 - smoothstep(uFogRange.x + 4.0, uFogRange.y + 3.0, -view.z);
	gl_Position = projectionMatrix * view;
}`,
		fragmentShader: /* glsl */ `
precision highp sampler3D;
uniform sampler3D uNoise;
uniform float uNow;
uniform float uMuch;
uniform float uBeat;
varying vec2 vAt;
varying float vClear;
varying float vFace;
void main() {
	float a = vAt.x * 6.2831853;
	vec3 at = vec3(cos(a) * 0.42, vAt.y * 0.5 - uNow * 0.42, sin(a) * 0.42);
	float n = texture(uNoise, at).r * 0.6 + texture(uNoise, at * 2.6 + 0.3).r * 0.4;
	// Tongues that thin out as they go up.
	float body = n - 0.44 - vAt.y * 0.24 + uBeat * 0.05;
	float much = smoothstep(0.0, 0.12, body) * smoothstep(0.0, 0.07, vAt.y) * smoothstep(1.0, 0.75, vAt.y) * smoothstep(0.05, 0.5, vFace) * uMuch * vClear;
	much = floor(much * 4.0 + 0.5) / 4.0;
	vec3 tint = mix(vec3(0.5, 0.015, 0.02), vec3(1.0, 0.2, 0.1), smoothstep(0.1, 0.26, body));
	gl_FragColor = vec4(tint * much * 0.55, much * 0.4);
}`,
	}));
}

class Raging implements Look {
	readonly meshes;
	private readonly uniforms = { uNow: shared.uNow, uNoise: { value: noise() }, uFogRange: shared.uFogRange, uMuch: { value: 0 }, uBeat: { value: 0 } };
	private readonly veil = closing(this.uniforms);
	private readonly haze = haze(this.uniforms, 0.55, 2.15);
	/** The same off each of the player's own hands. */
	private readonly palms = [0, 1].map(() => haze(this.uniforms, 0.075, 0.34));
	private readonly motes = new Motes();
	private t: number | null = null;
	private beats = 0;

	constructor(private readonly game: Game) {
		this.meshes = [this.veil, this.haze, ...this.palms, this.motes.mesh];
		for (const m of [this.veil, this.haze, ...this.palms]) {
			m.frustumCulled = false;
			m.visible = false;
		}
	}

	looses({ foot, own }: Caster): void {
		[this.t, this.beats] = [0, 0];
		if (own) this.game.jolt.x -= 0.02;
		else for (let i = 0; i < 30; i++) this.motes.add(foot.clone().add(new Vector3(any(), 0.3 + Math.random() * 1.3, any())), new Vector3(any() * 3, 0.5 + Math.random(), any() * 3), 0.4 + Math.random() * 0.4, 0.01 + Math.random() * 0.014, BLOOD[1], 1);
	}

	calms(): void {
		if (this.t !== null) this.t = Math.max(this.t, LASTS - GOES);
	}

	/** Red breath off a hand. */
	private breathes(at: Vector3, dt: number): void {
		if (Math.random() < dt * 26) this.motes.add(at.clone().add(new Vector3(any(), any(), any()).multiplyScalar(0.12)), new Vector3(any() * 0.25, 0.35 + Math.random() * 0.4, any() * 0.25), 0.35 + Math.random() * 0.35, 0.005 + Math.random() * 0.007, BLOOD[Math.random() < 0.25 ? 0 : 1]);
	}

	show(dt: number, now: number, { foot, hand, own }: Caster, much: number, high: number): Shine | null {
		const { game, haze, motes, palms, uniforms, veil } = this;
		if (this.t !== null && (this.t += dt) >= LASTS) this.t = null;
		const t = this.t ?? 0;
		const rage = this.t === null ? 0 : fury(t);
		const long = BEATS[0] + ((BEATS[1] - BEATS[0]) * t) / LASTS;
		this.beats = (this.beats + dt / long) % 1;
		[uniforms.uMuch.value, uniforms.uBeat.value] = [Math.max(rage, much * 0.35), beat(this.beats) * rage];
		veil.visible = own && uniforms.uMuch.value > 0;
		haze.visible = !own && rage > 0;
		haze.position.copy(foot);
		const { left, right } = game.hands;
		palms.forEach((m, i) => {
			m.visible = own && rage > 0;
			if (m.visible) (i ? right : left).grip.getWorldPosition(m.position).applyMatrix4(game.stage.camera.matrixWorld);
		});
		if (dt && (rage || much)) {
			if (own) this.breathes(rage && Math.random() < 0.5 ? palms[1].position : hand, dt);
			else for (let i = 0; i < 2; i++) this.breathes(foot.clone().add(new Vector3(any() * 0.9, 0.5 + Math.random() * 1.2, any() * 0.9)), dt);
		}
		motes.update(dt, high);
		return rage ? { at: foot.clone().setY(foot.y + 1.2), reach: 4.5, tint: BLOOD[1], much: rage * (0.35 + 0.5 * uniforms.uBeat.value + 0.03 * Math.sin(now * 31)) } : null;
	}

	dispose(): void {
		for (const { geometry, material } of [this.veil, this.haze, ...this.palms, this.motes.mesh]) {
			geometry.dispose();
			material.dispose();
		}
	}
}

export const enrage: Page<Raging> = {
	fills: true,
	stands: false,
	look: (game) => new Raging(game),
	does(game, look) {
		const bleeding = new Bleeding<(typeof Struck)[number]>();
		let left = 0;
		let strong = 1;
		const opens = (e: number, limb: Limb) => {
			if (Struck[e].bleeds) bleeding.opens(Struck[e], limb, (power / BLOW) * strong);
		};
		return {
			no: () => (game.rage.full ? null : 'news.rage_low'),
			looses(by) {
				strong = by.power;
				left = LASTS;
				game.rage.spends(LASTS);
				game.wounds = opens;
			},
			update(dt) {
				if (left > 0 && (game.life.dead !== null || (left -= dt) <= 0)) {
					left = 0;
					game.wounds = null;
					look.calms();
				}
				bleeding.update(dt, (foe, limb, worth) => {
					const e = Struck.indexOf(foe);
					if (e < 0 || foe.fallen) return false;
					const at = limb.health > 0 ? limb : trunk(e);
					if (!at) return false;
					at.follow();
					const [from, down] = [at.a.clone().lerp(at.b, 0.5), new Vector3(any() * 0.4, -0.4, any() * 0.4)];
					game.spray.shed(from, down, 0.35, DROPS);
					foe.cut(at, worth, down.normalize(), true);
					return !foe.fallen;
				});
			},
		};
	},
};
