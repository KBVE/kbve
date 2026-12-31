import { BufferAttribute, BufferGeometry, DoubleSide, Mesh, ShaderMaterial, Vector3 } from 'three';
import { blend, wielding, type Aim } from '../moves';
import type { Triple } from '../arms';
import { noise } from '../fire';
import { Body, Struck, type Game } from '../game';
import type { Limb } from '../limbs';
import { SWORD } from '../pack';
import { PROPS } from '../props';
import { scene as shared } from '../psx';
import { about } from '../smite';
import { BLOW, over } from '../sorcery';
import { wound } from '../strike';
import strikes from '../strikes.json';
import { wears } from '../systems/wear';
import { USES } from '../wear';
import { batter } from '../wreck';

/** What the spells of the sword have in common: a blade that goes round the body and strikes whoever it passes. */

const WHOLE = Math.PI * 2;
/** How high over the floor the blade goes round, in metres. */
const HIGH = 1.15;
/** Where a turn begins, to the left of straight ahead, in radians. */
export const FROM = -1.9;
/** How much a blow throws the view, in radians. */
const JOLT = 0.012;

/** Why a spell of the sword cannot be cast: there is none in the hand. */
export const bare = ({ hands }: Game): 'news.needs_sword' | null => (hands.armed && !hands.staffed ? null : 'news.needs_sword');
/** How many sword blows so much power is worth with this sword. */
export const worthOf = (power: number, edge: number): number => (power / BLOW) * edge;

/** How long after a turn begins, 0 to 1 of it, the blade passes what is that way from its middle, for someone who looks along `yaw`. */
export function passes(x: number, z: number, yaw: number): number {
	const left = Math.atan2(-x, -z) - yaw - FROM;
	return (((left % WHOLE) + WHOLE) % WHOLE) / WHOLE;
}

/** The limb a blade meets that goes round `high` over the floor: one that is there, and of several the one `pick` chooses, 0 to 1. */
export function met<T extends Pick<Limb, 'a' | 'b' | 'r' | 'health'>>(limbs: T[], high: number, pick: number): T | undefined {
	const live = limbs.filter((l) => l.health > 0);
	const off = (l: T) => Math.max(0, Math.min(l.a.y, l.b.y) - l.r - high, high - Math.max(l.a.y, l.b.y) - l.r);
	const least = Math.min(...live.map(off));
	const all = live.filter((l) => off(l) < least + 0.06);
	return all[Math.min(all.length - 1, Math.floor(pick * all.length))];
}

/** Has a blow that goes `across` tell on a limb, `worth` so many of a sword's. Returns whether that took it off. */
export function tells(game: Game, e: number, limb: Limb, at: Vector3, across: Vector3, away: Vector3, worth: number): boolean {
	const foe = Struck[e];
	if (foe.cut(limb, worth, across) !== 'off' || !Body[e] || Body[e].seams.lost(foe.gone, limb.name)) return false;
	game.gore.sever(foe, Body[e], Body[e].seams.at(limb.name, limb.along(at), foe.gone), across.clone().multiplyScalar(2.4).addScaledVector(away, 1.4).setY(1.6 + Math.random() * 0.8));
	return true;
}

/** Cuts someone at the limb the blade passes, `worth` so many blows. */
function cleaves(game: Game, e: number, worth: number): void {
	const { feet, jolt, spray, stage } = game;
	const foe = Struck[e];
	const limb = met(foe.limbs.map((l) => l.follow()), feet.y + HIGH, Math.random());
	if (foe.fallen || !limb) return;
	const eye = stage.camera.position;
	const away = foe.middle.sub(eye).setY(0).normalize();
	// The edge goes to the left past whoever is ahead.
	const across = new Vector3(away.z, 0, -away.x);
	const at = limb.a.clone().lerp(limb.b, 0.2 + 0.6 * Math.random()).addScaledVector(away, -limb.r);
	foe.hit(across.clone().add(away).normalize(), Math.min(1.6, 0.6 + worth * 0.3), at);
	wound(game, foe, limb, at, across, eye);
	if (foe.bleeds) spray.start(at, across.clone().add(away).normalize());
	wears(game, SWORD, foe.bleeds ? USES.flesh : USES.bone);
	game.wounds?.(e, limb);
	game.rage.lands();
	jolt.y += JOLT;
	if (tells(game, e, limb, at, across, away, worth)) jolt.x += JOLT;
}

/** One turn of the blade, which strikes all in reach as it passes them. */
export class Round {
	private due: { t: number; does: () => void }[] = [];

	constructor(private readonly game: Game) {}

	/** Begins one that takes `long` seconds. */
	begins(reach: number, worth: number, long: number): void {
		const { game } = this;
		const { feet, me, outside, warren } = game;
		const { yaw } = me;
		const when = ({ x, z }: { x: number; z: number }) => passes(x - feet.x, z - feet.z, yaw) * long;
		for (const e of about(game, feet, reach)) {
			const of = Struck[e];
			this.due.push({ t: when(of.at), does: () => Struck[e] === of && cleaves(game, e, worth) });
		}
		if (outside) return;
		for (const p of warren.props(feet, reach)) {
			const { blows, h, w } = PROPS[p.kind];
			if (!blows || p.on || warren.swung(p)) continue;
			const on = warren.facing(p, feet);
			const at = new Vector3(on.x, (p.y ?? 0) + Math.min(h * 0.7, HIGH), on.z);
			const from = new Vector3(feet.x, feet.y + HIGH, feet.z);
			const way = at.clone().sub(from).setY(0);
			const far = way.length();
			if (far > reach + w / 2 || at.y < feet.y || at.y > feet.y + 2) continue;
			way.normalize();
			const wall = game.ground.struck(from, from.clone().addScaledVector(way, Math.max(0.1, far - w / 2 - 0.05)));
			if (wall && wall.of !== p) continue;
			this.due.push({ t: when(on), does: () => { for (let n = Math.ceil(worth); n > 0 && warren.standing(p); n--) batter(game, p, at, way); } });
		}
	}

	update(dt: number): void {
		const now = this.due.filter((d) => (d.t -= dt) <= 0);
		this.due = this.due.filter((d) => d.t > 0);
		for (const { does } of now) does();
	}

	/** Has it strike nobody else. */
	stops(): void {
		this.due.length = 0;
	}
}

const cut = strikes[0].keys;
const CUT = cut.map(([t, ...v]) => ({ t: t / cut[cut.length - 1][0], pose: wielding(v.slice(0, 3) as Triple, v.slice(3, 6) as Triple, v.slice(6, 9) as Triple) }));
/** Drawn back over the right shoulder, and under the view on the way round behind. */
const BACK = wielding([0.27, -0.12, -0.3], [0.86, 0.42, 0.28], [-0.3, 0.3, -0.9]);
const UNDER = wielding([0.16, -0.5, -0.24], [0.2, -0.5, -0.84], [-0.7, -0.6, 0.1]);
/** Between when in a turn the blade is seen to go by, 0 to 1. */
export const SEEN = [0.1, 0.5] as const;
/** How quickly the hand goes there and back, a share a second. */
const LIFTS = 6;

/** The right hand, while a spell has it. */
export class Sweep {
	private readonly mine = { aim: () => this.aim(), out: 0 };
	/** How far round a turn is, 0 to 1, or null while it is drawn back; and how much it trembles there. */
	private turn: number | null = null;
	private shakes = 0;

	constructor(private readonly game: Game) {}

	private aim(): Aim {
		const { right } = this.game.hands;
		if (this.turn === null) {
			const aim = right.aim(BACK);
			aim.at.x += Math.sin(this.shakes * 61) * 0.0025;
			aim.at.y += Math.sin(this.shakes * 47 + 1) * 0.003;
			return aim;
		}
		const [from, to] = SEEN;
		if (this.turn >= from && this.turn < to) {
			const k = (this.turn - from) / (to - from);
			const i = Math.max(1, CUT.findIndex((c) => c.t >= k));
			return blend(right.aim(CUT[i - 1].pose), right.aim(CUT[i].pose), (k - CUT[i - 1].t) / (CUT[i].t - CUT[i - 1].t));
		}
		// Behind them: down out of the view on the left, and up again on the right.
		const k = ((this.turn - to + 1) % 1) / (1 - to + from);
		return k < 0.5 ? blend(right.aim(CUT[CUT.length - 1].pose), right.aim(UNDER), k * 2) : blend(right.aim(UNDER), right.aim(CUT[0].pose), k * 2 - 1);
	}

	/** Holds the sword back as `much` of a wind-up has gone, 0 to 1, or has it `turn` of the way round, 0 to 1; or lets go of the hand with neither. */
	update(dt: number, much: number, turn: number | null): void {
		const { hands } = this.game;
		const { mine } = this;
		const on = !bare(this.game) && (much > 0 || turn !== null) && (!hands.works || hands.works === mine);
		if (on) [this.turn, this.shakes] = [turn, this.shakes + dt * much];
		mine.out = on ? Math.min(1, mine.out + dt * (turn === null ? LIFTS / 2 : LIFTS * 4)) : Math.max(0, mine.out - dt * LIFTS);
		if (mine.out > 0 && hands.armed) hands.works ??= mine;
		else if (hands.works === mine) hands.works = null;
	}
}

const ROUND = 72;
const RINGS = 6;
/** How near the body the blade's arc begins, as a share of how far it reaches. */
const INNER = 0.24;

/** What a blade leaves in the air as it goes round: a sheet of light, thin and white at its tip's way. */
export class Arc {
	readonly mesh: Mesh<BufferGeometry, ShaderMaterial>;
	private readonly uniforms = { uNow: shared.uNow, uNoise: { value: noise() }, uFogRange: shared.uFogRange, uGone: { value: 0 }, uTail: { value: 1 }, uMuch: { value: 0 }, uLean: { value: 0 } };

	constructor(reach: number) {
		const g = new BufferGeometry();
		const [position, index]: number[][] = [[], []];
		for (let i = 0; i <= ROUND; i++)
			for (let k = 0; k <= RINGS; k++) {
				position.push((i / ROUND) * WHOLE, INNER + ((1 - INNER) * k) / RINGS, 0);
				const n = i * (RINGS + 1) + k;
				if (i < ROUND && k < RINGS) index.push(n, n + 1, n + RINGS + 1, n + 1, n + RINGS + 2, n + RINGS + 1);
			}
		g.setAttribute('position', new BufferAttribute(new Float32Array(position), 3));
		g.setIndex(index);
		this.mesh = new Mesh(g, new ShaderMaterial({
			...over,
			side: DoubleSide,
			uniforms: this.uniforms,
			vertexShader: /* glsl */ `
uniform float uLean;
uniform vec2 uFogRange;
varying vec2 vAt;
varying float vClear;
void main() {
	vAt = position.xy;
	float a = position.x + ${FROM.toFixed(3)};
	float r = position.y * ${reach.toFixed(2)};
	// It dips ahead and to the left, as a swing does.
	vec3 p = vec3(-sin(a) * r, ${HIGH.toFixed(2)} + sin(a - 0.5) * uLean * position.y, -cos(a) * r);
	vec4 view = viewMatrix * modelMatrix * vec4(p, 1.0);
	vClear = 1.0 - smoothstep(uFogRange.x + 4.0, uFogRange.y + 3.0, -view.z);
	gl_Position = projectionMatrix * view;
}`,
			fragmentShader: /* glsl */ `
precision highp sampler3D;
uniform sampler3D uNoise;
uniform float uGone;
uniform float uTail;
uniform float uMuch;
varying vec2 vAt;
varying float vClear;
void main() {
	// How long ago the blade was here, in radians of its way.
	float ago = uGone - vAt.x;
	if (ago < 0.0) discard;
	ago = mod(ago, 6.2831853);
	if (ago > uTail) discard;
	float old = ago / uTail;
	float out_ = (vAt.y - ${INNER.toFixed(2)}) / ${(1 - INNER).toFixed(2)};
	// Scratches along its way, each at its own distance from the hand.
	float n = texture(uNoise, vec3(out_ * 2.9, vAt.x * 0.045, 0.3)).r * 0.65 + texture(uNoise, vec3(out_ * 7.0, vAt.x * 0.09, 0.7)).r * 0.35;
	float scratch = smoothstep(0.4 + old * 0.24, 0.62 + old * 0.24, n + out_ * 0.14);
	float tip = smoothstep(0.88, 0.93, out_) * smoothstep(1.0, 0.975, out_) * (1.0 - old * 0.6);
	float edge = smoothstep(0.07, 0.0, ago) * smoothstep(0.1, 0.7, out_);
	float light = (scratch * (0.3 + 0.55 * out_) + 0.09 * out_) * pow(1.0 - old, 1.4) + tip * (1.0 - old) + edge * 0.9;
	light = floor(light * 7.0 + 0.5) / 7.0 * uMuch * vClear * smoothstep(0.0, 0.12, out_);
	vec3 tint = mix(vec3(0.42, 0.52, 0.62), vec3(1.0, 0.97, 0.9), smoothstep(0.25, 0.8, light));
	gl_FragColor = vec4(tint * light, light * 0.35);
}`,
		}));
		this.mesh.frustumCulled = false;
		this.mesh.visible = false;
		this.mesh.rotation.order = 'YXZ';
	}

	/** Shows it round `foot` for a body that looks along `yaw`: how far the blade has gone and how long its trail is, in radians, how much of it there is, and how far it dips, in metres. */
	at(foot: Vector3, yaw: number, gone: number, tail: number, much: number, lean: number): void {
		this.mesh.visible = much > 0;
		this.mesh.position.copy(foot);
		this.mesh.rotation.y = yaw;
		const { uGone, uTail, uMuch, uLean } = this.uniforms;
		[uGone.value, uTail.value, uMuch.value, uLean.value] = [gone, tail, much, lean];
	}

	dispose(): void {
		this.mesh.geometry.dispose();
		this.mesh.material.dispose();
	}
}

/** Which way a caster looks, as the player's `yaw` has it. */
export const yawOf = ({ x, z }: Vector3): number => Math.atan2(-x, -z);
