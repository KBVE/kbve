// After Small Magic (patch.gg/blendi/small-magic, by permission of its makers); see apps/chuckrpg/THIRD-PARTY.md.
import { BoxGeometry, BufferAttribute, BufferGeometry, Color, CylinderGeometry, Group, LatheGeometry, Mesh, OctahedronGeometry, PlaneGeometry, ShaderMaterial, Vector2, Vector3, type Material } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { box, inked, part, tube, type Ink } from './gear';
import { scene as shared } from './psx';
import { spelldb } from './rows';
import { roll } from './shape';
import { ARCANE, BLOOD, EARTH, FIRE, HOLY, ICE, SHADOW, STORM, VENOM, WIND, over, type Shades, type Spell } from './sorcery';
import { WAND, type StaffRef } from './staves';

const TAU = Math.PI * 2;
const V = (x: number, y: number, z: number) => new Vector3(x, y, z);
/** How far under the hand a staff's foot is and over it its head begins, in metres, and how large that head is next to the one it was modelled on. */
const FOOT = -0.72;
const TOP = 0.36;
const SIZE = 1.15;
const head = (x: number, y: number, z: number) => V(x * SIZE, TOP + y * SIZE, z * SIZE);
/** Where a staff's crystal hangs, up from the hand, and a wand's. */
const HEART = head(0.002, 0.198, 0);
const POINT = V(0, 0.3, 0);
export const heart = (ref: StaffRef): Vector3 => (ref === WAND ? POINT : HEART);

/** The crystal's own light while no spell is in it. */
const PALE = [[0.86, 0.98, 1], [0.34, 0.82, 1], [0.03, 0.24, 0.5]] as const;
/** The grain in each wood. */
const GRAIN: Partial<Record<Ink, Ink>> = { cork: 'yew', hide: 'dark', chalk: 'steel', linen: 'cork' };
type Cut = 'gem' | 'flame' | 'ice' | 'lantern' | 'splinter';
/** What each is made of, how its crystal is cut and shines, and what that is drawn in as it lies about. */
const MADE: Record<StaffRef, { wood: Ink; wrap: Ink; ring: Ink; cut: Cut; shades: Shades; lies: Ink }> = {
	'ash-staff': { wood: 'cork', wrap: 'leather', ring: 'gold', cut: 'gem', shades: PALE, lies: 'sapphire' },
	'ember-staff': { wood: 'hide', wrap: 'dark', ring: 'rust', cut: 'flame', shades: FIRE, lies: 'vitality' },
	'rime-staff': { wood: 'chalk', wrap: 'steel', ring: 'iron', cut: 'ice', shades: ICE, lies: 'glass' },
	'wardens-staff': { wood: 'hide', wrap: 'red', ring: 'gold', cut: 'lantern', shades: HOLY, lies: 'gold' },
	'ice-shard-wand': { wood: 'linen', wrap: 'hide', ring: 'iron', cut: 'splinter', shades: ICE, lies: 'glass' },
};
/** The light of each school, and how many sides the figure of its circle has. */
const SCHOOLS: Record<string, { shades: Shades; sides: number }> = {
	fire: { shades: FIRE, sides: 3 },
	ice: { shades: ICE, sides: 6 },
	holy: { shades: HOLY, sides: 5 },
	lightning: { shades: STORM, sides: 4 },
	poison: { shades: VENOM, sides: 7 },
	earth: { shades: EARTH, sides: 4 },
	arcane: { shades: ARCANE, sides: 8 },
	wind: { shades: WIND, sides: 3 },
	blood: { shades: BLOOD, sides: 5 },
	shadow: { shades: SHADOW, sides: 5 },
};

const ring = (r: number, h: number, y: number, ink: Ink, x = 0) => part(tube(r, r, h, 6), ink, [x, y, 0]);
/** Wood rolled with `around` sides, every third of them in a darker grain that runs along it. */
function grown(points: Vector3[], thick: (t: number) => number, how: Parameters<typeof roll>[2] & { around: number }, wood: Ink): BufferGeometry {
	const g = part(roll(points, thick, how), wood);
	const uv = g.getAttribute('uv');
	const dark = GRAIN[wood]!;
	for (let i = 0; i < uv.count; i++) {
		const at = Math.floor(i / 6);
		if ((at % how.around) % 3 === 1) uv.setXY(i, ...inked(dark, (i % 3) / 2, (at % 5) / 5));
	}
	return g;
}

/** A cord wound about a haft `r` thick from one height to another. */
const wound = (r: number, from: number, to: number, turns: number, wide: number, ink: Ink) =>
	part(roll(Array.from({ length: 8 * turns + 1 }, (_, i) => V(Math.cos((i / 8) * TAU) * r, from + ((to - from) * i) / (8 * turns), Math.sin((i / 8) * TAU) * r)), wide, { around: 3, every: 0.028 }), ink);

/** The line of a staff's head that is curled like a fern's. */
const CURL = [head(0, -0.06, 0), head(0.03, 0.045, 0.004), head(0.066, 0.115, 0.006), head(0.078, 0.19, 0.004), head(0.056, 0.258, 0), head(0.008, 0.29, -0.004), head(-0.045, 0.272, -0.006), head(-0.074, 0.222, -0.004), head(-0.07, 0.165, 0), head(-0.045, 0.132, 0.004)];
/** A fern's head, curled about the crystal, with a vine up it. */
function curled(wood: Ink): BufferGeometry[] {
	const shoot = [head(0.014, 0.01, 0.004), head(-0.022, 0.05, 0.014), head(-0.036, 0.09, 0.01), head(-0.022, 0.12, 0.004)];
	const up = (u: number) => V(Math.cos(u * TAU * 2.6 + 1) * 0.021, TOP + (-0.3 + u * 0.28) * SIZE, Math.sin(u * TAU * 2.6 + 1) * 0.021);
	const climb = [head(0.03, 0.04, 0.024), head(0.06, 0.1, 0.024), head(0.088, 0.17, 0.016), head(0.072, 0.25, -0.016), head(0.02, 0.306, -0.01)];
	const leaf = (p: Vector3, yaw: number, tilt: number, ink: Ink) => part(new OctahedronGeometry(1, 0).scale(0.011, 0.003, 0.021).translate(0, 0, 0.02).rotateX(tilt).rotateY(yaw), ink, [p.x, p.y, p.z]);
	return [
		grown(CURL, (t) => (0.0195 - 0.0145 * t) * SIZE, { around: 5, every: 0.05, rough: 0.0015, grain: 45 }, wood),
		grown(shoot, (t) => (0.0095 - 0.007 * t) * SIZE, { around: 4, every: 0.05 }, wood),
		part(roll([...Array.from({ length: 16 }, (_, i) => up(i / 15)), ...climb], (t) => 0.0052 - 0.003 * t, { around: 3, every: 0.042 }), 'hide'),
		...[leaf(up(0.2), 0.4, -0.5, 'cloth'), leaf(up(0.55), 2.6, -0.3, 'emerald'), leaf(up(0.85), 4.4, -0.6, 'cloth'), leaf(climb[1], 0.9, -0.7, 'emerald'), leaf(climb[2], 1.5, 0.3, 'cloth'), leaf(climb[3], 2.4, 0.5, 'emerald'), leaf(climb[4], -1.2, 0.6, 'cloth')],
	];
}

/** Four charred thorns that close over the crystal. */
const clawed = (wood: Ink, iron: Ink): BufferGeometry[] => [
	...[0, 1, 2, 3].map((i) => {
		const out = (r: number, y: number) => head(Math.cos((i / 4) * TAU + 0.5 + y) * r, y, Math.sin((i / 4) * TAU + 0.5 + y) * r);
		return grown([out(0.008, -0.03), out(0.05, 0.06), out(0.074, 0.15), out(0.06, 0.24), out(0.018, 0.31 - (i % 2) * 0.03)], (t) => (0.0145 - 0.0125 * t) * SIZE, { around: 4, every: 0.06, rough: 0.002, grain: 40 }, wood);
	}),
	ring(0.032, 0.02, TOP + 0.01, iron),
];

/** Two bare horns of wood, frost down the inner side of each. */
const forked = (wood: Ink): BufferGeometry[] =>
	[1, -1].flatMap((s) => {
		const horn = [head(0, -0.05, 0), head(s * 0.045, 0.05, 0), head(s * 0.078, 0.14, s * 0.012), head(s * 0.07, 0.24, s * 0.01), head(s * 0.036, 0.33 - (s > 0 ? 0 : 0.05), 0)];
		const tine = [head(s * 0.074, 0.12, s * 0.01), head(s * 0.12, 0.17, s * 0.03), head(s * 0.128, 0.225, s * 0.03)];
		return [
			grown(horn, (t) => (0.0165 - 0.013 * t) * SIZE, { around: 5, every: 0.05, rough: 0.0015, grain: 45 }, wood),
			grown(tine, (t) => (0.009 - 0.0075 * t) * SIZE, { around: 4, every: 0.05 }, wood),
			...[0.07, 0.13, 0.27].map((y, i) => part(new CylinderGeometry(0.0005, 0.007, 0.034 + 0.008 * (i % 2), 3), 'linen', [s * (0.052 + 0.016 * Math.sin(y * 14)) * SIZE, TOP + (y - 0.018) * SIZE, 0.006], [Math.PI, 0, s * 0.2])),
		];
	});

/** A gold cage about the crystal, open to eight sides, with a point on top. */
const caged = (gold: Ink): BufferGeometry[] => {
	const [low, high, r] = [0.085, 0.315, 0.06 * SIZE];
	const y = (v: number) => TOP + v * SIZE;
	return [
		part(tube(0.026, 0.02, 0.05, 8), gold, [0, y(0.045), 0]),
		part(tube(r, 0.026, 0.024, 8), gold, [0, y(low), 0]),
		part(new CylinderGeometry(0.01, r, 0.045, 8), gold, [0, y(high) + 0.012, 0]),
		part(new CylinderGeometry(0.0005, 0.012, 0.07, 5), gold, [0, y(high) + 0.068, 0]),
		...[0, 1, 2, 3].map((i) => {
			const a = (i / 4) * TAU + 0.4;
			return part(box(0.0065, (high - low) * SIZE, 0.0065), gold, [Math.cos(a) * r * 0.94, y((low + high) / 2), Math.sin(a) * r * 0.94], [0, -a, 0]);
		}),
		...[-1, 1].map((s) => part(new CylinderGeometry(0.0005, 0.011, 0.055, 4), gold, [s * (r + 0.018), y(low), 0], [0, 0, -s * 1.25])),
	];
};

const shapes = new Map<StaffRef, BufferGeometry>();

/** A shaft of ash as it leaves the carpenter's bench, as it lies about. */
export function bare(): BufferGeometry {
	const all = mergeGeometries([
		grown([V(0.01, FOOT, 0), V(-0.008, -0.36, 0.006), V(0.002, 0.13, 0), V(0, TOP + 0.02, 0)], () => 0.0185, { around: 6, every: 0.09, twist: 1.1, rough: 0.002 }, 'linen'),
		grown(CURL, (t) => (0.0195 - 0.0145 * t) * SIZE, { around: 5, every: 0.05, grain: 45 }, 'linen'),
	])!;
	return all.rotateZ(Math.PI / 2).center().scale(0.8, 0.8, 0.8);
}

/** A staff without its crystal, up +Y, the hand at the origin. All of a kind are one shape. */
export function haft(ref: StaffRef): BufferGeometry {
	const has = shapes.get(ref);
	if (has) return has;
	const { wood, wrap, ring: iron, cut } = MADE[ref];
	const parts =
		cut === 'splinter'
			? [
					grown([V(0, -0.1, 0), V(0.002, 0.05, 0), V(-0.003, 0.16, 0.002), V(0, 0.25, 0)], (t) => 0.0145 - 0.006 * t, { around: 5, every: 0.06, twist: 1.5, flat: 0.12 }, wood),
					part(tube(0.0162, 0.0162, 0.1, 6), wrap, [0, 0, 0]),
					ring(0.018, 0.008, 0.054, iron),
					ring(0.018, 0.012, -0.054, iron),
					wound(0.0125, 0.2, 0.262, 3, 0.0034, 'leather'),
				]
			: [
					grown([V(0.01, FOOT, 0), V(-0.008, -0.36, 0.006), V(0.003, -0.1, 0), V(0.002, 0.13, 0), V(-0.007, 0.26, 0.004), V(0, TOP + 0.02, 0)], (t) => 0.0165 + 0.002 * Math.sin(t * 23) + 0.0015 * t, { around: 6, every: 0.09, twist: 1.1, flat: 0.16, rough: 0.0025 }, wood),
					part(tube(0.0176, 0.0176, 0.2, 6), wrap, [0.0025, 0.01, 0]),
					wound(0.0178, -0.08, 0.1, 4, 0.0028, cut === 'lantern' ? 'gold' : 'hide'),
					...[-0.092, 0.112].map((y) => ring(0.0208, 0.014, y, iron, 0.002)),
					part(tube(0.0195, 0.011, 0.07, 7), iron, [0.009, FOOT + 0.02, 0]),
					...[TOP - 0.165, TOP - 0.088].map((y) => ring(0.0222, 0.01, y, iron)),
					...(cut === 'gem' ? curled(wood) : cut === 'flame' ? clawed(wood, iron) : cut === 'ice' ? forked(wood) : caged(iron)),
				];
	const whole = mergeGeometries(parts)!;
	whole.computeBoundingSphere();
	shapes.set(ref, whole);
	return whole;
}

const turned = (points: number[][], sides: number, size = 1) => new LatheGeometry(points.map(([r, y]) => new Vector2(r * size, y * size)), sides);
/** Each crystal in its pieces, about its own middle. */
const CUTS: Record<Cut, () => BufferGeometry[]> = {
	gem: () => [turned([[0, -0.056], [0.0185, -0.014], [0.021, 0.012], [0, 0.062]], 6, 1.35)],
	flame: () => [turned([[0, -0.05], [0.026, -0.016], [0.018, 0.02], [0, 0.085]], 5, 1.15), turned([[0, -0.03], [0.012, -0.01], [0, 0.045]], 4).rotateZ(-0.5).translate(0.024, 0.004, 0.006), turned([[0, -0.03], [0.011, -0.01], [0, 0.036]], 4).rotateZ(0.6).translate(-0.022, -0.006, -0.008)],
	ice: () => [turned([[0, -0.1], [0.012, -0.05], [0.0165, 0.03], [0, 0.125]], 5, 1.05), turned([[0, -0.04], [0.009, 0], [0, 0.06]], 4).rotateZ(-0.35).translate(0.02, -0.03, 0.006), turned([[0, -0.03], [0.008, 0], [0, 0.05]], 4).rotateZ(0.4).translate(-0.02, -0.02, -0.004)],
	lantern: () => [turned([[0, -0.06], [0.024, -0.04], [0.034, 0], [0.024, 0.04], [0, 0.06]], 6, 1.45)],
	splinter: () => [turned([[0, -0.05], [0.0095, -0.02], [0.012, 0.015], [0, 0.085]], 5), turned([[0, -0.02], [0.006, 0], [0, 0.032]], 4).rotateZ(-0.5).translate(0.011, -0.022, 0.002)],
};

const gems = new Map<StaffRef, BufferGeometry>();

/** All of it that shines: the crystal, the chips that go round it, and the runes cut under its head. `orbit` is how far off, how fast, from where and how high each goes round, and `sort` which of the three it is. */
function crystal(ref: StaffRef): BufferGeometry {
	const has = gems.get(ref);
	if (has) return has;
	const pieces: { g: BufferGeometry; orbit: number[]; sort: number }[] = CUTS[MADE[ref].cut]().map((g) => ({ g, orbit: [0, 0, 0, 0], sort: 0 }));
	for (let i = 0; i < (ref === WAND ? 2 : 3); i++) pieces.push({ g: turned([[0, -0.012], [0.0046, 0], [0, 0.015]], 4, ref === WAND ? 0.6 : 1.3), orbit: [(ref === WAND ? 0.022 : 0.05) + 0.005 * i, 0.9 + 0.3 * i, i * 2.1, (i - 1) * 0.03], sort: 1 });
	if (ref !== WAND) {
		const y = TOP - 0.127;
		for (let i = 0; i < 6; i++) pieces.push({ g: new BoxGeometry(0.0095, i % 3 ? 0.03 : 0.046, 0.006).rotateZ(i % 2 ? 0.35 : -0.2).translate(0, y, 0.0195).rotateY((i / 6) * TAU), orbit: [0, 0, 0, 0], sort: 2 });
	}
	const whole = mergeGeometries(
		pieces.map(({ g, orbit, sort }) => {
			const flat = g.index ? g.toNonIndexed() : g;
			flat.deleteAttribute('uv');
			flat.deleteAttribute('normal');
			const { count } = flat.getAttribute('position');
			flat.setAttribute('orbit', new BufferAttribute(Float32Array.from({ length: count * 4 }, (_, i) => orbit[i % 4]), 4));
			flat.setAttribute('sort', new BufferAttribute(new Float32Array(count).fill(sort), 1));
			return flat;
		}),
	)!;
	gems.set(ref, whole);
	return whole;
}

/** The same as it lies about, in the inks that all gear is drawn in, along the floor. */
export function lain(ref: StaffRef): BufferGeometry {
	const { x, y, z } = heart(ref);
	const all = mergeGeometries([haft(ref), ...CUTS[MADE[ref].cut]().map((g) => part(g, MADE[ref].lies, [x, y, z]))])!;
	all.rotateZ(Math.PI / 2).center();
	return ref === WAND ? all : all.scale(0.8, 0.8, 0.8);
}

const vertex = /* glsl */ `
attribute vec4 orbit;
attribute float sort;
uniform float uNow;
uniform vec3 uHeart;
uniform vec2 uFogRange;
varying vec3 vAt;
varying vec3 vRest;
varying float vSort;
varying float vFog;
vec2 turn(vec2 p, float a) { return vec2(p.x * cos(a) - p.y * sin(a), p.x * sin(a) + p.y * cos(a)); }
void main() {
	vec3 p = position;
	vRest = position;
	vSort = sort;
	if (sort < 1.5) {
		float a = uNow * orbit.y + orbit.z;
		p.xz = turn(p.xz, sort > 0.5 ? a * 2.3 : uNow * 0.5);
		if (sort > 0.5) p.xy = turn(p.xy, a);
		p += uHeart + vec3(cos(a) * orbit.x, sin(uNow * 1.4) * 0.005 + orbit.w + sin(a * 1.7) * 0.01 * step(0.5, sort), sin(a) * orbit.x);
	}
	vec4 view = modelViewMatrix * vec4(p, 1.0);
	vAt = view.xyz;
	vFog = smoothstep(uFogRange.x + 2.0, uFogRange.y + 2.0, -view.z);
	gl_Position = projectionMatrix * view;
}`;

const BAYER = /* glsl */ `
float bayer() {
	ivec2 p = ivec2(gl_FragCoord.xy) & 3;
	int n[16] = int[16](0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5);
	return (float(n[p.y * 4 + p.x]) + 0.5) / 16.0;
}`;

const fragment = /* glsl */ `
uniform float uNow;
uniform float uPower;
uniform vec3 uCore;
uniform vec3 uMid;
uniform vec3 uOuter;
uniform vec3 uFog;
varying vec3 vAt;
varying vec3 vRest;
varying float vSort;
varying float vFog;
const float STEPS = 7.0;
${BAYER}
void main() {
	vec3 n = normalize(cross(dFdx(vAt), dFdy(vAt)));
	vec3 eye = normalize(-vAt);
	float light;
	if (vSort > 1.5) light = 0.3 + 0.2 * sin(vRest.y * 60.0 - uNow * 3.0) + 0.35 * (uPower - 1.0);
	else {
		float rim = 1.0 - abs(dot(n, eye));
		float face = pow(max(0.0, dot(n, normalize(vec3(-0.45, 0.6, 0.65)))), 1.5);
		float flaw = pow(abs(sin(dot(vRest, vec3(190.0, 85.0, 150.0)) + uNow * 0.5)), 12.0);
		light = 0.25 + face * 0.6 + rim * rim * 0.4 + flaw * 0.3 + 0.06 * sin(uNow * 2.3) + 0.3 * (uPower - 1.0) + 0.25 * step(0.5, vSort);
	}
	light = clamp((floor(light * STEPS + bayer()) - 0.5) / STEPS, 0.0, 1.0);
	vec3 color = light < 0.55 ? mix(uOuter, uMid, light / 0.55) : mix(uMid, uCore, (light - 0.55) / 0.45);
	gl_FragColor = vec4(mix(color, uFog, vFog), 0.0);
}`;

const auraVertex = /* glsl */ `
uniform vec3 uHeart;
uniform float uCharge;
uniform float uPower;
uniform float uSmall;
uniform vec2 uFogRange;
varying vec2 vUv;
varying float vClear;
void main() {
	vec4 view = modelViewMatrix * vec4(uHeart, 1.0);
	vUv = position.xy;
	view.xy += position.xy * uSmall * max(0.075 * uPower, uCharge > 0.0 ? 0.08 + 0.1 * uCharge : 0.0);
	vClear = 1.0 - smoothstep(uFogRange.x + 2.0, uFogRange.y + 2.0, -view.z);
	gl_Position = projectionMatrix * view;
}`;

/** The light about the crystal, and the circle that a spell draws round it as it gathers. */
const auraFragment = /* glsl */ `
uniform float uNow;
uniform float uPower;
uniform float uCharge;
uniform float uSides;
uniform vec3 uCore;
uniform vec3 uMid;
varying vec2 vUv;
varying float vClear;
const float TAU = 6.2831853;
${BAYER}
void main() {
	float r = length(vUv), a = atan(vUv.y, vUv.x), wide = max(0.05, fwidth(r) * 0.9);
	if (r > 1.0) discard;
	float seg = TAU / uSides, turn = uNow * (0.5 + uCharge);
	float line = step(abs(r - 0.94), wide) + step(abs(r - 0.76), wide * 0.6);
	for (int i = 0; i < 2; i++) {
		float t = mod(a - (i == 0 ? turn : seg * 0.5 - turn) + seg * 0.5, seg) - seg * 0.5;
		line += step(abs(r * cos(t) - cos(seg * 0.5) * 0.76), wide * 0.6) * step(r, 0.78);
	}
	line += step(fract((a + turn) * 24.0 / TAU), 0.3) * step(0.8, r) * step(r, 0.9);
	line = min(1.0, line) * step(0.02, uCharge) * (0.35 + 0.65 * uCharge);
	float near = max(0.0, 1.0 - r) * (0.14 + 0.2 * (uPower - 1.0));
	near = floor(near * 8.0 + bayer()) / 8.0;
	gl_FragColor = vec4((mix(uMid, uCore, line * 0.5) * line + uMid * near) * vClear, 0.0);
}`;

/** How quickly the crystal takes on a spell's light, and how fast what it flares by as one is let go is gone, a second. */
const TAKES = 9;
const FADES = 4;

/** A staff with its crystal, for whoever holds it. */
export class Rod {
	readonly group = new Group();
	readonly wood: Mesh;
	private readonly gem: Mesh<BufferGeometry, ShaderMaterial>;
	private readonly aura: Mesh<PlaneGeometry, ShaderMaterial>;
	private readonly uniforms = { ...{ uNow: shared.uNow, uFog: shared.uFog, uFogRange: shared.uFogRange }, uHeart: { value: new Vector3() }, uPower: { value: 1 }, uCharge: { value: 0 }, uSides: { value: 6 }, uSmall: { value: 1 }, uCore: { value: new Color() }, uMid: { value: new Color() }, uOuter: { value: new Color() } };
	private kicks = 0;
	private was = 0;

	constructor(
		public ref: StaffRef,
		material: Material,
	) {
		const { uniforms } = this;
		this.wood = new Mesh(haft(ref), material);
		this.gem = new Mesh(crystal(ref), new ShaderMaterial({ uniforms, vertexShader: vertex, fragmentShader: fragment }));
		this.aura = new Mesh(new PlaneGeometry(2, 2), new ShaderMaterial({ ...over, uniforms, vertexShader: auraVertex, fragmentShader: auraFragment }));
		this.group.add(this.wood, this.gem, this.aura);
		for (const m of [this.gem, this.aura]) m.frustumCulled = false;
		this.become(ref);
		this.tint(MADE[ref].shades, 1);
	}

	become(ref: StaffRef): void {
		this.ref = ref;
		this.wood.geometry = haft(ref);
		this.gem.geometry = crystal(ref);
		this.uniforms.uHeart.value.copy(heart(ref));
		this.uniforms.uSmall.value = ref === WAND ? 0.55 : 1;
	}

	private tint(shades: Shades, much: number): void {
		const { uCore, uMid, uOuter } = this.uniforms;
		[uCore, uMid, uOuter].forEach(({ value }, i) => {
			const [r, g, b] = shades[i];
			value.r += (r - value.r) * much;
			value.g += (g - value.g) * much;
			value.b += (b - value.b) * much;
		});
	}

	/** `charge` is how far `spell` has gathered at it, 0 to 1. */
	update(dt: number, spell: Spell | null, charge: number): void {
		const { uCharge, uPower, uSides } = this.uniforms;
		const school = spell && SCHOOLS[spelldb[spell].school];
		if (this.was > 0.25 && charge <= 0) this.kicks = 1;
		this.was = charge;
		this.kicks *= Math.exp(-dt * FADES);
		const lit = charge > 0 || this.kicks > 0.3;
		this.tint(school && lit ? school.shades : MADE[this.ref].shades, 1 - Math.exp(-dt * TAKES));
		if (school && charge > 0) uSides.value = school.sides;
		uPower.value += (1 + 0.9 * charge + 1.6 * this.kicks - uPower.value) * (1 - Math.exp(-dt * 12));
		uCharge.value = Math.max(0, charge);
	}

	/** Has it flare as something is loosed from it. */
	flares(): void {
		this.kicks = 1;
	}

	/** Where its crystal is, by the space it is drawn in. */
	tip(to = new Vector3()): Vector3 {
		this.group.updateWorldMatrix(true, false);
		return to.copy(this.uniforms.uHeart.value).applyMatrix4(this.group.matrixWorld);
	}

	dispose(): void {
		this.group.removeFromParent();
		this.gem.material.dispose();
		this.aura.material.dispose();
		this.aura.geometry.dispose();
	}
}
