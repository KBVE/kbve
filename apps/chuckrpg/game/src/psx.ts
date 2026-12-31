import { Color, DataTexture, DoubleSide, FrontSide, LinearFilter, LinearMipmapLinearFilter, Matrix4, NoColorSpace, RGBAFormat, ShaderMaterial, Vector2, Vector3, Vector4, type DepthTexture, type Texture } from 'three';
import { SPAN } from './dungeon';
import { FLOORS } from './floors';
import { COLS, ROWS } from './drape';
import { glimmer } from './glimmer';
import { TILES, Tile } from './room';
import { APART, FALL } from './stairs';

/** About how many lines the picture has; a window gets the nearest count that fills it in whole steps. */
export const LINES = 480;
/** Four torches and the player's own spell. */
export const LAMPS = 5;
/** The lamp after the torches'. */
export const SPELL = LAMPS - 1;
/** The most fires that stand in one place and burn whoever is by: they need no lamp. */
export const HEARTHS = 32;
/** How many of them, from the first, throw shadows. */
export const CASTERS = 2;

/** How far off relief starts to flatten and where it is gone, in metres. The fog has nearly closed by then, so none is seen to come. */
const RELIEF = new Vector2(5, 14);

/** A texel's width on a wall, in metres, and how many times finer the grain is that shows up close. */
const TEXEL = '0.01875';
const FINER = '4.0';
/** What the player sees by where no torch reaches: a glow about them, as far as this in metres, on what faces them. */
const GLOW = 7;
const glow = (face: string, eye: string) => `uGleam * pow(max(0.0, 1.0 - length(${eye}) / ${GLOW.toFixed(1)}), 1.5) * max(0.0, dot(${face}, normalize(${eye})))`;

/** How much of the sky's light still comes into a building where none of the open air is seen. */
const INDOORS = 0.45;
/** And how much of the sun's, come in by its windows and doors and off the floor. */
const BOUNCE = 0.3;
/** How much of the open air a wall under eaves sees, as a share of all of it: so much or more is out of doors. */
const OUTDOORS = 2.5;

/** How long a fern takes to burn away, in seconds. */
export const BURNS = 8;
/** How fast a horse's hair swings, in radians a second, and how far its tips go, in metres. */
const HAIR = { rate: 2.3, swings: 0.025 };

/** The colour of a torch's light. */
export const TORCH = new Vector3(1.6, 1.22, 0.8);

/** What every surface shares, so one write a frame reaches them all. */
export const scene = {
	uFog: { value: new Color(0.024, 0.026, 0.018) },
	uFogRange: { value: new Vector2(8, 15) },
	uAmbient: { value: new Color(0.38, 0.42, 0.42) },
	/** The glow the player sees by. */
	uGleam: { value: new Color(0.5, 0.49, 0.42) },
	/** What all colours are drawn toward: in the dungeon, old bronze. */
	uGrade: { value: new Color(1.05, 1, 0.91) },
	/** How much colour is left in them, and how much deeper shadows are made. */
	uTone: { value: new Vector2(0.82, 0.34) },
	/** Where each lamp is, and how far it reaches. */
	uLamps: { value: Array.from({ length: LAMPS }, () => new Vector4(0, 0, 0, 0)) },
	uLampColors: { value: Array.from({ length: LAMPS }, () => new Vector3()) },
	/** Where the fires that always burn are and how far each reaches, how many there are, and what they give at this moment: none where that is black. */
	uHearths: { value: Array.from({ length: HEARTHS }, () => new Vector4(0, 0, 0, 0)) },
	uHearthCount: { value: 0 },
	uHearthLight: { value: new Vector3() },
	/** How far each casting lamp sees, every way round it. */
	/** The light of fires too far off to have a lamp, from above, and where that lies; see `Glimmer`. None where the last is 0. */
	uGlimmer: { value: null as Texture | null },
	uGlimmerAt: { value: new Vector4(0, 0, 0, 0) },
	uShade0: { value: null as DepthTexture | null },
	uShade1: { value: null as DepthTexture | null },
	/** The way each of those faces, and how strong its shadows are. */
	uShadeWays: { value: Array.from({ length: CASTERS }, () => new Vector4(0, 0, 1, 0)) },
	/** What is seen through a portal, as large as the picture. */
	uBeyond: { value: null as Texture | null },
	/** The time, in seconds, that blood dries by. */
	uNow: { value: 0 },
};

/** For a shader: the light at a place of the fires that always burn, as the way it comes from and, last, how much there is. */
export const hearths = /* glsl */ `
uniform vec4 uHearths[${HEARTHS}];
uniform int uHearthCount;
uniform vec3 uHearthLight;
vec4 hearths(vec3 at) {
	vec4 all = vec4(0.0);
	if (uHearthLight.r <= 0.0) return all;
	for (int i = 0; i < uHearthCount; i++) {
		vec3 to = uHearths[i].xyz - at;
		float far = length(to);
		float near = max(0.0, 1.0 - far / uHearths[i].w);
		all += vec4(to / max(far, 0.001), 1.0) * near * near;
	}
	return all;
}`;

const vertex = /* glsl */ `
#include <common>
#include <skinning_pars_vertex>
uniform vec2 uFogRange;
uniform vec3 uAmbient;
uniform vec3 uGleam;
uniform vec4 uLamps[${LAMPS}];
uniform vec3 uLampColors[${LAMPS}];
uniform mat4 uPlace;
uniform float uShine;
#ifdef OPEN
uniform vec4 uWarm;
/** How much of the open air it sees, baked into a building: the sky's light and the first OPEN lamps' are as much. A stain has it in place of a picture. */
#ifdef STAIN
#define aOpen uv.x
#else
attribute float aOpen;
#endif
#endif
${glimmer(TORCH)}
${hearths}
// Centroid, or a smoothed edge samples past its tile.
centroid varying vec2 vUv;
varying vec3 vLight;
#ifdef LINED
/** The light on its other face, which is under a roof. */
varying vec3 vUnder;
#endif
#ifdef SHADED
varying vec3 vCast[${CASTERS}];
varying vec3 vAt;
varying vec3 vFace;
#endif
#if defined(BLOOD) || defined(BURNS) || defined(HAIR)
uniform float uNow;
#endif
#ifdef HAIR
uniform sampler2D map;
#endif
#ifdef DRAPE
// Where the corner is on a hanging sheet, across and down from the hips, and how far each point of that sheet has swung.
attribute vec2 aDrape;
uniform vec3 uDrape[${COLS * ROWS}];
#endif
#ifdef BURNS
// Where a fern's root is, and when it was lit, if it has been.
attribute vec4 aRoot;
varying vec3 vStem;
varying float vBurnt;
#endif
varying float vFog;
#ifdef WROUGHT
uniform vec2 uMade;
varying vec3 vOwn;
#endif
#ifdef ORE
// What ore has coloured the rock here, and how much.
attribute vec4 aStain;
varying vec4 vStain;
#endif
#ifdef RELIEF
attribute vec3 aAlong;
attribute vec3 aRise;
// How high the floor is here, where there are stairs.
attribute float aFoot;
varying float vFoot;
varying vec3 vAlong;
varying vec3 vRise;
varying vec3 vGaze;
varying float vDeep;
varying float vAway;
#endif
#ifdef BLOOD
#ifdef STAIN
// Where on the stain a place in the room is, and when it fell and in what shape.
attribute vec4 aSpotU;
attribute vec4 aSpotV;
attribute vec2 aLife;
varying vec2 vSpot;
varying vec2 vRun;
varying float vShape;
#else
uniform float uBorn;
#endif
varying float vDry;
varying vec3 vGloss;
#endif
void main() {
	#include <skinbase_vertex>
	#include <beginnormal_vertex>
	#include <skinnormal_vertex>
	#include <begin_vertex>
	#include <skinning_vertex>
#ifdef DRAPE
	vec2 sheet = aDrape * vec2(${COLS - 1}.0, ${ROWS - 1}.0);
	ivec2 cell = ivec2(min(floor(sheet), vec2(${COLS - 2}.0, ${ROWS - 2}.0)));
	vec2 within = sheet - vec2(cell);
	int k = cell.y * ${COLS} + cell.x;
	transformed += mix(mix(uDrape[k], uDrape[k + 1], within.x), mix(uDrape[k + ${COLS}], uDrape[k + ${COLS + 1}], within.x), within.y);
#endif
#ifdef BURNS
	vStem = position - aRoot.xyz;
	vBurnt = aRoot.w < 0.0 ? -1.0 : clamp((uNow - aRoot.w) / ${BURNS.toFixed(1)}, 0.0, 1.0);
	// Fronds curl in and sink as they go.
	float sinks = smoothstep(0.1, 0.8, vBurnt);
	transformed -= vec3(vStem.x * 0.3, vStem.y * 0.45, vStem.z * 0.3) * sinks * smoothstep(0.0, 0.25, length(vStem));
#endif
#ifdef HAIR
	// The sheet's red runs from root to tip, and the tips swing most, in waves that run along the mane.
	float tip = textureLod(map, uv, 0.0).r;
	float swing = sin(uNow * ${HAIR.rate.toFixed(2)} + transformed.z * 6.0 + transformed.y * 3.0) + 0.5 * sin(uNow * ${(HAIR.rate * 1.6).toFixed(2)} + transformed.z * 11.0);
	transformed += vec3(swing, -abs(swing) * 0.25, swing * 0.4) * ${HAIR.swings.toFixed(3)} * tip * tip;
#endif
	vec4 world = uPlace * modelMatrix * vec4(transformed, 1.0);
	vec3 n = normalize(mat3(uPlace) * mat3(modelMatrix) * objectNormal);
	vec3 eye = normalize((uPlace * vec4(cameraPosition, 1.0)).xyz - world.xyz);
	float dark;
	vec3 fires = glimmers(world.xyz, n, dark);
#ifdef RELIEF
	vLight = fires;
#else
	vec3 light = uAmbient * (0.75 + 0.25 * n.y) + ${glow('n', '(uPlace * vec4(cameraPosition, 1.0)).xyz - world.xyz')};
#ifdef OPEN
	float open = clamp(aOpen * ${OUTDOORS.toFixed(1)}, 0.0, 1.0);
	light = uAmbient * (0.75 + 0.25 * n.y) * mix(${INDOORS.toFixed(2)}, 1.0, open) + uLampColors[0] * ${BOUNCE.toFixed(2)} * (1.0 - open) + ${glow('n', '(uPlace * vec4(cameraPosition, 1.0)).xyz - world.xyz')};
	light += uWarm.rgb * (0.75 + 0.25 * n.y) * (1.0 - open) * (1.0 - open);
#endif
#ifdef LINED
	vUnder = uAmbient * (0.75 - 0.25 * n.y) * ${INDOORS.toFixed(2)} + uLampColors[0] * ${BOUNCE.toFixed(2)} + 0.5 * uWarm.w * uWarm.rgb;
#endif
	for (int i = 0; i < ${LAMPS}; i++) {
		vec3 to = uLamps[i].xyz - world.xyz;
		float near = max(0.0, 1.0 - length(to) / max(uLamps[i].w, 0.001));
		to = normalize(to);
#ifdef LINED
		if (i >= OPEN) vUnder += uLampColors[i] * near * near * (0.25 + 0.75 * max(0.0, -dot(n, to)));
#endif
		vec3 own = uLampColors[i] * near * near * (0.25 + 0.75 * max(0.0, dot(n, to)));
		if (uShine > 0.0) own += uLampColors[i] * near * uShine * pow(max(0.0, dot(n, normalize(to + eye))), 24.0);
#ifdef OPEN
		if (i < OPEN) own *= open;
#endif
#ifdef SHADED
		if (i < ${CASTERS}) vCast[i] = own;
		else
#endif
		light += own;
	}
	vec4 burning = hearths(world.xyz);
	vec3 lit = uHearthLight * (0.25 * burning.w + 0.75 * max(0.0, dot(n, burning.xyz)));
	if (uShine > 0.0 && burning.w > 0.0) lit += uHearthLight * sqrt(burning.w) * uShine * pow(max(0.0, dot(n, normalize(normalize(burning.xyz) + eye))), 24.0);
#ifdef OPEN
	lit *= open;
#endif
	vLight = light + lit + fires;
#endif
#ifdef SHADED
	vAt = world.xyz;
	vFace = n;
#endif
#ifdef BLOOD
#ifdef STAIN
#ifdef SOOT
	vDry = smoothstep(0.0, 3.5, uNow - aLife.x);
#else
	vDry = smoothstep(5.0, 45.0, uNow - aLife.x);
#endif
#else
	vDry = smoothstep(5.0, 45.0, uNow - uBorn);
#endif
	vGloss = vec3(0.0);
	for (int i = 0; i < ${LAMPS}; i++) {
		vec3 to = uLamps[i].xyz - world.xyz;
		float near = max(0.0, 1.0 - length(to) / max(uLamps[i].w, 0.001));
		vGloss += uLampColors[i] * near * pow(max(0.0, dot(n, normalize(normalize(to) + eye))), 16.0);
	}
#endif
	vec4 view = modelViewMatrix * vec4(transformed, 1.0);
	vFog = smoothstep(uFogRange.x, uFogRange.y, -view.z) * dark;
	gl_Position = projectionMatrix * view;
	vUv = uv;
#ifdef WROUGHT
	vOwn = (position - vec3(0.0, uMade.x, 0.0)) / uMade.y;
#endif
#ifdef ORE
	vStain = aStain;
#endif
#ifdef RELIEF
	vec3 along = aAlong;
	vec3 rise = aRise;
#ifdef USE_SKINNING
	along = mat3(skinMatrix) * along;
	rise = mat3(skinMatrix) * rise;
#endif
	along = mat3(modelMatrix) * along;
	rise = mat3(modelMatrix) * rise;
	vec3 gaze = world.xyz - cameraPosition;
	vFoot = aFoot;
	vAlong = normalize(along);
	vRise = normalize(rise);
	vGaze = vec3(dot(gaze, along) / dot(along, along), dot(gaze, rise) / dot(rise, rise), -dot(gaze, n));
	// A tile squeezed onto something small is as much shallower.
	vDeep = min(1.0, 0.25 * min(length(along), length(rise)));
	vAway = -view.z;
#ifdef STAIN
	vRun = vec2(dot(aSpotU.xyz, gaze), dot(aSpotV.xyz, gaze));
#endif
#endif
#ifdef STAIN
	vSpot = vec2(dot(aSpotU, vec4(world.xyz, 1.0)), dot(aSpotV, vec4(world.xyz, 1.0)));
	vShape = aLife.y;
#endif
}`;

const fragment = /* glsl */ `
uniform sampler2D map;
uniform vec3 uGrade;
uniform vec2 uTone;
uniform vec3 uFog;
uniform vec3 uTint;
uniform float uGlow;
#ifdef ORE
varying vec4 vStain;
#endif
#ifdef GLASS
uniform vec2 uPanes;
#endif
#ifdef HEATS
uniform float uHeat;
uniform float uHilt;
#endif
centroid varying vec2 vUv;
varying vec3 vLight;
#ifdef LINED
varying vec3 vUnder;
#endif
#if defined(BLOOD) || defined(BURNS)
uniform float uNow;
#endif
#ifdef BLOOD
uniform sampler2D uBlood;
uniform float uSinged;
#endif
#ifdef BURNS
varying vec3 vStem;
varying float vBurnt;
#endif
#ifdef SHADED
uniform vec4 uLamps[${LAMPS}];
uniform vec4 uShadeWays[${CASTERS}];
uniform highp sampler2DShadow uShade0;
uniform highp sampler2DShadow uShade1;
varying vec3 vCast[${CASTERS}];
varying vec3 vAt;
varying vec3 vFace;

/** How much of a lamp reaches here; its map is laid out in shadow.ts. */
float reaches(highp sampler2DShadow map, vec4 lamp, vec4 ahead) {
	if (ahead.w <= 0.0) return 1.0;
	// Off the surface a little, or it would shade itself.
	vec3 d = vAt + normalize(vFace) * 0.04 - lamp.xyz;
	float far = length(d);
	vec3 way = (ahead.y < 0.0 ? vec3(d.x, d.z, -d.y) : vec3(d.x * ahead.z - d.z * ahead.x, d.y, dot(d, ahead.xyz))) / far;
	if (way.z < -0.1 || far > lamp.w) return 1.0;
	vec3 at = vec3(way.xy / (1.0 + way.z) * 0.5 + 0.5, far / lamp.w - 0.004);
	float soft = 1.2 / float(textureSize(map, 0).x);
	float lit = texture(map, at + vec3(soft, soft * 0.4, 0.0)) + texture(map, at + vec3(-soft, -soft * 0.4, 0.0));
	lit += texture(map, at + vec3(-soft * 0.4, soft, 0.0)) + texture(map, at + vec3(soft * 0.4, -soft, 0.0));
	return mix(1.0, lit * 0.25, ahead.w);
}
#endif
varying float vFog;
#ifdef STAIN
varying vec2 vSpot;
varying float vShape;
/** How much blood is in the pixel, and how thick. */
float stained = 0.0;
float depth = 0.0;
#endif
#ifdef RELIEF
uniform mat4 projectionMatrix;
uniform vec3 uAmbient;
uniform vec3 uGleam;
uniform vec3 uLampColors[${LAMPS}];
uniform sampler2D uRelief;
uniform float uDeepest;
${hearths}
varying float vFoot;
varying vec3 vAlong;
varying vec3 vRise;
varying vec3 vGaze;
varying float vDeep;
varying float vAway;
#ifdef STAIN
varying vec2 vRun;
#endif

/** How much of the relief is left at this distance. */
float relieved() {
	return 1.0 - smoothstep(${RELIEF.x.toFixed(1)}, ${RELIEF.y.toFixed(1)}, vAway);
}

/** How far down the stone lies, as a share of the deepest, sloping from texel to texel. It is asked for in texels, and goes round past a tile's edge. */
float low(vec2 at, float tile, vec2 page) {
	vec2 p = clamp(mod(at, page.y), 0.5, page.y - 0.5);
	return textureLod(uRelief, vec2(tile * page.y + p.x, p.y) / page, 0.0).r;
}

/** Follows the eye's line down to the stone. Returns how much further on it ends. */
float sink(inout vec2 uv, vec3 gaze, float tile, float tiles, inout vec3 n, out float deep) {
	deep = 0.0;
	float most = uDeepest * vDeep * relieved();
	if (most < 0.0005 || gaze.z < 0.001) return 0.0;
	vec2 page = vec2(textureSize(uRelief, 0));
	float side = page.y;
	// Tiles are drawn half a texel in from their edges; here they run edge to edge, so the line can go on into the next.
	vec2 inset = vec2(0.5 / side);
	vec2 at = (vec2(uv.x * tiles - tile, uv.y) - inset) / (1.0 - 2.0 * inset) * side;
	vec2 way = gaze.xy * side;
	float bottom = most / gaze.z;
	// About a texel at a time, or it would pass through thin edges.
	float steps = clamp(ceil(length(way) * bottom), 4.0, 32.0);
	float t = 0.0, under = low(at, tile, page);
	float was = 0.0, over = under;
	for (float i = 1.0; i <= steps && under > 0.0; i++) {
		was = t;
		over = under;
		t = bottom * i / steps;
		under = low(at + way * t, tile, page) - i / steps;
	}
	if (t > 0.0) {
		t = mix(was, t, over / max(over - under, 1e-5));
		float left = low(at + way * t, tile, page) - t / bottom;
		t = clamp(t + left * bottom * 0.5, 0.0, bottom);
	}
	vec2 end = at + way * t;
	// How it slopes there, in metres to the metre. Steep sides are held back, or every unevenness near a torch would glint.
	vec2 slope = vec2(low(end + vec2(0.75, 0.0), tile, page) - low(end - vec2(0.75, 0.0), tile, page), low(end + vec2(0.0, 0.75), tile, page) - low(end - vec2(0.0, 0.75), tile, page)) * most / (1.5 * ${TEXEL});
	slope *= 0.7 / (1.0 + 0.5 * length(slope));
	n = normalize(n + slope.x * normalize(vAlong) + slope.y * normalize(vRise));
	deep = t * gaze.z / (uDeepest * vDeep);
	end = mod(end, side) / side * (1.0 - 2.0 * inset) + inset;
	uv = vec2((tile + end.x) / tiles, end.y);
	return t;
}
#endif
#ifdef BLOOD
varying float vDry;
varying vec3 vGloss;
#endif
// The pattern is fixed to the screen, so coarser steps show it sliding over anything that moves.
const float SHADES = 127.0;
const mat4 BAYER = mat4(0., 12., 3., 15., 8., 4., 11., 7., 2., 14., 1., 13., 10., 6., 9., 5.);
#ifdef CRISP
/** Hard texels whose edges are spread over one pixel, or they jump a whole one at a time as the view moves. Being soft, from 0 to 1, spreads them further. */
vec4 crisp(vec2 uv, float soft) {
	vec2 size = vec2(textureSize(map, 0));
	vec2 at = uv * size;
	vec2 seam = floor(at + 0.5);
	vec2 near = clamp((at - seam) / max(clamp(fwidth(vUv * size), 0.0001, 1.0), vec2(soft)), -0.5, 0.5);
	return textureGrad(map, (seam + near) / size, dFdx(vUv), dFdy(vUv));
}
#endif
#if defined(RELIEF) || defined(GRAIN) || defined(WROUGHT) || defined(BLOOD)
float speck(ivec3 p) {
	uint h = uint(p.x) * 0x9e3779b1u ^ uint(p.y) * 0x85ebca6bu ^ uint(p.z) * 0xc2b2ae35u;
	h = (h ^ (h >> 15)) * 0x2c1b3c6du;
	h = (h ^ (h >> 12)) * 0x297a2d39u;
	return float((h ^ (h >> 15)) >> 8) / 16777216.0;
}

/** Noise that belongs to a place, from 0 to 1. */
float murk(vec3 p) {
	ivec3 i = ivec3(floor(p));
	vec3 f = fract(p);
	f = f * f * (3.0 - 2.0 * f);
	vec4 low = vec4(speck(i), speck(i + ivec3(1, 0, 0)), speck(i + ivec3(0, 1, 0)), speck(i + ivec3(1, 1, 0)));
	vec4 high = vec4(speck(i + ivec3(0, 0, 1)), speck(i + ivec3(1, 0, 1)), speck(i + ivec3(0, 1, 1)), speck(i + ivec3(1)));
	vec4 m = mix(low, high, f.z);
	return mix(mix(m.x, m.y, f.x), mix(m.z, m.w, f.x), f.y);
}

#endif
#ifdef WROUGHT
varying vec3 vOwn;
/** What wood and iron as small as a torch's are worn to at a place on it, in metres from its flame: too fine for the page. Each grain is gone before it is finer than a pixel. */
vec3 wrought(vec3 at, bool iron, bool wax) {
	float pixel = max(length(dFdx(at)), length(dFdy(at)));
	float fine = 1.0 - smoothstep(0.0012, 0.004, pixel), less = 1.0 - smoothstep(0.004, 0.012, pixel);
	float soot = smoothstep(-0.2, -0.07, at.y + (murk(at / 0.02 + 3.0) - 0.5) * 0.07) * (1.0 - smoothstep(0.1, 0.7, at.y));
	if (iron) {
		float dents = murk(at / 0.011 + 13.0) - 0.5;
		float pits = smoothstep(0.62, 0.85, murk(at / 0.0045 + 29.0));
		float rust = smoothstep(0.5, 0.75, murk(at / 0.03 + 47.0) * 0.7 + mix(0.5, murk(at / 0.006 + 53.0), less) * 0.3);
		float worn = 0.75 + murk(at / 0.05 + 37.0) * 0.5;
		float bright = worn * (1.0 + dents * 0.9 * less) * (1.0 + (murk(at / 0.003 + 61.0) - 0.5) * 0.5 * fine) * (1.0 - pits * 0.45 * fine);
		return bright * mix(vec3(1.0), vec3(1.6, 1.0, 0.66), rust * 0.75) * (1.0 - soot * 0.4);
	}
	if (wax) {
		float runs = murk(at / vec3(0.006, 0.05, 0.006) + 19.0) - 0.5;
		float clouds = murk(at / 0.012 + 31.0) - 0.5;
		// What is fine on a candle would be coarse on one as tall as a man.
#ifdef SHADED
		float great = smoothstep(2.0, 4.0, length(fwidth(vAt)) / max(length(fwidth(at)), 1e-6));
#else
		float great = 0.0;
#endif
		float pits = smoothstep(0.66, 0.85, murk(at / 0.0035 + 43.0)) * (1.0 - great);
		float char = smoothstep(-0.018, -0.004, at.y + clouds * 0.008) * (1.0 - smoothstep(0.004, 0.016, length(at.xz)));
		return mix(vec3(1.05, 1.0, 0.94), vec3(1.1, 0.84, 0.58) + vec3(0.8, 0.28, 0.02) * exp(at.y / 0.07), great) * (1.0 + runs * 0.5 * less + clouds * 0.3 * less) * (1.0 - pits * 0.25 * fine) * (1.0 - char * 0.6);
	}
	// Along the stick, and a little askew.
	vec3 lie = vec3(at.x + at.y * 0.05, at.y, at.z);
	float strands = murk(lie / vec3(0.0035, 0.07, 0.0035) + 71.0) - 0.5;
	float threads = murk(lie / vec3(0.0016, 0.025, 0.0016) + 83.0) - 0.5;
	float split = smoothstep(0.68, 0.8, murk(lie / vec3(0.005, 0.045, 0.005) + 97.0));
	return vec3((1.0 + strands * 0.9 * less + threads * 0.6 * fine) * (1.0 - split * 0.6 * less) * (0.85 + murk(at / 0.05 + 5.0) * 0.3) * (1.0 - soot * 0.65));
}
#endif
#ifdef BURNS
/** How far the burning front is past a place on a fern, after "Burning" by gennai; under 0 it is still to come. */
float eaten(vec3 at) {
	float field = clamp(at.y / 0.35, 0.0, 1.0) * 0.45 + (murk(at * 11.0) * 0.6 + murk(at * 31.0 + 7.1) * 0.4) * 0.55;
	return mix(-0.12, 1.5, vBurnt) - field;
}
#endif
#ifdef GRAIN
uniform float uGrain;
/** How bright old bone is at a place on its picture, in metres: pitted, cracked and rough, each gone before it is finer than a pixel. */
float weathered(vec2 at) {
	vec2 dx = dFdx(at), dy = dFdy(at);
	float pixel = max(length(dx), length(dy));
	float rough = murk(vec3(at / 0.009, 1.5)) - 0.5;
	// Pits lie together, where it has weathered most.
	float pits = smoothstep(0.5, 0.85, murk(vec3(at / 0.012, 5.5))) * smoothstep(0.45, 0.75, murk(vec3(at / 0.09, 7.5)));
	// A crack runs where two noises cross, here and there.
	vec2 bent = at + (vec2(murk(vec3(at / 0.02, 11.5)), murk(vec3(at / 0.02, 17.5))) - 0.5) * 0.014;
	float line = abs(murk(vec3(bent / 0.13, 23.5)) - 0.5);
	float crack = (1.0 - smoothstep(0.0, 0.022, line)) * smoothstep(0.4, 0.65, murk(vec3(at / 0.14, 31.5)));
	float stain = murk(vec3(at / 0.11, 41.5)) - 0.5;
	float fine = 1.0 - smoothstep(0.004, 0.011, pixel), less = 1.0 - smoothstep(0.008, 0.02, pixel);
	return (1.0 + rough * 0.62 * fine + stain * 0.4) * (1.0 - pits * 0.4 * less) * (1.0 - crack * 0.5 * less);
}
#endif
#ifdef RELIEF
/** A place as the first level has it, or the stone would change where stairs go from one to the next. */
vec3 home() {
	return vAt - floor(vAt.x / ${(APART * SPAN).toFixed(1)} + 0.5) * vec3(${(APART * SPAN).toFixed(1)}, ${(FALL * 2).toFixed(1)}, 0.0);
}

/** The stone of each floor: what it is tinted, and how much. */
const vec4 STONES[${FLOORS.length}] = vec4[${FLOORS.length}](${FLOORS.map(({ stone }) => `vec4(${[...(stone?.tint ?? [1, 1, 1]), stone?.much ?? 0].map((v) => v.toFixed(3)).join()})`).join()});

const float PALEST = 0.72;
/** The colour a floor's stone is nearer to, and how much. Half way between two floors it has neither's, so that where stairs turn it is the same in both. */
vec4 strain(float tile) {
	if (tile > 1.0 && tile != 4.0 && tile != 5.0) return vec4(0.0);
	float depth = floor(vAt.x / ${(APART * SPAN).toFixed(1)} + 0.5) - vFoot / ${(FALL * 2).toFixed(1)};
	float level = clamp(floor(depth + 0.5), 0.0, ${(FLOORS.length - 1).toFixed(1)});
	vec4 own = STONES[int(level)];
	return vec4(own.rgb, own.a * (1.0 - smoothstep(0.1, 0.5, abs(depth - level))));
}

/** How damp it is hereabouts, for moss: in patches, and most of all low on a wall. */
float damp(float tile) {
	// Only stone grows any, and what is walked on only in its joints.
	if (tile == 2.0 || tile == 3.0 || tile > 5.0) return -9.0;
	vec3 at = home();
	// Blood does not know the stairs it lies on.
	float high = vFoot == 0.0 && vAt.y < -0.1 ? 1.6 : vAt.y - vFoot;
	return murk(at * 0.8) * 0.65 + murk(at * 3.1 + 7.0) * 0.35 + (tile == 0.0 ? -0.16 : tile == 5.0 ? -0.2 : 0.16 * (1.0 - smoothstep(0.0, 1.6, high)) - 0.04);
}

/** A pixel's worth of stone, lit, by four lines of sight: with one, far texels would sparkle. Writes how deep they end. Of a stain, the light on the stone under it. */
vec3 stone() {
	vec3 lamps[${LAMPS}];
	vec3 ways[${LAMPS}];
	for (int i = 0; i < ${LAMPS}; i++) {
		vec3 to = uLamps[i].xyz - vAt;
		float near = max(0.0, 1.0 - length(to) / max(uLamps[i].w, 0.001));
		ways[i] = normalize(to);
		lamps[i] = uLampColors[i] * near * near;
	}
	lamps[0] *= reaches(uShade0, uLamps[0], uShadeWays[0]);
	lamps[1] *= reaches(uShade1, uLamps[1], uShadeWays[1]);
	vec4 burning = hearths(vAt);
	ivec2 page = textureSize(uRelief, 0);
	float tiles = float(page.x) / float(page.y);
	float tile = floor(vUv.x * tiles);
	vec2 ux = dFdx(vUv), uy = dFdy(vUv);
	vec3 gx = dFdx(vGaze), gy = dFdy(vGaze);
#ifdef STAIN
	vec2 sx = dFdx(vSpot), sy = dFdy(vSpot), rx = dFdx(vRun), ry = dFdy(vRun);
	float shapes = float(textureSize(uBlood, 0).x / textureSize(uBlood, 0).y);
	vec2 fold = vec2(0.5 / shapes, 0.5);
#endif
	// Where it has flattened, joints are kept as dark as their depth made them, or they would be seen to darken on coming near.
	float pale = texture2D(uRelief, vUv).r * (1.0 - relieved()) * 0.6;
	vec4 kind = strain(tile);
	// Little grows this far down.
	float wet = damp(tile) - kind.a * 0.1;
	float worn = 0.82 + 0.36 * murk(home() * 0.55 + 31.0);
	// Each texel breaks up into smaller ones with grain on them, the rough rock's own or that of wood or iron, at every distance, or their size would be seen to change.
	float tall = 1.0 / (${FINER} * max(length(ux * vec2(page)), length(uy * vec2(page))));
	float seen = smoothstep(0.4, 1.2, tall);
	float tuft = 0.5;
	vec3 sum = vec3(0.0);
	float on = 0.0;
	float kin = tile == 2.0 || tile == 6.0 ? 6.0 : tile == 3.0 ? 3.0 : 5.0;
	float usual = dot(textureLod(map, vec2((kin + 0.5) / tiles, 0.5), 6.0).rgb, vec3(0.333));
	for (int k = 0; k < 4; k++) {
		vec2 off = vec2(k < 2 ? -0.125 : 0.125, (k & 1) == 0 ? -0.375 : 0.375);
		if (k > 1) off = off.yx;
		vec2 uv = vUv + ux * off.x + uy * off.y;
		vec3 face = normalize(vFace);
		float deep;
		float went = sink(uv, vGaze + gx * off.x + gy * off.y, tile, tiles, face, deep);
		on += went * 0.25;
		vec3 light = uAmbient * (0.75 + 0.25 * face.y) + ${glow('face', 'cameraPosition - vAt')};
		light += vLight;
		for (int i = 0; i < ${LAMPS}; i++) light += lamps[i] * (0.25 + 0.75 * max(0.0, dot(face, ways[i])));
		light += uHearthLight * (0.25 * burning.w + 0.75 * max(0.0, dot(face, burning.xyz)));
		light = min(light * (1.0 - 0.25 * deep) * (1.0 - pale), vec3(1.6));
#ifdef STAIN
		vec2 lies = vSpot + sx * off.x + sy * off.y + (vRun + rx * off.x + ry * off.y) * went;
		float thick = max(abs(lies.x), abs(lies.y)) < 1.0 ? textureGrad(uBlood, vec2(vShape + 0.5, 0.5) * vec2(1.0 / shapes, 1.0) + lies * fold, sx * fold, sy * fold).r : 0.0;
		// It gathers in the joints.
		thick += step(0.2, thick) * deep * 0.2;
		stained += smoothstep(0.3, 0.42, thick) * 0.25;
		depth += thick * 0.25;
		sum += light;
#else
		vec3 spot = vAt + (vAt - cameraPosition) * went;
		vec2 size = vec2(page);
		vec2 fine = floor(uv * size * ${FINER});
		vec2 rough = (mod(fine, size.y) + 0.5) / size;
		vec3 rock = textureGrad(map, vec2(rough.x + kin / tiles, rough.y), ux * ${FINER}, uy * ${FINER}).rgb;
		float grain = clamp(dot(rock, vec3(0.333)) / max(usual, 0.01), 0.3, 2.2);
		// Pits and scratches are dirtier than the rest is bright.
		grain = mix(1.0, grain, tile >= ${Tile.book.toFixed(1)} ? 0.35 : grain < 1.0 ? 0.85 : 0.6);
		vec3 color = crisp((fine + 0.5) / size / ${FINER}, 0.8).rgb * grain;
		if (k == 0) tuft = murk(spot / 0.03);
		float stray = mix(0.5, speck(ivec3(fine, 3)), seen) * 0.5 + tuft * 0.5;
		// Out of the joints and over the stones, two texels at a time.
		float moss = smoothstep(0.64, 0.82, wet + max(deep, texture2D(uRelief, uv).r * (1.0 - relieved())) * 0.3 + (stray - 0.5) * 0.16);
		// Bright where it stands out to the light, and dark below.
		vec3 green = mix(vec3(0.15, 0.18, 0.06), vec3(0.52, 0.58, 0.16), clamp((1.0 - deep) * 0.9 - 0.45 + stray * 0.6, 0.0, 1.0));
		// However pale, it stays short of white, so that its joints are seen right under a torch.
		color = mix(color, PALEST * (1.0 - exp(-dot(color, vec3(0.333)) * kind.rgb / PALEST)), kind.a);
		color = mix(color * worn, green * (0.35 + dot(color, vec3(0.75))), moss * 0.85);
		sum += color * light;
#endif
	}
	float far = -vAway * (1.0 + on);
#ifdef STAIN
	// Over what it lies on, which is as deep.
	far += 0.004 - 0.001 * far;
#endif
	// Seen through a portal, how deep it is goes by where in the view it is too.
	vec2 aside = (viewMatrix * vec4(vAt, 1.0)).xy * far / -vAway;
	gl_FragDepth = 0.5 - 0.5 * (projectionMatrix[0][2] * aside.x + projectionMatrix[1][2] * aside.y + projectionMatrix[2][2] * far + projectionMatrix[3][2]) / far;
	return sum * 0.25;
}
#endif
void main() {
#ifdef BURNS
	float gone = vBurnt < 0.0 ? -1.0 : eaten(vStem);
	// All but the stubs falls to ash.
	if (gone > 0.4 && vStem.y > 0.015 + 0.04 * murk(vStem * 60.0)) discard;
#endif
#ifdef STAIN
#ifdef RELIEF
	vec3 under = stone();
#else
	vec3 under = vLight;
#ifdef SHADED
	under += vCast[0] * reaches(uShade0, uLamps[0], uShadeWays[0]) + vCast[1] * reaches(uShade1, uLamps[1], uShadeWays[1]);
#endif
	float shapes = float(textureSize(uBlood, 0).x / textureSize(uBlood, 0).y);
	vec2 fold = vec2(0.5 / shapes, 0.5);
	depth = max(abs(vSpot.x), abs(vSpot.y)) < 1.0 ? textureGrad(uBlood, vec2(vShape + 0.5, 0.5) * vec2(1.0 / shapes, 1.0) + vSpot * fold, dFdx(vSpot) * fold, dFdy(vSpot) * fold).r : 0.0;
	stained = smoothstep(0.3, 0.42, depth);
#endif
	vec4 texel = vec4(1.0);
#elif defined(RELIEF)
	vec4 texel = vec4(stone(), 1.0);
#elif defined(CRISP)
	vec4 texel = crisp(vUv, 0.0);
#else
	// One size of picture sharper than it would take: so few pixels cover a far face that its eyes blur away.
	vec4 texel = texture2D(map, vUv, -1.0);
#endif
#ifdef CUT
	// Each strand's edge is spread over a pixel's samples, so it is neither jagged nor sorted.
	float cover = clamp((texel.a - 0.4) / max(fwidth(texel.a), 0.001) + 0.5, 0.0, 1.0);
	if (cover < 0.1) discard;
#else
	float cover = 1.0;
#endif
	vec3 base = texel.rgb * uTint;
#ifdef GLASS
	// From without they are lit by what burns within, and from within by the day.
	bool without = vUv.y > 0.5;
	float turned = without ? uPanes.x : 1.0 - uPanes.y;
	base = mix(base, crisp(vUv + vec2(0.5, 0.0), 0.0).rgb, turned);
#endif
#ifdef ORE
	// It has run down the rock from the seam, in patches.
	float ran = murk(vAt * vec3(5.0, 2.2, 5.0)) * 0.6 + murk(vAt * vec3(17.0, 6.0, 17.0) + 9.0) * 0.4;
	base = mix(base, vStain.rgb * dot(base, vec3(0.333)) * 2.6, vStain.a * smoothstep(0.62, 0.3, ran + 0.35 - 0.45 * vStain.a));
#endif
#ifdef GRAIN
	base *= weathered(vUv * uGrain);
#endif
#ifdef WROUGHT
	float made = floor(vUv.x * ${TILES.toFixed(1)});
	bool wax = made == ${Tile.bone.toFixed(1)};
	// Its picture is coarse for something so small.
	if (wax) base = vec3(0.73, 0.68, 0.54) * uTint;
#ifdef RELIEF
	// Thick old glass: dark but for its edges, dusty above, with a glint of each lamp.
	if (made == ${Tile.leaf.toFixed(1)} || made == ${Tile.clay.toFixed(1)}) {
		vec3 n = normalize(vFace), eye = normalize(cameraPosition - vAt);
		float rim = pow(1.0 - abs(dot(n, eye)), 2.0);
		float dust = smoothstep(0.45, 0.75, murk(vAt / 0.03)) * (0.35 + 0.65 * max(n.y, 0.0));
		vec3 hue = made == ${Tile.leaf.toFixed(1)} ? vec3(0.10, 0.30, 0.12) : vec3(0.36, 0.18, 0.05);
		float lit = dot(texel.rgb, vec3(0.333)) / 0.3;
		base = (hue * (0.45 + 1.7 * rim) + vec3(0.30, 0.27, 0.2) * dust * 0.5) * clamp(lit, 0.25, 1.6);
		for (int i = 0; i < ${LAMPS}; i++) {
			vec3 to = uLamps[i].xyz - vAt;
			float near = max(0.0, 1.0 - length(to) / max(uLamps[i].w, 0.001));
			base += uLampColors[i] * near * (pow(max(0.0, dot(n, normalize(normalize(to) + eye))), 48.0) * 0.9 + rim * hue * 0.5) * (1.0 - dust * 0.7);
		}
	} else
#endif
	base *= wrought(vOwn, made == ${Tile.steel.toFixed(1)}, wax);
	// The flame shines down into it, and is itself what is above.
	if (wax) base += vec3(0.62, 0.36, 0.14) * exp(vOwn.y / 0.028);
	if (wax && vOwn.y > 0.0) base = mix(mix(vec3(0.4, 0.34, 0.55), vec3(1.25, 1.0, 0.46), smoothstep(0.001, 0.009, vOwn.y)), vec3(1.25, 0.55, 0.1), smoothstep(0.024, 0.054, vOwn.y));
#endif
#ifdef BLOOD
#ifdef STAIN
#ifdef SOOT
	cover = smoothstep(0.08, 0.85, depth + (murk(vAt * 9.0) * 0.6 + murk(vAt * 34.0) * 0.4 - 0.5) * 0.7 * smoothstep(0.0, 0.3, depth)) * 0.9 * vDry * (1.0 - vFog);
	if (cover < 0.02) discard;
#else
	if (stained < 0.5) discard;
#endif
	// There is nothing of its own under it to show through.
	float blood = 1.0;
	float thick = min(depth, 1.0);
#else
	vec2 worn = texture2D(uBlood, vUv).rg;
	float thick = worn.r;
	float blood = smoothstep(0.3, 0.42, thick);
#endif
	base = mix(base, mix(mix(vec3(0.5, 0.03, 0.03), vec3(0.24, 0.0, 0.01), smoothstep(0.35, 0.9, thick)), vec3(0.27, 0.085, 0.06), vDry), blood);
#ifdef SOOT
	base = vec3(0.035, 0.03, 0.027);
#elif !defined(STAIN)
	float burnt = smoothstep(0.3, 0.6, worn.g);
	float crust = 0.5;
	if (worn.g > 0.02) {
		crust = murk(vec3(vUv * 190.0, 3.5));
		// Browned about it, black within, and grey with ash where it is worst.
		base *= mix(vec3(1.0), vec3(0.5, 0.34, 0.24), smoothstep(0.05, 0.35, worn.g));
		base = mix(base, mix(vec3(0.085, 0.065, 0.055) * (0.4 + 1.3 * crust), vec3(0.24, 0.225, 0.21), smoothstep(0.5, 0.8, crust) * smoothstep(0.6, 1.0, worn.g) * 0.6), burnt * 0.94);
		blood *= 1.0 - burnt;
	}
#endif
#endif
#ifdef BURNS
	if (vBurnt >= 0.0) {
		float crumbs = murk(vStem * 85.0);
		base *= mix(vec3(1.0), vec3(0.62, 0.36, 0.16), smoothstep(-0.3, 0.0, gone) * 0.85);
		base = mix(base, mix(vec3(0.03, 0.025, 0.022) * (0.6 + 1.2 * crumbs), vec3(0.16, 0.155, 0.15), smoothstep(0.3, 0.6, gone) * crumbs), smoothstep(0.0, 0.1, gone));
	}
#endif
#ifdef STAIN
	vec3 light = under;
#elif defined(RELIEF)
	vec3 light = vec3(1.0);
#else
	vec3 light = vLight;
#ifdef SHADED
	light += vCast[0] * reaches(uShade0, uLamps[0], uShadeWays[0]) + vCast[1] * reaches(uShade1, uLamps[1], uShadeWays[1]);
#endif
#ifdef LINED
	if (!gl_FrontFacing) light = vUnder;
#endif
#endif
	light = min(light, vec3(1.15));
#ifdef GLASS
	light = without ? mix(light, vec3(2.2), turned) : mix(vec3(0.9), light, turned);
#endif
#ifdef BLOOD
	// Polished metal under it does not shine through.
	light = mix(light, min(light, vec3(1.0)), blood);
#endif
	vec3 color = base * mix(light, vec3(1.0), uGlow);
#ifdef BLOOD
	color += min(vGloss, vec3(1.0)) * blood * thick * (1.0 - vDry) * 0.45;
#endif
	// One palette for all that is in a place.
	color = mix(vec3(dot(color, vec3(0.3, 0.55, 0.15))), color, uTone.x) * uGrade;
	color = mix(color, color * color * (3.0 - 2.0 * min(color, vec3(1.0))), uTone.y);
#ifdef GLASS
	if (without) color = min(color, vec3(1.0)) * mix(1.0, 0.8, turned);
#endif
#if defined(BLOOD) && !defined(STAIN)
	// What was lately on fire still glows in its cracks, and where the char ends.
	float live = 1.0 - smoothstep(0.5, 5.0, uNow - uSinged);
	if (live > 0.0 && worn.g > 0.02) {
		float crack = smoothstep(0.88, 0.98, 1.0 - abs(2.0 * murk(vec3(vUv * 95.0, 9.5)) - 1.0)) * burnt * 0.8;
		float rim = (1.0 - smoothstep(0.0, 0.1, abs(worn.g - 0.38))) * crust;
		color += mix(vec3(0.9, 0.2, 0.02), vec3(1.0, 0.6, 0.2), crust) * max(crack, rim) * live * (0.75 + 0.25 * sin(uNow * 7.0 + vUv.x * 60.0));
	}
#endif
#ifdef BURNS
	if (vBurnt >= 0.0 && vBurnt < 1.0) {
		float front = 1.0 - smoothstep(0.0, 0.12, abs(gone - 0.04));
		float crack = smoothstep(0.85, 0.97, 1.0 - abs(2.0 * murk(vStem * 48.0) - 1.0)) * smoothstep(0.06, 0.2, gone);
		float lives = 0.7 + 0.6 * murk(vStem * 40.0 + vec3(0.0, -uNow * 3.0, 0.0));
		color += (mix(vec3(1.0, 0.28, 0.03), vec3(1.0, 0.85, 0.35), front * front) * front + vec3(1.0, 0.28, 0.03) * crack * 0.8) * lives * (1.0 - smoothstep(0.85, 1.0, vBurnt));
	}
#endif
#ifdef HEATS
	// The blade is the left quarter of the sword's picture, from its point at the top; it glows most some way up.
	if (vUv.x < 0.25) {
		float up = vUv.y;
		float hot = clamp(uHeat * (1.25 - 1.5 * abs(up - 0.55)) + (fract(sin(dot(floor(vUv * 128.0), vec2(12.9898, 78.233))) * 43758.5453) - 0.5) * 0.12 * uHeat, 0.0, 1.0);
		vec3 ember = mix(vec3(0.45, 0.03, 0.0), mix(vec3(1.0, 0.28, 0.02), vec3(1.0, 0.72, 0.3), smoothstep(0.6, 1.0, hot)), smoothstep(0.15, 0.65, hot));
		color = mix(color, ember, smoothstep(0.05, 0.5, hot) * 0.85);
	} else {
		float hot = uHilt * (0.8 + 0.4 * fract(sin(dot(floor(vUv * 128.0), vec2(12.9898, 78.233))) * 43758.5453));
		color = mix(color, mix(vec3(0.4, 0.04, 0.01), vec3(1.0, 0.36, 0.05), smoothstep(0.5, 1.1, hot)), smoothstep(0.15, 1.0, hot) * 0.7);
	}
#endif
	color = mix(color, uFog, vFog);
	ivec2 p = ivec2(gl_FragCoord.xy) & 3;
#if defined(BAKED) || defined(GLASS)
	// What its corners are dark by is laid on them: the screen's guess at it, which slides as the eye does, is kept off. It would have panes set deep in a wall glow less, too.
	cover = 0.0;
#endif
	gl_FragColor = vec4(floor(color * SHADES + (BAYER[p.x][p.y] + 0.5) / 16.0) / SHADES, cover);
}`;

const white = new DataTexture(new Uint8Array([255, 255, 255, 255]), 1, 1, RGBAFormat);
white.needsUpdate = true;

/** Blood on a surface: how thick, in its own picture's layout, and when it was last wet. */
export interface Blood {
	mask: { value: Texture };
	born: { value: number };
	/** When fire last charred it; how much is the picture's second colour. */
	singed?: { value: number };
}

/** How deep each texel of a picture lies below its face, as a share of the deepest, in metres. */
export interface Relief {
	map: Texture;
	deepest: number;
}

export interface Surface {
	/** One whose `userData.bone` says how many metres it would be across is drawn as old bone. */
	map?: Texture;
	tint?: number;
	/** 1 ignores the light. */
	glow?: number;
	/** How brightly polished metal catches a lamp. */
	shine?: number;
	/** Leaves out the picture's clear parts and shows both faces, for hair. */
	cut?: boolean;
	/** Blends texels, for things that move. */
	smooth?: boolean;
	/** Where the model's world sits in the room's; the hands pass their camera's. */
	place?: Matrix4;
	blood?: Blood;
	/** All blood, lying on a level sunk by `relief`; its geometry is Stains'. */
	stain?: boolean;
	/** Makes those stains what fire has left black. */
	soot?: boolean;
	/** Sinks the picture's texels into it. Its geometry says which way they run, in `aAlong` and `aRise`. */
	relief?: Relief;
	/** Is rock about ore, whose geometry says what that has coloured it, in `aStain`. */
	stained?: boolean;
	/** Puts a grain on wood and iron of the page that are too small for its own. The flame is at the origin, and all of it full size, unless it says otherwise. */
	wrought?: boolean | { flame: number; size: number };
	/** Is a sword whose blade can be made to glow, by `uHeat`, and its hilt, by `uHilt`, 0 to 1. */
	heats?: boolean;
	/** Is ferns, whose geometry says where each grows and when it was lit. */
	burns?: boolean;
	/** A building with how much of the open air each corner sees: the sky and the first so many lamps light it as much. */
	open?: number;
	/** What more lights such a building where none of the open air is seen, and how much of that its roof has from under it, eaves and all. */
	warm?: { value: Vector4 };
	/** Is hair on a sheet whose red runs root to tip: the tips sway. */
	hair?: boolean;
	/** Has how dark its corners are laid on it, so is not darkened about them again; never with `cut`. */
	baked?: boolean;
	/** Is cloth hung from the hips, swung by these; see `Drape`. */
	drape?: Vector3[];
	/** Is window glass, by how much it glows and how much day there is, 0 to 1; its picture is laid out as `glass` says. */
	panes?: { value: Vector2 };
}

export function surface({ map = white, tint = 0xffffff, glow = 0, shine = 0, smooth = false, cut = false, place, blood, stain = false, relief, stained = false, wrought = false, heats = false, soot = false, burns = false, open, warm, hair = false, baked = false, drape, panes }: Surface = {}): ShaderMaterial {
	// Mipmaps keep far texels from sparkling. `smooth` also blends near ones, which would otherwise crawl
	// over a moving body; without it the shader keeps them hard.
	map.magFilter = LinearFilter;
	map.minFilter = LinearMipmapLinearFilter;
	map.anisotropy = smooth ? 1 : 8;
	map.generateMipmaps = true;
	// Once is enough: each copy of a body would send its whole picture again. One still on its way says so itself.
	if (!map.version && map.image) map.needsUpdate = true;
	// The shader works in the picture's own values, as the hardware did.
	map.colorSpace = NoColorSpace;
	if (relief) {
		relief.map.magFilter = LinearFilter;
		relief.map.minFilter = LinearMipmapLinearFilter;
		relief.map.generateMipmaps = true;
	}
	return new ShaderMaterial({
		// The hands are drawn in a space of their own, where the room's bodies are not.
		defines: { ...(!place && { SHADED: 1 }), ...(!smooth && { CRISP: 1 }), ...(cut && { CUT: 1 }), ...(blood && { BLOOD: 1 }), ...(stain && { STAIN: 1 }), ...(relief && { RELIEF: 1 }), ...(stained && { ORE: 1 }), ...(map.userData.bone && { GRAIN: 1 }), ...(wrought && { WROUGHT: 1 }), ...(heats && { HEATS: 1 }), ...(soot && { SOOT: 1 }), ...(burns && { BURNS: 1 }), ...(open && { OPEN: open }), ...(open && baked && !cut && { LINED: 1 }), ...(hair && { HAIR: 1 }), ...(baked && !cut && { BAKED: 1 }), ...(drape && { DRAPE: 1 }), ...(panes && { GLASS: 1 }) },
		// A roof is one sheet, seen from under it too.
		side: cut || (open && baked) ? DoubleSide : FrontSide,
		alphaToCoverage: cut,
		// Stains lie over each other in the order they fell.
		depthWrite: !stain,
		// One sunk by a relief sets its own depth; another would flicker with the face it lies on.
		...(stain && !relief && { polygonOffset: true, polygonOffsetFactor: -1, polygonOffsetUnits: -4 }),
		transparent: soot,
		vertexShader: vertex,
		fragmentShader: fragment,
		uniforms: {
			...scene,
			map: { value: map },
			uTint: { value: new Color().setHex(tint, NoColorSpace) },
			uGlow: { value: glow },
			uShine: { value: shine },
			...(heats && { uHeat: { value: 0 }, uHilt: { value: 0 } }),
			uPlace: { value: place ?? new Matrix4() },
			...(blood && { uBlood: blood.mask, uBorn: blood.born, uSinged: blood.singed ?? { value: -99 } }),
			...(map.userData.bone && { uGrain: { value: map.userData.bone } }),
			...(wrought && { uMade: { value: wrought === true ? new Vector2(0, 1) : new Vector2(wrought.flame, wrought.size) } }),
			...(relief && { uRelief: { value: relief.map }, uDeepest: { value: relief.deepest } }),
			...(drape && { uDrape: { value: drape } }),
			...(open && { uWarm: warm ?? { value: new Vector4(0, 0, 0, 0) } }),
			...(panes && { uPanes: panes }),
		},
	});
}
