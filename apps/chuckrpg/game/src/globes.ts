import { InstancedBufferAttribute, InstancedBufferGeometry, Color, Float32BufferAttribute, Mesh, OrthographicCamera, Scene, ShaderMaterial, Vector2, type WebGLRenderer } from 'three';
import { SIGNS } from './emblems';
import { scene as shared } from './psx';
import type { View } from './ui';

/** A ball of glass in a brass ring, `share` full of something, in pixels of the picture. */
export interface Globe {
	/** Whose it is, by which it is known from one frame to the next. */
	id: string;
	x: number;
	y: number;
	r: number;
	share: number;
	dark: string;
	light: string;
	/** What goes round it, the inmost first, and how much of each is left. */
	rings: { share: number; colour: string }[];
}

/** How far a globe's brass reaches past its glass, and how wide each ring about it is, in pixels. */
export const RIM = 4;
export const RING = 3;
/** The most rings about one globe, and the most globes. */
const RINGS = 2;
const MOST = 16;
/** Half of what the compass takes in the middle of the top, in pixels, with its ends. */
const COMPASS = 138;
const [BIG, SMALL] = [22, 14];
/** How far from the middle of a globe so large nothing else is to be: only the large ones have rings. */
export const ABOUT = (r: number): number => r + RIM + (r >= BIG ? RINGS * RING : 2);
const [LARGE, LITTLE] = [COMPASS + BIG + RIM + RINGS * RING + 4, COMPASS + 2 * (BIG + RIM + RINGS * RING) + SMALL + RIM + 10];
/** From how wide a picture there is room for them beside the compass. */
const BESIDE = (LITTLE + SMALL + RIM + 4) * 2;
/** How far down the globes of a narrow picture push what is under the compass, in pixels. */
export const PUSHES = 84;
/** The party down the left: where the first is, how far apart they are, how large, and how low the last may be. */
const PARTY = { x: 31, y: 96, apart: 34, r: 11, low: 338 };
const HEALTH = ['#4a0806', '#d8301f'] as const;
const WIND = '#d2ad66';
const TIME = '#94703c';
/** Rage about the blood, and all of it. */
const [RAGE, FULL] = ['#c8401c', '#ffb040'];

export const narrow = (width: number): boolean => width < BESIDE;

/** Where the player's own globes are: health and mana next to the compass, and the lesser two outside them. */
export function own(v: Pick<View, 'health' | 'most' | 'mana' | 'energy' | 'blood' | 'rage' | 'wards'>, width: number): Globe[] {
	const middle = Math.round(width / 2);
	const tight = narrow(width);
	const rings = v.wards.slice(0, RINGS).map(({ of, left }) => ({ share: left, colour: SIGNS[of][1] }));
	const at = (side: -1 | 1, big: boolean) => ({
		x: middle + side * (tight ? (big ? 34 : 88) : big ? LARGE : LITTLE),
		y: (tight ? 36 : 0) + (big ? BIG + RIM + RINGS * RING + 1 : SMALL + RIM + 6),
		r: big ? BIG : SMALL,
	});
	return [
		{ id: 'health', ...at(-1, true), share: v.health / v.most, dark: HEALTH[0], light: HEALTH[1], rings },
		{ id: 'mana', ...at(1, true), share: v.mana, dark: '#0a1648', light: '#3f78e8', rings: [] },
		{ id: 'energy', ...at(-1, false), share: v.energy, dark: '#16300a', light: '#86bc3c', rings: [] },
		{ id: 'blood', ...at(1, false), share: v.blood, dark: '#2c0410', light: '#9c1c3c', rings: v.rage > 0 ? [{ share: v.rage, colour: v.rage >= 1 ? FULL : RAGE }] : [] },
	];
}

/** Where those who go with the player are, and then the horse, whose wind goes round it. */
export function party(v: Pick<View, 'allies' | 'horse'>, width: number): Globe[] {
	const all = [
		...v.allies.map(({ id, left, stays }) => ({ id, share: left, rings: stays === undefined ? [] : [{ share: stays, colour: TIME }] })),
		...(v.horse ? [{ id: 'horse', share: v.horse.health, rings: v.horse.wind === null ? [] : [{ share: v.horse.wind, colour: WIND }] }] : []),
	];
	const top = PARTY.y + (narrow(width) ? 74 : 0);
	const apart = Math.min(PARTY.apart, Math.floor((PARTY.low - top) / Math.max(1, all.length - 1)));
	// With many of them each is smaller.
	const r = Math.min(PARTY.r, Math.floor((apart - 8) / 2));
	return all.map((g, i) => ({ ...g, x: PARTY.x, y: top + i * apart, r, dark: HEALTH[0], light: HEALTH[1] }));
}

const vertex = /* glsl */ `
uniform vec2 uSize;
attribute vec4 aPlace;
attribute vec3 aDark;
attribute vec3 aLight;
attribute vec4 aRing0;
attribute vec4 aRing1;
attribute vec2 aStirred;
varying vec2 vAt;
varying float vR;
varying float vShare;
varying vec3 vDark;
varying vec3 vLight;
varying vec4 vRing0;
varying vec4 vRing1;
varying vec2 vStirred;
void main() {
	float out_ = aPlace.z + ${(RIM + RING * RINGS + 1).toFixed(1)};
	vAt = position.xy * out_;
	vR = aPlace.z;
	vShare = aPlace.w;
	vDark = aDark;
	vLight = aLight;
	vRing0 = aRing0;
	vRing1 = aRing1;
	vStirred = aStirred;
	vec2 at = (aPlace.xy + vec2(position.x, -position.y) * out_) / uSize;
	gl_Position = vec4(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 0.0, 1.0);
}`;

const fragment = /* glsl */ `
uniform float uTime;
varying vec2 vAt;
varying float vR;
varying float vShare;
varying vec3 vDark;
varying vec3 vLight;
varying vec4 vRing0;
varying vec4 vRing1;
varying vec2 vStirred;
const vec3 INK = vec3(0.07, 0.05, 0.04);
const vec3 BRASS = vec3(0.6, 0.48, 0.26);
float hash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
float noise(vec2 p) {
	vec2 i = floor(p), f = fract(p);
	f = f * f * (3.0 - 2.0 * f);
	return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), f.x), f.y);
}
/** What is left of a ring, from the top and round to the right. */
vec4 ring(vec4 of, float d, float from) {
	if (of.a < 0.0 || d < from || d > from + ${RING.toFixed(1)}) return vec4(0.0);
	float way = fract(atan(vAt.x, vAt.y) / 6.2831853);
	bool edge = d > from + ${(RING - 1).toFixed(1)};
	return vec4(edge ? INK : way <= of.a ? of.rgb * (d < from + 1.0 ? 1.25 : 1.0) : of.rgb * 0.22, 1.0);
}
void main() {
	float d = length(vAt);
	float rim = vR + ${RIM.toFixed(1)};
	if (d > rim) {
		vec4 round = ring(vRing0, d, rim);
		if (round.a == 0.0) round = ring(vRing1, d, rim + ${RING.toFixed(1)});
		if (round.a == 0.0) discard;
		gl_FragColor = round;
		return;
	}
	if (d > vR) {
		// The brass, lit from above and to the left.
		float lit = dot(vAt / d, normalize(vec2(-0.6, 0.8)));
		float in_ = d - vR;
		vec3 brass = BRASS * (0.75 + 0.55 * lit * (in_ > 2.0 ? 1.0 : -0.7));
		gl_FragColor = vec4(in_ < 1.0 || in_ > ${(RIM - 1).toFixed(1)} ? INK : brass, 1.0);
		return;
	}
	vec2 p = vAt / vR;
	float deep = sqrt(max(0.0, 1.0 - dot(p, p)));
	float t = uTime + vStirred.y;
	// What is empty never quite looks full, nor what is full empty.
	float level = mix(-1.0, 1.0, vShare);
	float still = smoothstep(0.0, 0.06, vShare) * smoothstep(1.0, 0.94, vShare);
	float swell = (0.03 + 0.14 * vStirred.x) * still;
	float wave = sin(p.x * 5.0 + t * 2.1) * 0.6 + sin(p.x * 9.0 - t * 3.3) * 0.4;
	float top = level + swell * wave;
	float back = level + swell * (sin(p.x * 5.0 - t * 1.7 + 2.0)) + 0.1 * deep * still;
	vec3 c;
	if (p.y < top) {
		// It turns about the ball, so it is slower at the edge.
		vec2 q = p * (1.4 + 0.5 * (1.0 - deep));
		vec2 warp = vec2(noise(q * 2.0 + vec2(t * 0.25, -t * 0.4)), noise(q * 2.0 + vec2(7.0 - t * 0.3, t * 0.2)));
		float smoke = noise(q * 2.6 + warp * 2.2 + vec2(0.0, -t * 0.35));
		float glow = smoke * smoke * 1.3 + 0.35 * deep - 0.12;
		c = mix(vDark, vLight, clamp(glow, 0.0, 1.0));
		c += vLight * 0.5 * smoothstep(0.72, 0.95, smoke);
		// Bubbles.
		vec2 b = vec2(p.x * 5.0, p.y * 5.0 - t * (0.9 + 1.6 * vStirred.x));
		vec2 cell = floor(b);
		float seed = hash(cell);
		if (seed > 0.86 && length(fract(b) - 0.5) < 0.16 + 0.1 * hash(cell + 3.0)) c += vLight * 0.35;
		c = mix(c, vLight * 1.35 + 0.12, smoothstep(0.1, 0.0, top - p.y) * 0.75 * still);
	} else if (p.y < back) c = mix(vDark, vLight, 0.45);
	else c = mix(vec3(0.035, 0.03, 0.035), vDark * 0.45, 0.35 + 0.3 * (1.0 - deep));
	c *= 0.4 + 0.6 * smoothstep(0.0, 0.55, deep);
	// A window in the glass, and what comes round its foot.
	vec2 w = p - vec2(-0.36, 0.44);
	c += vec3(0.75, 0.72, 0.66) * smoothstep(0.3, 0.08, length(w * vec2(1.0, 1.7) + vec2(w.y * 0.5, 0.0))) * 0.6;
	c += vec3(0.3, 0.27, 0.22) * smoothstep(0.72, 0.95, length(p)) * max(0.0, dot(p, vec2(0.6, -0.8))) * 0.5;
	// As few shades as all else is drawn in.
	float dither = mod(floor(gl_FragCoord.x) + 2.0 * floor(gl_FragCoord.y), 4.0) / 4.0;
	gl_FragColor = vec4(floor(c * 24.0 + dither) / 24.0, 1.0);
}`;

/** How fast a level goes to where it should be, and how fast what was stirred by that settles, each second. */
const FOLLOWS = 7;
const SETTLES = 1.6;

/** What a globe shows: its level, which follows what it should be, and how stirred up it is, 0 to 1. */
export interface Level {
	share: number;
	stirred: number;
}

export function follow(was: Level | undefined, share: number, dt: number): Level {
	if (!was) return { share, stirred: 0 };
	const off = Math.abs(share - was.share);
	const goes = 1 - Math.exp(-dt * FOLLOWS);
	return { share: off < 0.002 ? share : was.share + (share - was.share) * goes, stirred: Math.min(1, Math.max(was.stirred * Math.exp(-dt * SETTLES), Math.min(1, off * 4))) };
}

/** Draws all globes over the picture, in one go. */
export class Globes {
	private readonly sheet = new Scene();
	private readonly flat = new OrthographicCamera();
	private readonly shape = new InstancedBufferGeometry();
	private readonly skin = new ShaderMaterial({ depthTest: false, depthWrite: false, vertexShader: vertex, fragmentShader: fragment, uniforms: { uSize: { value: new Vector2(1, 1) }, uTime: shared.uNow } });
	private readonly parts: Record<'aPlace' | 'aDark' | 'aLight' | 'aRing0' | 'aRing1' | 'aStirred', InstancedBufferAttribute>;
	private levels = new Map<string, Level>();
	private readonly tint = new Color();
	private last = 0;
	/** What is to be drawn, and how large the picture is. */
	all: Globe[] = [];
	readonly size = this.skin.uniforms.uSize.value as Vector2;

	constructor() {
		const part = (n: number) => new InstancedBufferAttribute(new Float32Array(MOST * n), n);
		this.parts = { aPlace: part(4), aDark: part(3), aLight: part(3), aRing0: part(4), aRing1: part(4), aStirred: part(2) };
		this.shape.setAttribute('position', new Float32BufferAttribute([-1, -1, 0, 1, -1, 0, 1, 1, 0, -1, 1, 0], 3));
		this.shape.setIndex([0, 1, 2, 0, 2, 3]);
		for (const [name, of] of Object.entries(this.parts)) this.shape.setAttribute(name, of);
		const mesh = new Mesh(this.shape, this.skin);
		mesh.frustumCulled = false;
		this.sheet.add(mesh);
	}

	private colour(on: InstancedBufferAttribute, i: number, hex: string, w?: number): void {
		// As it is written, since the picture is not turned from linear light either.
		const n = this.tint.setStyle(hex, '').toArray();
		on.set(w === undefined ? n : [...n, w], i * on.itemSize);
	}

	draw(renderer: WebGLRenderer): void {
		const now = shared.uNow.value;
		const dt = Math.min(0.1, Math.max(0, now - this.last));
		this.last = now;
		const { all, parts } = this;
		const were = this.levels;
		this.levels = new Map();
		const shown = all.slice(0, MOST);
		shown.forEach(({ id, x, y, r, share, dark, light, rings }, i) => {
			const level = follow(were.get(id), Math.min(1, Math.max(0, share)), dt);
			this.levels.set(id, level);
			parts.aPlace.set([x, y, r, level.share], i * 4);
			// Each is at another point of its turning.
			parts.aStirred.set([level.stirred, i * 17.3], i * 2);
			this.colour(parts.aDark, i, dark);
			this.colour(parts.aLight, i, light);
			[parts.aRing0, parts.aRing1].forEach((on, k) => this.colour(on, i, rings[k]?.colour ?? '#000000', rings[k]?.share ?? -1));
		});
		if (!shown.length) return;
		for (const of of Object.values(parts)) of.needsUpdate = true;
		this.shape.instanceCount = shown.length;
		renderer.render(this.sheet, this.flat);
	}
}
