import { Camera, DoubleSide, LinearFilter, Mesh, PlaneGeometry, Scene, ShaderMaterial, WebGLRenderTarget, type DataArrayTexture, type Texture, type WebGLRenderer } from 'three';
import { BASE, burns, EDGE, finish, heavens, LIFT, murk, shaded, sky, SPARED, STILL, wind, type Sun } from './day';
import { lush } from './lush';
import { LAMPS, scene as shared } from './psx';
import { PRINTS, printed } from './prints';
import { bled, splashed } from './spatter';
import { HEIGHTS } from './relief';
import { CELL, CROWNS, FINE } from './valley';

/** How far apart blades are on their grid, and how wide one is by whoever looks, in metres. */
const EACH = 0.075;
const WIDE = 0.023;
/**
 * The rings they are drawn in: from where to where, in metres, every how many spots of the grid there is one, and in how many pieces it bends.
 * A blade that thins or loses a bend within 10 m is seen to jump at a gallop, so those near by have no more bends than those after them.
 * A ring has the very blades the one within it has, less those that stand between them, so none is ever another's stand-in.
 */
export const RINGS = [
	{ from: 0, to: 14, every: 1, bends: 2 },
	{ from: 14, to: 26, every: 2, bends: 2 },
	{ from: 26, to: 40, every: 4, bends: 1 },
	{ from: 40, to: 50, every: 8, bends: 1 },
] as const;
/** Where those that stand between the blades of the next ring thin out, each at a distance of its own, and at last those of the last ring. */
export const THINS = [[4, 14], [9, 26], [20, 40], [40, 50]] as const;
/** How far past a ring the spots of its grid lie that may have a blade in it: as far as one of the last ring strays from its spot, corner to corner, and a cell more. */
export const spare = (every: number): number => (12 + every * 2) * EACH;
/** Where a ring's slices are cut across, in metres. */
export const bands = (from: number, to: number, past: number): number[] => (from ? [from - past, to + past] : [1.5, 4, to + past]);
export const apart = (every: number): number => every * EACH;

/** How many texels the map of what grows where is across. */
const SIDE = 512;

/** One blade: which side of it a corner is on and how far up, from 0 to 1. Its tip is one corner. */
export function blade(bends: number): { corner: number[]; index: number[] } {
	const [corner, index]: number[][] = [[], []];
	for (let i = 0; i < bends; i++) {
		corner.push(-1, i / bends, 0, 1, i / bends, 0);
		const a = i * 2;
		index.push(a, a + 1, a + 2);
		if (i < bends - 1) index.push(a + 1, a + 3, a + 2);
	}
	corner.push(0, 1, 0);
	return { corner, index };
}

/** What lies at a place, and numbers of its own for each spot of a grid. */
export const roots = /* glsl */ `
uniform vec2 uNear;
uniform sampler2DArray uLie;
uniform sampler2D uMeadow;
vec4 chances(ivec2 at, uint salt) {
	uvec4 v = uvec4(uint(at.x + 4096), uint(at.y + 4096), salt, 77u) * 1664525u + 1013904223u;
	v += v.yzxy * v.wxyz;
	v ^= v >> 16u;
	v += v.yzxy * v.wxyz;
	return vec4(v >> 8u) / 16777215.0;
}
/** What lies at a place, flat between the corners of the ground as that is. */
vec4 lies(vec2 at, int layer) {
	vec2 uv = (at - uNear + ${FINE.toFixed(1)}) / ${CELL.toFixed(1)};
	ivec2 i = ivec2(floor(uv));
	vec2 f = uv - vec2(i);
	vec4 b = texelFetch(uLie, ivec3(i + ivec2(1, 0), layer), 0), c = texelFetch(uLie, ivec3(i + ivec2(0, 1), layer), 0);
	if (f.x + f.y < 1.0) {
		vec4 a = texelFetch(uLie, ivec3(i, layer), 0);
		return a + (b - a) * f.x + (c - a) * f.y;
	}
	vec4 d = texelFetch(uLie, ivec3(i + 1, layer), 0);
	return d + (c - d) * (1.0 - f.x) + (b - d) * (1.0 - f.y);
}`;

/** Blades of grass, each bent on its own. Those of a clump are alike, as they are from one root. */
export const blades = (sun: Sun, crowns: Texture, { from, to, every, bends }: (typeof RINGS)[number]): ShaderMaterial =>
	new ShaderMaterial({
		side: DoubleSide,
		...SPARED,
		uniforms: { ...heavens, ...sun.uniforms, uLie: { value: null }, uMeadow: { value: null }, uGrown: { value: 0 }, uLush: lush, uCrowns: { value: crowns }, uLamps: shared.uLamps, uLampColors: shared.uLampColors, uBurns: { value: burns }, uEvery: { value: every }, uBends: { value: bends }, uSimpler: { value: Number(bends > (RINGS[RINGS.findIndex((r) => r.from === from) + 1]?.bends ?? bends)) }, uRing: { value: [from, to] }, ...printed, ...splashed },
		vertexShader: /* glsl */ `
precision highp sampler2DArray;
attribute vec2 aSpot;
uniform sampler2D uCrowns;
uniform float uGrown;
uniform float uLush;
uniform int uEvery;
uniform float uBends;
// Whether the next ring's blades bend in fewer pieces.
uniform float uSimpler;
uniform float uRing[2];
uniform float uAngle;
uniform sampler2D uPrints;
uniform vec3 uSunlight;
uniform vec3 uSkylight;
uniform vec3 uBurns;
uniform vec4 uLamps[${LAMPS}];
uniform vec3 uLampColors[${LAMPS}];
varying vec3 vAt;
varying vec3 vFace;
varying vec3 vTint;
varying vec3 vLight;
// How far up it, how much sun comes to it, and whether it bears seed.
varying vec3 vUp;
${sky}
${shaded}
${murk}
${wind}
${roots}
${bled}
/** As shaded, by one look. */
float shade(vec3 at, float beyond) {
	float edge = edged(at);
	if (edge >= 1.0) return beyond;
	const vec3 LIFT = vec3(0.0, 0.0, ${LIFT});
	float lit = uSunPast < 0.5 ? texture(uSunMap0, (uSunSees[0] * vec4(at, 1.0)).xyz - LIFT) : texture(uSunMap1, (uSunSees[1] * vec4(at, 1.0)).xyz - LIFT);
	return mix(lit, beyond, edge);
}
const vec2 THINS[4] = vec2[4](${THINS.map((v) => `vec2(${v.map((n) => n.toFixed(1)).join()})`).join()});
/** How many blades in all there are still, at a distance, of those by whoever looks. */
float many(float far) {
	vec3 left = vec3(0.0);
	for (int i = 0; i < 3; i++) left[i] = 1.0 - clamp((far - THINS[i].x) / (THINS[i].y - THINS[i].x), 0.0, 1.0);
	return dot(left, vec3(0.75, 0.1875, 0.046875)) + 0.015625;
}
vec3 root;
vec3 side;
vec2 to;
float rise;
float reach;
float high;
float seed;
float wide;
vec3 spine(float t) {
	return vec3(to.x * t * t, rise * t * (1.0 - 0.12 * t * reach), to.y * t * t) * high;
}
/** A corner of it: so far up, and on one side. */
vec3 corner(float t, float on) {
	float narrow = seed > 0.5 ? mix(0.4, 0.62, smoothstep(0.6, 0.75, t)) : 1.0 - t * t * 0.6;
	return root + spine(t) + side * (t > 0.999 ? 0.0 : on * wide * narrow * 0.5);
}
void main() {
	gl_Position = vec4(0.0, 0.0, 2.0, 1.0);
	vAt = vFace = vTint = vLight = vUp = vec3(0.0);
	ivec2 spot = (ivec2(aSpot) + ivec2(floor(cameraPosition.xz / (float(uEvery) * ${EACH})))) * uEvery;
	vec4 own = chances(spot, 3u);
	// Which ring is the last to have it. It stands anywhere in a cell of that ring's grid, or rows would show there.
	int bits = (spot.x | spot.y) & 7;
	int kind = (bits & 1) != 0 ? 0 : (bits & 2) != 0 ? 1 : (bits & 4) != 0 ? 2 : 3;
	vec2 at = (vec2(spot) + own.xy * float(1 << kind)) * ${EACH};

	vec2 off = at - cameraPosition.xz;
	float far = length(off);
	if (far < uRing[0] || far >= uRing[1] || max(abs(at.x - uNear.x), abs(at.y - uNear.y)) > ${(FINE - CELL).toFixed(1)}) return;
	// It goes by getting narrower, at a distance of its own, as those that stay get wider.
	vec2 thins = THINS[kind];
	// Those nearest go over the longest share of it, or they would spring up before a horse.
	float fades = (thins.y - thins.x) * (kind == 0 ? 0.62 : 0.42);
	float gone = mix(thins.x + fades, thins.y, own.z);
	float size = uGrown * uLush * (1.0 - smoothstep(gone - fades, gone, far));
	if (size <= 0.01) return;
	vec4 lie = lies(at, 0);
	vec4 seen = projectionMatrix * viewMatrix * vec4(at.x, lie.x + 0.2, at.y, 1.0);
	if (seen.w < -0.9 || abs(seen.x) > seen.w + 1.2 || abs(seen.y) > seen.w + 1.3) return;

	// Blades near each other are alike in height, colour and the way they lean, which is a clump; the same however far off.
	vec4 kin = vec4(textureLod(uMurk, at / 2.3, 0.0).r, textureLod(uMurk, at / 3.1 + 0.37, 0.0).r, textureLod(uMurk, at / 4.3 + 0.71, 0.0).r, textureLod(uMurk, at / 1.7 + 0.13, 0.0).r);
	kin = clamp((kin - 0.5) * 2.4 + 0.5, 0.0, 1.0);
	float kinturn = kin.y * 12.566;
	vec4 faces = lies(at, 1);
	vec3 ground = normalize(faces.xyz);

	// Bad ground, rank ground, its tint, and the crowns over it.
	vec4 grows = texture(uMeadow, (at - uNear + ${FINE.toFixed(1)}) / ${(FINE * 2).toFixed(1)});
	float bad = grows.r, rank = grows.g, under = grows.a;
	if (chances(spot, 4u).x < max(bad * 1.05, under * 0.8)) return;

	seed = step(own.w, 0.1 * rank);
	high = 0.4 * mix(0.75, 1.5, rank) * mix(0.62, 1.2, kin.x) * mix(0.6, 1.12, fract(own.z * 13.0)) * (1.0 - bad * 0.55);
	high *= 1.0 + seed * 0.55;

	// Much as its clump leans, and a little its own way.
	float turn = own.w * 6.2832;
	vec2 way = normalize(vec2(cos(kinturn), sin(kinturn)) * 0.8 + vec2(cos(turn), sin(turn)) * 0.75 + 1e-3);
	float lean = mix(0.28, 0.95, own.x) * (1.0 - seed * 0.55);
	// Where a foot came down they are pressed over, and stand lower.
	float trodden = texture(uPrints, at / ${PRINTS.span.toFixed(1)}).r * (1.0 - smoothstep(${(PRINTS.reach - 4).toFixed(1)}, ${PRINTS.reach.toFixed(1)}, far));
	lean = mix(lean, 1.6, trodden);
	high *= 1.0 - 0.5 * trodden;

	// Gusts go over the field, and each blade trembles in them.
	float gust = gusts(at, 1.0);
	vec2 blown = leans(gust) + way * sin(uNow * (1.6 + own.z * 1.2) + own.y * 6.28) * (0.03 + gust * 0.06);
	vec2 bend = way * lean + blown * (1.0 - seed * 0.25);
	// It gives way to whoever walks in it.
	float trod = 1.0 - smoothstep(0.2, 0.75, far);
	bend += off / max(far, 0.01) * trod * 2.2;

	float t = position.y;
	// As long however far it bends.
	float flat_ = length(bend);
	reach = flat_ / sqrt(1.0 + flat_ * flat_ * 0.8);
	to = bend / max(flat_, 1e-3) * reach;
	rise = sqrt(max(0.06, 1.0 - reach * reach * 0.82));
	vec3 along = normalize(vec3(to.x * 2.0 * t, rise * (1.0 - 0.24 * t * reach), to.y * 2.0 * t));

	root = vec3(at.x, lie.x - 0.015, at.y);
	side = normalize(vec3(-way.y, 0.0, way.x));
	// One seen edge on turns a little to whoever looks, or it would come and go.
	vec3 broad = normalize(cross(spine(1.0), root + spine(0.5) - cameraPosition));
	broad *= dot(broad, side) < 0.0 ? -1.0 : 1.0;
	side = normalize(mix(side, broad, 0.45));
	// None is thinner than the picture can show, but for those that go.
	wide = max(${WIDE} * pow(many(far), -0.6) * mix(0.75, 1.2, own.y), far * 0.0034) * size;
	vAt = corner(t, position.x);
	// Toward the end of its ring it comes to have the next one's shape.
	float piece = 1.0 / uBends;
	float whole = smoothstep(uRing[1] * 0.65, uRing[1] * 0.97, far);
	if (uSimpler > 0.5 && whole > 0.0 && fract(t * uBends * 0.5) > 0.25) vAt = mix(vAt, 0.5 * (corner(t - piece, position.x) + corner(t + piece, position.x)), whole);
	gl_Position = projectionMatrix * viewMatrix * vec4(vAt, 1.0);

	vec3 flatly = normalize(cross(side, along));
	vFace = normalize(flatly + side * position.x * 0.7);
	// Far off it is lit as the field is.
	vFace = normalize(mix(vFace * (vFace.y < 0.0 ? -1.0 : 1.0), ground, smoothstep(3.0, 13.0, far) * 0.75));

	float over = smoothstep(lie.z - ${EDGE}, lie.z + ${EDGE}, uAngle) * (1.0 - smoothstep(lie.w - ${EDGE}, lie.w + ${EDGE}, uAngle));
	float sunny = 0.0;
	if (over > 0.0) {
		float crowned = texture(uCrowns, (at - uNear + uKey.xz / max(uKey.y, 0.12) * ${CROWNS.high.toFixed(1)}) / ${(CROWNS.out * 2).toFixed(1)} + 0.5).r;
		sunny = min(over, shade(vec3(at.x, lie.x + 0.06, at.y), 1.0 - 0.8 * crowned));
		sunny *= 1.0 - 0.72 * heap(at / ${BASE.toFixed(1)} + uKey.xz / max(uKey.y, 0.14) * 1.2);
	}
	vLight = uSkylight * (1.0 - 0.4 * under) + uBurns * faces.w;
	for (int i = ${STILL}; i < ${LAMPS}; i++) {
		vec3 by = uLamps[i].xyz - vAt;
		float near = max(0.0, 1.0 - length(by) / max(uLamps[i].w, 0.001));
		vLight += uLampColors[i] * near * near * 0.8;
	}
	vec3 green = mix(vec3(0.27, 0.4, 0.13), vec3(0.44, 0.5, 0.18), kin.z);
	green = mix(green, vec3(0.6, 0.54, 0.27), smoothstep(0.8, 1.0, kin.w) * 0.55 + step(0.93, own.z) * 0.5);
	green *= mix(vec3(0.82, 0.95, 0.8), vec3(1.12, 1.02, 0.86), grows.b);
	vTint = mix(green, vec3(0.86, 0.72, 0.38), seed) * (0.85 + own.y * 0.3) * (1.0 + gust * 0.12);
	// What fell on the ground went through the blades over it.
	vec3 gore = bled(at, far);
	vTint = mix(vTint, crimson(gore.y, gore.z) * 1.15, smoothstep(0.08, 0.4, gore.y) * (0.6 + 0.4 * own.x));
	vUp = vec3(t, sunny, seed);
}`,
		fragmentShader: /* glsl */ `
uniform vec3 uSunlight;
varying vec3 vAt;
varying vec3 vFace;
varying vec3 vTint;
varying vec3 vLight;
varying vec3 vUp;
${sky}
${finish}
void main() {
	float t = vUp.x;
	vec3 gaze = vAt - cameraPosition;
	float far = length(gaze);
	vec3 way = gaze / far;
	vec3 n = normalize(vFace);
	// Little light comes down among blades.
	// Far off all of one is a texel or two, and tips alone would twinkle.
	float off = smoothstep(4.0, 30.0, far);
	float deep = mix(mix(0.2, 0.7, off), mix(1.0, 0.86, off), smoothstep(0.0, 0.8, t));
	float faces = abs(dot(n, uKey)) * 0.62 + 0.3;
	float through = pow(max(0.0, dot(way, uKey)), 3.0) * t;
	float shine = pow(max(0.0, dot(n, normalize(uKey - way))), 22.0) * t * (1.0 - vUp.z);
	vec3 color = vTint * mix(vec3(0.72, 0.8, 0.7), vec3(1.22, 1.16, 1.0), t);
	vec3 light = vLight * (0.7 + 0.3 * n.y) + uSunlight * 1.12 * vUp.y * faces;
	color = color * light * deep + uSunlight * vUp.y * (vTint * vec3(1.5, 1.45, 0.5) * through * 1.1 + shine * 0.06);
	gl_FragColor = vec4(few(hazy(graded(color), way, far)), 1.0);
}`,
	});

/** Works out once what grows where, as the ground's own shader has it: none on worn ground, rock or the road. */
export function meadow(renderer: WebGLRenderer, lie: DataArrayTexture, crowns: Texture): WebGLRenderTarget {
	const map = new WebGLRenderTarget(SIDE, SIDE, { depthBuffer: false, minFilter: LinearFilter, magFilter: LinearFilter });
	const stuff = new ShaderMaterial({
		depthTest: false,
		depthWrite: false,
		uniforms: { uMurk: heavens.uMurk, uNear: heavens.uNear, uLie: { value: lie }, uCrowns: { value: crowns } },
		vertexShader: 'varying vec2 vAt;\nvoid main() { vAt = position.xy; gl_Position = vec4(position.xy, 0.0, 1.0); }',
		fragmentShader: /* glsl */ `
precision highp sampler2DArray;
uniform sampler2D uCrowns;
varying vec2 vAt;
${murk}
${roots}
void main() {
	vec2 at = vAt * ${FINE.toFixed(1)} + uNear;
	vec4 lie = lies(at, 0);
	float fray = murk(at, 9.0) * 0.6 + murk(at + 31.0, 2.1) * 0.4 - 0.5;
	// Blades thin out a good way before the dirt shows, so a bare patch is come to through sparser grass, never at a line.
	float bare = smoothstep(-0.02, 0.17, murk(at + 7.0, 58.0) - 0.62 + fray * 0.5);
	float verge = 1.0 - smoothstep(2.2, 3.4, lie.y + fray * 2.6);
	float steep = smoothstep(0.82, 0.72, normalize(lies(at, 1).xyz).y + fray * 0.22);
	steep = max(steep, smoothstep(${(HEIGHTS.rock[0] - 10).toFixed(1)}, ${(HEIGHTS.rock[1] - 20).toFixed(1)}, lie.x + (murk(at, 47.0) - 0.5) * 60.0 + fray * 18.0));
	float rank = smoothstep(0.42, 0.62, murk(at + 17.0, 27.0) + fray * 0.25);
	float tint = smoothstep(0.35, 0.65, murk(at, 83.0) * 0.6 + fray * 0.5 + 0.2);
	// Leafy plants hold on to a bank under trees, where no grass does.
	float under = texture(uCrowns, (at - uNear) / ${(CROWNS.out * 2).toFixed(1)} + 0.5).r;
	gl_FragColor = vec4(max(max(bare, steep) * (1.0 - 0.75 * under), verge), rank, tint, under);
}`,
	});
	const all = new Mesh(new PlaneGeometry(2, 2), stuff);
	all.frustumCulled = false;
	renderer.setRenderTarget(map);
	renderer.render(new Scene().add(all), new Camera());
	renderer.setRenderTarget(null);
	stuff.dispose();
	all.geometry.dispose();
	return map;
}
