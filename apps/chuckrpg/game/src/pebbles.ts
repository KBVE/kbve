import { ShaderMaterial, type Texture } from 'three';
import { roots } from './blades';
import { BASE, burns, EDGE, finish, heavens, murk, shaded, sky, SPARED, STILL, type Sun } from './day';
import { lush } from './lush';
import { LAMPS, scene as shared } from './psx';
import { CELL, CROWNS, FINE } from './valley';

/** How far apart the spots that may hold a stone are, and out to where they lie, in metres. Past that one is a pixel or less. */
export const PEBBLES = { each: 0.55, reach: 30 } as const;

/** One stone: a squat lump of a dozen faces about its middle, a unit across. */
export function pebble(): { corner: number[]; index: number[] } {
	const corner = [0, 1, 0, 0, -1, 0];
	const index: number[] = [];
	const ROUND = 5;
	for (let i = 0; i < ROUND; i++) {
		const a = (i / ROUND) * Math.PI * 2;
		corner.push(Math.cos(a), 0.15 * (i % 2 ? 1 : -1), Math.sin(a));
	}
	for (let i = 0; i < ROUND; i++) {
		const [a, b] = [2 + i, 2 + ((i + 1) % ROUND)];
		index.push(0, b, a, 1, a, b);
	}
	return { corner, index };
}

/** Small stones in the grass, more of them where the ground is bare or broken. Each stands on a spot of a grid that goes along with whoever looks. */
export const pebbles = (sun: Sun, crowns: Texture): ShaderMaterial =>
	new ShaderMaterial({
		...SPARED,
		uniforms: { ...heavens, ...sun.uniforms, uLie: { value: null }, uMeadow: { value: null }, uGrown: { value: 0 }, uLush: lush, uCrowns: { value: crowns }, uLamps: shared.uLamps, uLampColors: shared.uLampColors, uBurns: { value: burns } },
		vertexShader: /* glsl */ `
precision highp sampler2DArray;
attribute vec2 aSpot;
uniform sampler2D uCrowns;
uniform float uGrown;
uniform vec3 uSkylight;
uniform vec3 uBurns;
uniform vec4 uLamps[${LAMPS}];
uniform vec3 uLampColors[${LAMPS}];
varying vec3 vAt;
varying vec3 vFace;
varying vec3 vTint;
varying vec3 vLight;
varying vec3 vOver;
${sky}
${murk}
${roots}
void main() {
	gl_Position = vec4(0.0, 0.0, 2.0, 1.0);
	vAt = vFace = vTint = vLight = vOver = vec3(0.0);
	ivec2 spot = ivec2(aSpot) + ivec2(floor(cameraPosition.xz / ${PEBBLES.each.toFixed(2)}));
	vec4 own = chances(spot, 11u);
	vec2 at = (vec2(spot) + own.xy) * ${PEBBLES.each.toFixed(2)};
	float far = length(at - cameraPosition.xz);
	if (uGrown <= 0.0 || far > ${PEBBLES.reach.toFixed(1)} - own.w * 6.0 || max(abs(at.x - uNear.x), abs(at.y - uNear.y)) > ${(FINE - CELL).toFixed(1)}) return;
	vec4 grows = texture(uMeadow, (at - uNear + ${FINE.toFixed(1)}) / ${(FINE * 2).toFixed(1)});
	float bad = grows.r, under = grows.a;
	// A few anywhere, many on bare ground and about it, gathered where the ground is broken rather than strewn evenly.
	float gathered = smoothstep(0.45, 0.8, textureLod(uMurk, at / 3.7 + 0.29, 0.0).r);
	// The road's paving has few: its verge counts as bare, but its middle is swept.
	float paved = 1.0 - smoothstep(1.2, 1.6, lies(at, 0).y);
	if (own.z > (0.03 + bad * 0.22 + gathered * 0.1 + under * 0.05) * (1.0 - paved * 0.8)) return;
	vec4 lie = lies(at, 0);
	vec4 seen = projectionMatrix * viewMatrix * vec4(at.x, lie.x, at.y, 1.0);
	if (seen.w < -0.5 || abs(seen.x) > seen.w + 0.6 || abs(seen.y) > seen.w + 0.6) return;
	vec3 ground = normalize(lies(at, 1).xyz);
	vec4 more = chances(spot, 12u);
	float r = mix(0.025, 0.1, more.x * more.x) * (1.0 + bad * 0.4);
	float turn = more.y * 6.2832;
	vec3 shape = vec3(position.x * mix(0.8, 1.3, more.z), position.y * mix(0.4, 0.7, more.w), position.z);
	shape.xz = mat2(cos(turn), sin(turn), -sin(turn), cos(turn)) * shape.xz;
	// It lies a third in the ground, tipped as the ground is.
	vec3 side = normalize(cross(ground, vec3(0.0, 0.0, 1.0)));
	vec3 ahead = cross(side, ground);
	vec3 root = vec3(at.x, lie.x - r * 0.3 * mix(0.4, 0.7, more.w), at.y);
	vAt = root + (side * shape.x + ground * shape.y + ahead * shape.z) * r;
	gl_Position = projectionMatrix * viewMatrix * vec4(vAt, 1.0);
	vFace = normalize(side * position.x + ground * position.y * 1.6 + ahead * position.z);
	vec3 grey = mix(vec3(0.34, 0.33, 0.3), vec3(0.44, 0.39, 0.32), own.y);
	vTint = grey * mix(0.7, 1.15, more.z) * mix(vec3(1.0), vec3(0.86, 0.95, 0.78), smoothstep(0.6, 0.9, own.x) * (1.0 - bad));
	vLight = uSkylight * (1.0 - 0.4 * under) + uBurns * lies(at, 1).w;
	for (int i = ${STILL}; i < ${LAMPS}; i++) {
		vec3 by = uLamps[i].xyz - vAt;
		float near = max(0.0, 1.0 - length(by) / max(uLamps[i].w, 0.001));
		vLight += uLampColors[i] * near * near * 0.8;
	}
	vOver = vec3(lie.zw, texture(uCrowns, (at - uNear + uKey.xz / max(uKey.y, 0.12) * ${CROWNS.high.toFixed(1)}) / ${(CROWNS.out * 2).toFixed(1)} + 0.5).r);
}`,
		fragmentShader: /* glsl */ `
uniform float uAngle;
uniform vec3 uSunlight;
varying vec3 vAt;
varying vec3 vFace;
varying vec3 vTint;
varying vec3 vLight;
varying vec3 vOver;
${sky}
${finish}
${shaded}
void main() {
	vec3 gaze = vAt - cameraPosition;
	float far = length(gaze);
	vec3 way = gaze / far;
	vec3 n = normalize(vFace);
	float over = smoothstep(vOver.x - ${EDGE}, vOver.x + ${EDGE}, uAngle) * (1.0 - smoothstep(vOver.y - ${EDGE}, vOver.y + ${EDGE}, uAngle));
	float sunny = 0.0;
	if (over > 0.0) {
		sunny = over * shaded(vAt + uKey * 0.04, 1.0 - 0.8 * vOver.z, 1.2) * max(0.0, dot(n, uKey));
		sunny *= 1.0 - 0.72 * heap(vAt.xz / ${BASE.toFixed(1)} + uKey.xz / max(uKey.y, 0.14) * 1.2);
	}
	// Its foot is in the grass's shade.
	float low = smoothstep(-0.2, 0.6, n.y);
	vec3 color = vTint * (vLight * (0.55 + 0.45 * n.y) * mix(0.55, 1.0, low) + uSunlight * 1.05 * sunny);
	gl_FragColor = vec4(few(hazy(graded(color), way, far)), 1.0);
}`,
	});
