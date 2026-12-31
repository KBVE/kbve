import { BufferAttribute, BufferGeometry, DoubleSide, IcosahedronGeometry, Mesh, ShaderMaterial, Vector3 } from 'three';
import type { Caster, Look, Page, Shine } from '../book';
import { Enemy, targets, type Game } from '../game';
import type { Ward } from '../health';
import { scene as shared } from '../psx';
import { spelldb } from '../rows';
import { ARCANE, Motes, over } from '../sorcery';
import { glyph } from './glyph';
import { whence } from './laid';

const { duration_ms, power } = spelldb.barrier;
const HOLDS = duration_ms / 1000;
/** How long it takes to close, to break and to fade, and how long the place it was struck at is seen, in seconds. */
const CLOSES = 0.45;
const BREAKS = 0.75;
const FADES = 0.6;
const RINGS = 0.55;
/** How wide and high it stands about a body, and how far from the player's own eyes, in metres. */
const ABOUT = [0.74, 1.08] as const;
const WITHIN = 0.9;
/** From how near a blow at another player is seen on it, in metres. */
const STRIKES = 2.2;
const NAME = 'barrier';

/** Takes blows in the player's place until `most` points of them are spent. */
export class Skin implements Ward {
	/** How many blows it has met, and the way the last came from. */
	hits = 0;
	readonly way = new Vector3();
	private spent = 0;

	constructor(
		private readonly most: number,
		public left: number,
		private readonly from: () => Vector3 = () => new Vector3(0, 0, -1),
	) {}

	get broken(): boolean {
		return this.spent >= this.most;
	}

	softens(harm: number): number {
		const takes = Math.min(harm, this.most - this.spent);
		this.spent += takes;
		this.hits++;
		this.way.copy(this.from());
		if (this.broken) this.left = 0;
		return harm - takes;
	}

	share(): number {
		return 1 - this.spent / this.most;
	}
}

/** Every facet on its own: its corners, which corner each is, the middle of it, and where on it each corner lies, upright, by how far its sides are from that middle. */
function facets(fine: number): BufferGeometry {
	const g = new IcosahedronGeometry(1, fine).toNonIndexed();
	const p = g.getAttribute('position');
	const n = p.count;
	const [corner, middle, on] = [new Float32Array(n * 3), new Float32Array(n * 4), new Float32Array(n * 2)];
	const up = new Vector3(0, 1, 0);
	for (let i = 0; i < n; i += 3) {
		const all = [0, 1, 2].map((k) => new Vector3().fromBufferAttribute(p, i + k));
		const mid = all[0].clone().add(all[1]).add(all[2]).divideScalar(3);
		const out = mid.clone().normalize();
		const side = up.clone().cross(out).normalize();
		const high = out.clone().cross(side);
		const inner = all[0].clone().add(all[1]).divideScalar(2).distanceTo(mid);
		all.forEach((at, k) => {
			corner[(i + k) * 3 + k] = 1;
			middle.set([mid.x, mid.y, mid.z, i / 3], (i + k) * 4);
			on.set([at.clone().sub(mid).dot(side) / inner, at.clone().sub(mid).dot(high) / inner], (i + k) * 2);
		});
	}
	g.deleteAttribute('normal');
	g.deleteAttribute('uv');
	g.setAttribute('aCorner', new BufferAttribute(corner, 3));
	g.setAttribute('aMiddle', new BufferAttribute(middle, 4));
	g.setAttribute('aOn', new BufferAttribute(on, 2));
	return g;
}

/** The skin of force as it is seen: facets with runes on them, from without all round, from within at the edges of the view. */
export class Shell {
	readonly mesh: Mesh<BufferGeometry, ShaderMaterial>;
	/** As it is seen from without, and from within, where each facet is nearer. */
	readonly shapes = [facets(1), facets(2)];
	readonly uniforms = { uNow: shared.uNow, uFogRange: shared.uFogRange, uUp: { value: 0 }, uLeft: { value: 1 }, uFades: { value: 0 }, uBreaks: { value: 0 }, uWithin: { value: 0 }, uMuch: { value: 1 }, uWay: { value: new Vector3(0, 0, 1) }, uRings: { value: 1 } };

	constructor() {
		const look = new ShaderMaterial({
			...over,
			side: DoubleSide,
			uniforms: this.uniforms,
			vertexShader: /* glsl */ `
attribute vec3 aCorner;
attribute vec4 aMiddle;
attribute vec2 aOn;
uniform vec2 uFogRange;
uniform float uBreaks;
varying vec3 vCorner;
varying vec2 vOn;
varying vec4 vClip;
varying float vClear;
varying float vFaces;
flat varying vec4 vMiddle;
void main() {
	float lot = fract(sin(aMiddle.w * 12.9898) * 43758.5453);
	vec3 out_ = normalize(aMiddle.xyz);
	// Broken, each facet flies off by itself, turning and falling.
	float a = uBreaks * (4.0 + 5.0 * lot);
	vec3 off = position - aMiddle.xyz;
	off = (off * cos(a) + cross(out_, off) * sin(a)) * (1.0 - 0.75 * uBreaks);
	vec3 at = aMiddle.xyz * (1.0 + uBreaks * (0.7 + 1.3 * lot)) + off;
	vec4 world = modelMatrix * vec4(at, 1.0);
	world.y -= uBreaks * uBreaks * (0.5 + lot);
	vec4 view = viewMatrix * world;
	vCorner = aCorner;
	vOn = aOn;
	vMiddle = vec4(out_, aMiddle.w);
	vFaces = abs(dot(normalize(out_ / vec3(length(modelMatrix[0]), length(modelMatrix[1]), length(modelMatrix[2]))), normalize(cameraPosition - world.xyz)));
	vClear = 1.0 - smoothstep(uFogRange.x + 4.0, uFogRange.y + 3.0, -view.z);
	gl_Position = vClip = projectionMatrix * view;
}`,
			fragmentShader: /* glsl */ `
uniform float uNow;
uniform float uUp;
uniform float uLeft;
uniform float uFades;
uniform float uBreaks;
uniform float uWithin;
uniform float uMuch;
uniform vec3 uWay;
uniform float uRings;
varying vec3 vCorner;
varying vec2 vOn;
varying vec4 vClip;
varying float vClear;
varying float vFaces;
flat varying vec4 vMiddle;
${glyph}
void main() {
	float lot = chance(vMiddle.w), high = vMiddle.y * 0.5 + 0.5;
	// It closes from the feet up, and goes facet by facet.
	float shut = smoothstep(high * 0.8, high * 0.8 + 0.2, uUp);
	if (shut <= 0.0 || lot < uFades) discard;
	vec3 wide = fwidth(vCorner);
	vec3 near = vCorner / max(wide, vec3(1e-4));
	float line = 1.0 - step(1.1, min(near.x, min(near.y, near.z)));
	float inner = 1.0 - step(0.06, abs(min(vCorner.x, min(vCorner.y, vCorner.z)) - 0.1));
	float rune = lot > 0.42 ? glyph(vMiddle.w, vOn / 0.62, fwidth(vOn.x) / 0.62) * step(abs(vOn.x), 0.6) * step(abs(vOn.y), 0.66) : 0.0;
	float beat = 0.6 + 0.4 * sin(uNow * 2.3 + lot * 40.0);
	// The more of it is spent the fewer facets are whole.
	float whole = step(lot * 0.85, uLeft);
	float rim = pow(1.0 - vFaces, 2.0);
	float light = line * (0.35 + 0.65 * rim) + (inner * 0.12 + rune * beat * 0.7 + 0.05 + 0.22 * rim) * whole;
	light += (1.0 - shut) * 0.9 * step(0.001, shut);
	float back = gl_FrontFacing == (uWithin > 0.5) ? 0.35 : 1.0;
	light *= back;
	float struck = 0.0;
	if (uRings < 1.0) {
		float off = acos(clamp(dot(vMiddle.xyz, uWay), -1.0, 1.0));
		float front = uRings * 1.9;
		struck = (smoothstep(0.5, 0.0, abs(off - front)) + smoothstep(0.55, 0.2, off) * (1.0 - uRings)) * (1.0 - uRings);
	}
	if (uWithin > 0.5) {
		vec2 at = vClip.xy / vClip.w;
		float edge = smoothstep(0.6, 1.2, length(at));
		light *= edge * 1.1;
		struck *= 0.25 + 0.75 * edge;
	}
	light += struck * (0.18 + line * 1.0 + rune * 1.1);
	light += uBreaks > 0.0 ? (1.0 - uBreaks) * (0.25 + line) : 0.0;
	light *= (1.0 - uBreaks) * uMuch;
	// In steps, as all light here is.
	light = floor(min(light, 1.35) * 9.0 + 0.5) / 9.0;
	if (light <= 0.0) discard;
	vec3 tint = mix(mix(vec3(${ARCANE[2].join()}), vec3(${ARCANE[1].join()}), smoothstep(0.0, 0.45, light)), vec3(${ARCANE[0].join()}), smoothstep(0.6, 1.2, light));
	gl_FragColor = vec4(tint * light, min(0.5, light * 0.35)) * vClear;
}`,
		});
		this.mesh = new Mesh(this.shapes[0], look);
		this.mesh.frustumCulled = this.mesh.visible = false;
		this.mesh.renderOrder = 3;
	}
}

class Barrier implements Look {
	readonly meshes;
	private readonly shell = new Shell();
	private readonly motes = new Motes();
	/** How long it has stood, and how far it has gone, 0 to 1, if it does. */
	private on: { t: number; ends: { broken: boolean; t: number } | null; hits: number; of: Skin | null } | null = null;
	private rings = 1;
	private hurts: number | null = null;
	/** How many blows each foe by another player had struck. */
	private readonly blows = new Map<number, number>();
	private readonly middle = new Vector3();

	constructor(private readonly game: Game) {
		this.meshes = [this.shell.mesh, this.motes.mesh];
	}

	looses({ hurts }: Caster): void {
		this.on = { t: 0, ends: null, hits: 0, of: null };
		this.rings = 1;
		this.hurts = hurts ?? null;
	}

	private struck(way: Vector3): void {
		this.rings = 0;
		this.shell.uniforms.uWay.value.copy(way);
	}

	/** Whether it is over, and by what: the player's own as their page knows it, another's as far as can be told from them. */
	private ends(by: Caster): { broken: boolean } | null {
		const on = this.on!;
		if (by.own) {
			const ward = this.game.life.wards.get(NAME) as Skin | undefined;
			on.of ??= ward ?? null;
			if (!on.of) return { broken: false };
			if (on.of.hits > on.hits) this.struck(on.of.way);
			on.hits = on.of.hits;
			return on.of.broken ? { broken: true } : ward ? null : { broken: false };
		}
		// Nothing hurts them until it is broken.
		if (by.hurts !== undefined && by.hurts !== this.hurts) return { broken: true };
		for (const e of targets(this.game)) {
			const foe = Enemy[e];
			if (!foe || foe.fallen || foe.at.distanceTo(by.foot) > STRIKES || this.blows.get(e) === foe.struck || !foe.edge()) continue;
			this.blows.set(e, foe.struck);
			this.struck(foe.middle.clone().sub(this.middle).normalize());
		}
		return on.t > HOLDS ? { broken: false } : null;
	}

	show(dt: number, _: number, by: Caster, __: number, high: number): Shine | null {
		const { on, motes, shell: { mesh, uniforms } } = this;
		motes.update(dt, high);
		mesh.visible = false;
		if (!on) return null;
		on.t += dt;
		if (by.own) this.middle.copy(this.game.stage.camera.position);
		else this.middle.copy(by.foot).y += 0.96;
		if (!on.ends) {
			const ends = this.ends(by);
			if (ends) {
				on.ends = { ...ends, t: 0 };
				if (ends.broken) this.shatters(by.own);
			}
		} else if ((on.ends.t += dt / (on.ends.broken ? BREAKS : FADES)) >= 1) {
			this.on = null;
			return null;
		}
		this.rings = Math.min(1, this.rings + dt / RINGS);
		mesh.visible = true;
		mesh.geometry = this.shell.shapes[Number(by.own)];
		mesh.position.copy(this.middle);
		if (by.own) mesh.scale.setScalar(WITHIN);
		else mesh.scale.set(ABOUT[0], ABOUT[1], ABOUT[0]);
		const gone = on.ends?.t ?? 0;
		uniforms.uUp.value = Math.min(1, on.t / CLOSES);
		uniforms.uLeft.value = on.of?.share() ?? 1;
		uniforms.uFades.value = on.ends && !on.ends.broken ? Math.max(0.001, gone) : 0;
		uniforms.uBreaks.value = on.ends?.broken ? Math.max(0.001, gone) : 0;
		uniforms.uWithin.value = Number(by.own);
		uniforms.uRings.value = this.rings;
		const light = on.ends?.broken ? 1.5 * (1 - gone) : Math.max(0.9 * Math.max(0, 1 - on.t / 0.8), 0.7 * (1 - this.rings));
		return light > 0.01 ? { at: this.middle, reach: 5, tint: ARCANE[1], much: light } : null;
	}

	private shatters(own: boolean): void {
		const r = own ? WITHIN : ABOUT[0];
		for (let i = 0; i < 60; i++) {
			const way = new Vector3(Math.random() - 0.5, Math.random() - 0.5, Math.random() - 0.5).normalize();
			this.motes.add(this.middle.clone().addScaledVector(way, r), way.multiplyScalar(1 + 2.5 * Math.random()), 0.35 + 0.5 * Math.random(), 0.01 + 0.014 * Math.random(), ARCANE[i % 2], 5);
		}
	}

	dispose(): void {
		for (const of of [...this.shell.shapes, this.shell.mesh.material, this.motes.mesh.geometry, this.motes.mesh.material]) of.dispose();
	}
}

export const barrier: Page<Barrier> = {
	fills: true,
	stands: false,
	look: (game) => new Barrier(game),
	does: (game) => ({
		looses: (by) => void game.life.wards.set(NAME, new Skin(power * by.power, HOLDS, () => whence(game, game.stage.camera.position))),
	}),
};
