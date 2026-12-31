import { BufferAttribute, BufferGeometry, DataTexture, DoubleSide, InstancedBufferAttribute, InstancedBufferGeometry, Mesh, RGBAFormat, ShaderMaterial, Vector3, type Texture } from 'three';
import { Sighted } from './sighted';
import { roots } from './blades';
import { burns, finish, heavens, murk, shaded, sky, SPARED, wind, type Sun } from './day';
import { paged, rooted } from './flora';
import { file } from './files';
import { chance } from './masonry';
import { LAMPS, scene as shared } from './psx';
import baked from './reeds.json';
import { roll } from './relief';
import { CELL, FINE, TARN, flooded, ground, shore, tarn } from './valley';

/** Each: how far apart they are tried for, from how far within the shore to how far, over how large a patch they gather, and how many of the spots in one have some. */
const BEDS = {
	bulrush: { each: 0.85, from: -4.6, to: 0.7, patch: 12, least: 0.02, much: 0.62, salt: 151 },
	lily: { each: 1.7, from: -10, to: -3.2, patch: 14, least: 0.1, much: 0.6, salt: 161 },
} as const;
type Name = keyof typeof BEDS;
/** How far off the last are drawn, in metres. */
const FAR = 320;

/** One clump: where it stands or floats, its turn and its size. */
export interface Reed {
	x: number;
	y: number;
	z: number;
	turn: number;
	size: number;
	/** Which of the shapes of its name it has. */
	pick: number;
}

/** All of a kind that grow in the tarn and on its edge. */
export function reeds(name: Name): Reed[] {
	const { each, from, to, patch, least, much, salt } = BEDS[name];
	const all: Reed[] = [];
	const [w, l] = [TARN.wide, TARN.long].map((v) => Math.ceil((v * 1.4) / each));
	for (let j = -l; j <= l; j++)
		for (let i = -w; i <= w; i++) {
			const own = (n: number) => chance(i, j, salt + n);
			const [x, z] = [TARN.x + (i + (own(0) - 0.5) * 0.9) * each, TARN.z + (j + (own(1) - 0.5) * 0.9) * each];
			const off = shore(x, z);
			if (off < from || off > to || roll(x, z, patch, salt + 5) < least || own(2) > much) continue;
			if (name === 'lily' && flooded(x, z) < 0.15) continue;
			all.push({ x, y: name === 'lily' ? tarn() + 0.015 : ground({ x, z }), z, turn: own(3) * 6.28, size: 0.75 + own(4) * 0.5, pick: Math.floor(own(6) * 64) });
		}
	return all;
}

const material = (sun: Sun, crowns: Texture, page: Texture): ShaderMaterial =>
	new ShaderMaterial({
		side: DoubleSide,
		alphaToCoverage: true,
		...SPARED,
		uniforms: { ...heavens, ...sun.uniforms, uLie: { value: null }, uMeadow: { value: null }, uGrown: { value: 0 }, uPage: { value: page }, uCrowns: { value: crowns }, uLamps: shared.uLamps, uLampColors: shared.uLampColors, uBurns: { value: burns } },
		vertexShader: /* glsl */ `
precision highp sampler2DArray;
attribute vec4 aReed;
attribute vec2 aGrows;
varying vec3 vAt;
varying vec3 vFace;
varying vec2 vLie;
varying vec3 vLight;
varying float vUp;
${sky}
${shaded}
${murk}
${wind}
${roots}
${rooted}
void main() {
	float c = cos(aReed.w), s = sin(aReed.w);
	mat2 turn = mat2(c, s, -s, c);
	vec3 to = vec3(turn * position.xz, position.y).xzy * aGrows.x;
	float high = to.y;
	vec2 at = aReed.xz;
	vec2 off = at + to.xz - cameraPosition.xz;
	float trod = 1.0 - smoothstep(0.2, 0.9, length(off));
	if (aGrows.y > 0.5) {
		// What floats rides on the ripples, and is pushed aside.
		to.xz += normalize(off + 1e-4) * trod * 0.25;
		to.y += 0.012 * sin(uNow * 1.1 + at.x * 2.0 + at.y + position.x * 2.0);
	} else {
		float gust = gusts(at, 2.0);
		to.xz += high * high * 0.34 * (leans(gust) * 0.4 + (0.3 + gust) * (uWind.xy * 0.12 * sin(uNow * 1.2 + at.x * 0.35 + at.y * 0.2) + vec2(0.05, -0.07) * sin(uNow * 2.1 + aReed.w)));
		to.xz += normalize(off + 1e-4) * trod * high * 0.45;
	}
	to += aReed.xyz;
	vec3 n = vec3(0.0, 1.0, 0.0);
	vAt = to;
	vFace = vec3(turn * normal.xz, normal.y).xzy;
	vLie = uv;
	vUp = aGrows.y > 0.5 ? 1.0 : high;
	// Past the finest ground nothing says what lies in whose shade.
	if (max(abs(at.x - uNear.x), abs(at.y - uNear.y)) < ${(FINE - CELL).toFixed(1)}) vLight = rooted(at, lies(at, 0), vec4(n, lies(at, 1).w), n, 0.0, min(1.0, high), to);
	else vLight = uSkylight + uSunlight * 1.12 * max(0.0, uKey.y);
	gl_Position = projectionMatrix * viewMatrix * vec4(to, 1.0);
}`,
		fragmentShader: /* glsl */ `
uniform sampler2D uPage;
varying vec3 vAt;
varying vec3 vFace;
varying vec2 vLie;
varying vec3 vLight;
varying float vUp;
${sky}
${finish}
void main() {
	const vec2 SIZE = vec2(512.0, 256.0);
	vec2 at = vLie * SIZE;
	vec2 wide = max(fwidth(at), vec2(1e-4));
	vec2 seam = floor(at + 0.5);
	vec4 page = textureGrad(uPage, (seam + clamp((at - seam) / min(wide, vec2(1.0)), -0.5, 0.5)) / SIZE, dFdx(vLie), dFdy(vLie));
	vec3 gaze = vAt - cameraPosition;
	float far = length(gaze);
	vec3 n = normalize(vFace) * (gl_FrontFacing ? 1.0 : -1.0);
	float facing = 0.86 + 0.26 * max(dot(n, uKey), -0.45 * dot(n, uKey)) + 0.08 * n.y;
	float among = mix(0.4, 1.1, smoothstep(0.0, 1.1, vUp));
	gl_FragColor = vec4(few(hazy(graded(page.rgb * vLight * facing * among), gaze / far, far)), 1.0);
}`,
	});

/** Bulrushes along the tarn and lilies on it, all of them always there. */
export class Reeds extends Sighted {
	readonly material: ShaderMaterial;

	constructor(sun: Sun, crowns: Texture) {
		super();
		const page = new DataTexture(new Uint8Array(4), 1, 1, RGBAFormat);
		page.needsUpdate = true;
		this.material = material(sun, crowns, page);
		paged(file('textures/reeds.png'), (full) => void (this.material.uniforms.uPage.value = full));
		const gaze = new Vector3();
		for (const name of Object.keys(BEDS) as Name[]) {
			const all = reeds(name);
			const shapes = baked.filter((b) => b.name === name);
			shapes.forEach(({ at, uv, index }, pick) => {
				const mine = all.filter((r) => r.pick % shapes.length === pick);
				const one = new BufferGeometry();
				one.setAttribute('position', new BufferAttribute(Float32Array.from(at, (v) => v / 1000), 3));
				one.setIndex(index);
				one.computeVertexNormals();
				const g = new InstancedBufferGeometry();
				for (const key of ['position', 'normal']) g.setAttribute(key, one.getAttribute(key));
				g.setAttribute('uv', new BufferAttribute(Float32Array.from(uv, (v, i) => (i % 2 ? 1 - v / 4096 : v / 4096)), 2));
				g.setAttribute('aReed', new InstancedBufferAttribute(new Float32Array(mine.flatMap(({ x, y, z, turn }) => [x, y, z, turn])), 4));
				g.setAttribute('aGrows', new InstancedBufferAttribute(new Float32Array(mine.flatMap(({ size }) => [size, name === 'lily' ? 1 : 0])), 2));
				g.setIndex(one.getIndex());
				const mesh = new Mesh(g, this.material);
				mesh.frustumCulled = false;
				g.instanceCount = mine.length;
				this.put(mesh, (camera) => {
					const [x, z] = [TARN.x - camera.matrixWorld.elements[12], TARN.z - camera.matrixWorld.elements[14]];
					camera.getWorldDirection(gaze);
					return Math.hypot(x, z) < FAR && x * gaze.x + z * gaze.z > -TARN.long * 1.5;
				});
			});
		}
	}
}
