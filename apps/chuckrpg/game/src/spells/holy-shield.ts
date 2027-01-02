import { BufferAttribute, BufferGeometry, DoubleSide, Mesh, ShaderMaterial, Vector3 } from 'three';
import type { Caster, Look, Page, Shine } from '../book';
import { lasts } from '../clock';
import { Enemy, type Game } from '../game';
import type { Ward } from '../health';
import { scene as shared } from '../psx';
import { spelldb, statusdb } from '../rows';
import { HOLY, Motes, over } from '../sorcery';
import { laid, share, there, whence, type Laid } from './laid';

const { duration_ms, mend, power, range } = spelldb['holy-shield'];
/** How long it holds, in seconds. */
export const HOLDS = lasts(duration_ms);
/** How long its plates take to close in, and to be gone from before the player's own eyes, and how long one that is struck is lit, in seconds. */
const CLOSES = 0.7;
const SEEN = 1.6;
const FLARES = 0.45;
const FADES = 0.8;
const PLATES = 3;
/** How many wards of one caster's are seen at once. */
const MOST = 3;
/** The least a blow that is softened still does. */
const LEAST = 1;
/** The worst venom it turns away: a second level's, `WARDED_AGAINST` of rareicon_world, over its whole course. */
const WEAK = (2 * statusdb.poison.ticks * statusdb.poison.hurt_tenths_per_level) / 10;
const NAME = 'holy-shield';

/** Has every blow land softer by `power`. */
export class Shelter implements Ward {
	hits = 0;
	readonly venom = WEAK;
	readonly way = new Vector3();
	private readonly long: number;

	constructor(
		private readonly power: number,
		public left: number,
		private readonly from: () => Vector3 = () => new Vector3(0, 0, -1),
	) {
		this.long = left;
	}

	softens(harm: number): number {
		if (harm <= 0) return harm;
		this.hits++;
		this.way.copy(this.from());
		return Math.max(Math.min(harm, LEAST), harm - this.power);
	}

	share(): number {
		return Math.max(0, this.left / this.long);
	}
}

/** Three small shields of light that go round someone. */
class Plates {
	readonly mesh: Mesh<BufferGeometry, ShaderMaterial>;
	readonly uniforms = { uNow: shared.uNow, uFogRange: shared.uFogRange, uMiddle: { value: new Vector3() }, uOut: { value: 1 }, uMuch: { value: 0 }, uHit: { value: new Vector3() } };

	constructor() {
		const g = new BufferGeometry();
		const at: number[] = [];
		for (let i = 0; i < PLATES; i++) for (const [x, y] of [[-1, -1], [1, -1], [1, 1], [-1, -1], [1, 1], [-1, 1]]) at.push(x, y, i);
		g.setAttribute('position', new BufferAttribute(new Float32Array(at), 3));
		this.mesh = new Mesh(
			g,
			new ShaderMaterial({
				...over,
				side: DoubleSide,
				uniforms: this.uniforms,
				vertexShader: /* glsl */ `
uniform float uNow;
uniform vec2 uFogRange;
uniform vec3 uMiddle;
uniform float uOut;
uniform vec3 uHit;
varying vec2 vOn;
varying float vLit;
varying float vClear;
void main() {
	// Struck, the first of them is where the blow came from.
	bool met = position.z < 0.5 && uHit.y > 0.0;
	float a = met ? uHit.x : position.z * ${((Math.PI * 2) / PLATES).toFixed(5)} + uNow * 0.8 + uOut * 3.0;
	vec3 out_ = vec3(cos(a), 0.0, sin(a));
	vec3 side = vec3(-out_.z, 0.0, out_.x);
	vec3 at = uMiddle + out_ * uOut + side * position.x * 0.17 + vec3(0.0, position.y * 0.23 + (met ? 0.0 : 0.05 * sin(uNow * 1.7 + position.z * 2.0)), 0.0);
	vec4 view = viewMatrix * vec4(at, 1.0);
	vOn = position.xy;
	vLit = met ? uHit.y : 0.0;
	vClear = 1.0 - smoothstep(uFogRange.x + 4.0, uFogRange.y + 3.0, -view.z);
	gl_Position = projectionMatrix * view;
}`,
				fragmentShader: /* glsl */ `
uniform float uNow;
uniform float uMuch;
varying vec2 vOn;
varying float vLit;
varying float vClear;
// How far within the edge of a shield, flat above and pointed below.
float within(vec2 p) {
	float wide = p.y > 0.1 ? 0.92 : 0.92 * sqrt(max(0.0, 1.0 - pow((0.1 - p.y) / 1.06, 2.0)));
	return min(wide - abs(p.x), 0.94 - p.y - 0.1 * abs(p.x));
}
void main() {
	float d = within(vOn);
	if (d < 0.0) discard;
	float px = max(fwidth(vOn.x), 0.02);
	float edge = step(d, max(0.13, px * 1.1));
	float arm = max(0.1, px * 0.6);
	float cross_ = max(step(abs(vOn.x), arm) * step(-0.6, vOn.y) * step(vOn.y, 0.7), step(abs(vOn.y - 0.22), arm * 0.8) * step(abs(vOn.x), 0.56));
	// A gleam goes over it now and then.
	float gleam = step(abs(fract(uNow * 0.35 + (vOn.x + vOn.y) * 0.16) - 0.5), 0.035);
	float much = uMuch + vLit;
	float light = (edge * 0.8 + cross_ * 0.75 + 0.13 + gleam * 0.35) * much;
	if (light < 0.02) discard;
	vec3 tint = mix(vec3(${HOLY[1].join()}), vec3(${HOLY[0].join()}), clamp(edge + cross_ + vLit * 0.5, 0.0, 1.0));
	gl_FragColor = vec4(tint * light, min(0.45, light * 0.4)) * vClear;
}`,
			}),
		);
		this.mesh.frustumCulled = this.mesh.visible = false;
		this.mesh.renderOrder = 3;
	}
}

/** One ward that is seen, on whom, and since when, in seconds; `ends` is how far it has gone. */
interface Seen {
	on: Laid;
	t: number;
	ends: number;
	hits: number;
	flares: number;
}

class HolyShield implements Look {
	readonly meshes;
	private readonly plates = Array.from({ length: MOST }, () => new Plates());
	private readonly all: (Seen | null)[] = Array.from({ length: MOST }, () => null);
	private readonly motes = new Motes();
	private readonly foot = new Vector3();

	constructor(private readonly game: Game) {
		this.meshes = [...this.plates.map((p) => p.mesh), this.motes.mesh];
	}

	looses(by: Caster): void {
		const on = laid(this.game, range, by);
		const { all, motes } = this;
		const same = all.findIndex((s) => s && s.on.who === on.who && s.on.at === on.at);
		const free = all.findIndex((s) => !s);
		const oldest = all.reduce((best, s, i) => ((s?.t ?? 0) > (all[best]?.t ?? 0) ? i : best), 0);
		all[same >= 0 ? same : free >= 0 ? free : oldest] = { on, t: 0, ends: 0, hits: 0, flares: 0 };
		const foot = this.stands(on, by);
		const r = this.own(on, by) ? 0.95 : 0.5;
		for (let i = 0; i < 40; i++) {
			const a = Math.random() * Math.PI * 2;
			motes.add(new Vector3(foot.x + Math.cos(a) * r, foot.y + 1.2 + Math.random() * 1.2, foot.z + Math.sin(a) * r), new Vector3(-Math.sin(a) * 0.5, -0.5 - Math.random() * 0.8, Math.cos(a) * 0.5), 0.6 + 0.7 * Math.random(), 0.008 + 0.01 * Math.random(), HOLY[i % 3 ? 1 : 0]);
		}
	}

	/** Whether it is about the player's own eyes. */
	private own = ({ who }: Laid, by: Caster) => who === 'me' || (who === 'caster' && by.own);

	private stands(on: Laid, by: Caster): Vector3 {
		const { feet } = this.game;
		return on.at ? this.foot.copy(on.at) : this.own(on, by) ? this.foot.set(feet.x, feet.y, feet.z) : this.foot.copy(by.foot);
	}

	/** Whether it still holds, as far as this page knows. */
	private holds(s: Seen, by: Caster): boolean {
		const { life } = this.game;
		if (this.own(s.on, by)) {
			const ward = life.wards.get(NAME) as Shelter | undefined;
			// It is laid a moment after it is seen.
			if (!ward) return s.t === 0;
			if (ward.hits > s.hits && s.t > 0) [s.flares, this.uniforms(s).uHit.value.x] = [1, Math.atan2(ward.way.z, ward.way.x)];
			s.hits = ward.hits;
			return true;
		}
		if (!there(this.game, s.on)) return false;
		return s.on.who === 'ally' ? s.t === 0 || Enemy[s.on.e!].lent.armour.left > 0 : s.t < HOLDS;
	}

	private uniforms(s: Seen) {
		return this.plates[this.all.indexOf(s)].uniforms;
	}

	show(dt: number, _: number, by: Caster, __: number, high: number): Shine | null {
		const { all, motes, plates } = this;
		motes.update(dt, high);
		let shines: Shine | null = null;
		all.forEach((s, i) => {
			const { mesh, uniforms } = plates[i];
			mesh.visible = false;
			if (!s) return;
			if (s.ends || !this.holds(s, by)) s.ends += dt / FADES + 1e-4;
			if (s.ends >= 1) return void (all[i] = null);
			s.t += dt;
			s.flares = Math.max(0, s.flares - dt / FLARES);
			const own = this.own(s.on, by);
			const foot = this.stands(s.on, by);
			const shut = Math.min(1, s.t / CLOSES);
			const opens = Math.max(0, 1 - s.t / SEEN);
			uniforms.uMiddle.value.copy(foot).y += own ? 1.42 : 1.12;
			uniforms.uOut.value = (own ? 0.95 : 0.58) + 0.9 * (1 - shut) ** 3;
			uniforms.uMuch.value = (own ? Math.min(1, opens * 2) : 0.62 + 0.38 * opens) * shut * (1 - s.ends);
			uniforms.uHit.value.y = s.flares;
			mesh.visible = uniforms.uMuch.value > 0.01 || s.flares > 0;
			const much = Math.max(1.2 * opens, 0.7 * s.flares);
			if (much > (shines?.much ?? 0.01)) shines = { at: new Vector3(foot.x, foot.y + 1.3, foot.z), reach: 6, tint: HOLY[1], much };
		});
		return shines;
	}

	dispose(): void {
		for (const { geometry, material } of [...this.plates.map((p) => p.mesh), this.motes.mesh]) {
			geometry.dispose();
			material.dispose();
		}
	}
}

/** Puts it on the player, or on one of their allies. */
function shelters(game: Game, { who, e }: Laid, times: number): void {
	const { boons, life, stage } = game;
	if (who === 'ally') {
		Enemy[e!].heal(share(mend * times));
		Object.assign(Enemy[e!].lent.armour, { much: power * times, left: HOLDS });
	} else {
		life.heal(mend * times);
		life.wards.set(NAME, new Shelter(power * times, HOLDS, () => whence(game, stage.camera.position)));
		const venom = boons.ails.get('venom');
		if (venom && life.shuns(venom)) boons.ails.delete('venom');
	}
}

export const holyShield: Page<HolyShield> = {
	fills: true,
	stands: false,
	look: (game) => new HolyShield(game),
	does: (game) => ({
		looses(by) {
			const on = laid(game, range, by);
			if (on.who !== 'other') shelters(game, on, by.power);
		},
	}),
	given(game, by) {
		const on = laid(game, range, by);
		if (on.who === 'me' || on.who === 'ally') shelters(game, on, by.power);
	},
};
