import { BackSide, Camera, CanvasTexture, CustomBlending, Data3DTexture, DataArrayTexture, DataTexture, DepthTexture, DoubleSide, ImageLoader, LessEqualCompare, LinearFilter, LinearMipmapLinearFilter, Matrix3, Matrix4, Mesh, MeshBasicMaterial, Object3D, OneFactor, OrthographicCamera, PlaneGeometry, RGBAFormat, RepeatWrapping, Scene, ShaderMaterial, SkinnedMesh, SphereGeometry, UnsignedIntType, Vector2, Vector3, Vector4, WebGLRenderTarget, ZeroFactor, type Texture, type WebGLRenderer, type Line, type Points } from 'three';
import { lush } from './lush';
import { PRINTS, printed } from './prints';
import { bled, splashed } from './spatter';
import { AUTUMN, LEAF, SUMMER, TEXEL, ramp } from './leafage';
import { POLE, hourly, type Hour } from './clock';
import { dice } from './dungeon';
import { noise } from './fire';
import { file } from './files';
import { LAMPS, scene as shared } from './psx';
import { TILE, Tile } from './room';
import { AWAY, SIDE, SPACED, relief } from './ranges';
import { HEIGHTS } from './relief';
import { BARROWS, CROWNS, REACHES, astray } from './valley';
import { DEEP, OPEN as DOOR } from './doorway';
import { Land } from './resting';
import { sorts } from './sorts';
import { holding } from './swift';

/** Where the haze begins and where nothing is left to see, in metres. */
export const CLEAR = [40, 2000] as const;

/** How far about the player the sun throws shadows, in metres, and the texels of that map. */
export const ABOUT = 26;
const SIZE = 1536;
/** How far the sun goes before its shadows are drawn anew, in hours. Between two such places the shadows of one go over into those of the other: were they drawn from wherever it is, their texels would turn with it and every edge would swim. */
export const STEP = 1 / 30;
/** The layer of what throws a shadow, as in shadow.ts. */
const CASTS = 1;
/** And that of what throws one by its own picture. */
export const CUTS = 2;
const THROWS = (1 << CASTS) | (1 << CUTS);
/** How far nearer the sun a place is taken to be than it is, as a share of how deep its maps are, or all would shade itself: 14 cm. */
export const LIFT = 0.0012;

/** How soft the edge of a hill's shadow is, in radians of the sun's path. */
export const EDGE = '0.03';
/** The first lamp that goes about. What those before it light is already in the ground. */
export const STILL = 1;
/** What the fires along the road give at this moment. */
export const burns = new Vector3();

/** What lies on the ground, in the order of its picture's layers. */
export const Layer = { grass: 0, dirt: 1, rock: 2, paving: 3, cliff: 4, face: 5, scree: 6, turf: 7 } as const;
const LAYERS = Object.keys(Layer).length;
/** How wide what was photographed for the mountains is, in metres. */
export const SPREAD = { cliff: 8, face: 20, scree: 3, turf: 50 } as const;
/** How wide a layer lies, in metres: its texels are as large as the dungeon's. */
const WIDE = 4.8;
/** How wide the finest stone lies, that is only seen from near by, and from how near, in metres. */
const FINEST = 1.3;
const NIGH = [2.5, 9] as const;
/** Where carts have worn the road, from its middle, and how wide a rut is, in metres. */
const RUT = { at: 0.74, w: 0.15 };
/** How wide a cell of the dither the trodden ground before a barrow fades out in is, in metres. */
const TROD = 0.05;

/** How high the clouds begin, in metres of the land, and how round the sky's shell is, in those heights. */
export const BASE = 300;
const ROUND = 60;
/** How far the clouds go for each metre the air goes over the land. */
const ALOFT = 0.5;

/** The sky as it is now, for all that is under it. */
export const heavens = {
	/** Where the ground is finest, which the pictures of what lies on it are about. */
	uNear: { value: new Vector2() },
	uSunWay: { value: new Vector3() },
	uMoonWay: { value: new Vector3() },
	/** The way to whichever of them throws the shadows, and where that is on its path. */
	uKey: { value: new Vector3() },
	uAngle: { value: 0 },
	uZenith: { value: new Vector3() },
	uHaze: { value: new Vector3() },
	uGlow: { value: new Vector3() },
	uSunlight: { value: new Vector3() },
	uSkylight: { value: new Vector3() },
	uCloudlight: { value: new Vector3() },
	uNight: { value: 0 },
	uCover: { value: 0 },
	/** From the room's ways to the stars' own. */
	uStars: { value: new Matrix3() },
	uNow: shared.uNow,
	/** Which way the wind blows over the land, how hard, 0 to 1, and how fast, in metres a second; and how far the air has gone since the game began, in metres. */
	uWind: { value: new Vector4(1, 0, 0.5, 3) },
	uDrift: { value: new Vector2() },
	uNoise: { value: null as Data3DTexture | null },
	uMurk: { value: null as DataTexture | null },
};

/** Has the sky be as it is `hours` after the first midnight. */
export function dawn(hours: number): Hour {
	const h = hourly(hours);
	heavens.uSunWay.value.copy(h.sunAt);
	heavens.uMoonWay.value.copy(h.moonAt);
	heavens.uKey.value.copy(h.key);
	heavens.uAngle.value = h.angle;
	for (const [name, tint] of [['uZenith', h.zenith], ['uHaze', h.haze], ['uGlow', h.glow], ['uSunlight', h.sun], ['uSkylight', h.sky], ['uCloudlight', h.cloud]] as const) heavens[name].value.set(...tint);
	heavens.uNight.value = h.night;
	heavens.uCover.value = h.cover;
	heavens.uStars.value.setFromMatrix4(new Matrix4().makeRotationAxis(POLE, (hours / 12) * Math.PI));
	return h;
}

export const sky = /* glsl */ `
precision highp sampler3D;
uniform sampler3D uNoise;
uniform float uNow;
#ifndef WINDS
#define WINDS
uniform vec2 uDrift;
uniform vec4 uWind;
#endif
uniform vec3 uSunWay;
uniform vec3 uKey;
uniform vec3 uZenith;
uniform vec3 uHaze;
uniform vec3 uGlow;
uniform float uCover;
/** The air toward a way, without clouds. */
vec3 air(vec3 d) {
	float to = max(0.0, dot(d, uSunWay));
	float up = max(0.0, d.y);
	vec3 color = mix(uHaze, uZenith, 1.0 - exp(-up * 3.6));
	return color + uGlow * (pow(to, 4.0) * 0.5 + pow(to, 36.0) * 0.5) * exp(-up * 1.4);
}
/** How thick the clouds are over a place, 0 to 1. A cloud's base is one unit up. */
float heap(vec2 at) {
	at -= uDrift * ${(ALOFT / BASE).toFixed(6)};
	float large = texture(uNoise, vec3(at * 0.052, 0.21 + uNow * 0.00012)).r;
	float small = texture(uNoise, vec3(at * 0.17 + 0.4, 0.63 + uNow * 0.0004)).g;
	float from = mix(0.63, 0.46, uCover);
	return smoothstep(from, from + 0.2, large * 0.68 + small * 0.32);
}`;

/** The noise at one height, with smaller pictures of it for what is far off: read as it is there, every edge it frays would crawl as one walks. */
function sliced({ image }: Data3DTexture): DataTexture {
	const { width: side } = image;
	const from = image.data as Uint8Array;
	const layer = side * side * 4;
	const at = 0.37 * side - 0.5;
	const low = Math.floor(at);
	const data = Uint8Array.from({ length: layer }, (_, i) => Math.round(from[low * layer + i] * (low + 1 - at) + from[(low + 1) * layer + i] * (at - low)));
	const texture = new DataTexture(data, side, side, RGBAFormat);
	texture.wrapS = texture.wrapT = RepeatWrapping;
	texture.magFilter = LinearFilter;
	texture.minFilter = LinearMipmapLinearFilter;
	texture.generateMipmaps = true;
	texture.anisotropy = 8;
	texture.needsUpdate = true;
	return texture;
}
export const murk = /* glsl */ `
uniform sampler2D uMurk;
float murk(vec2 at, float size) {
	return texture(uMurk, at / size).r;
}`;
/** The one wind, as all that grows feels it. Wants `murk` before it. */
export const wind = /* glsl */ `
#ifndef WINDS
#define WINDS
uniform vec2 uDrift;
uniform vec4 uWind;
#endif
/** How hard it blows at a place just now, 0 to 1: the wind carries its gusts over the land. */
float gusts(vec2 at, float lod) {
	float g = textureLod(uMurk, (at - uDrift) / 31.0, lod).r * 0.7 + textureLod(uMurk, (at - uDrift * 0.65) / 9.0, lod + 2.0).r * 0.3;
	return smoothstep(0.36, 0.68, g + (uWind.z - 0.5) * 0.3);
}
/** How far it leans what grows, for each metre that is free to: more in a gust and in a strong wind. */
vec2 leans(float gust) {
	return uWind.xy * (gust * 0.75 + 0.08) * (0.4 + 1.2 * uWind.z);
}`;

/** For what is too thin and restless to have corners: they would blink as it sways. Its alpha still says how much of a pixel it covers, and none of that is kept. */
export const SPARED = { blending: CustomBlending, blendSrc: OneFactor, blendDst: ZeroFactor, blendSrcAlpha: ZeroFactor, blendDstAlpha: ZeroFactor } as const;

/** What colours are drawn toward under the sky, by day and by night, how much deeper shadows are made, and how much colour is left by day and by night. The dungeon's bronze is for torchlight. */
export const OPEN = { day: [1.02, 1, 0.95], night: [0.84, 0.94, 1.14], deep: 0.14, full: 0.86, pale: 0.44 } as const;
const tone = (c: readonly number[]) => `vec3(${c.map((v) => v.toFixed(2))})`;

/** One palette for all that is under the sky, and as few shades as in the dungeon. */
export const finish = /* glsl */ `
uniform float uNight;
const mat4 BAYER = mat4(0., 12., 3., 15., 8., 4., 11., 7., 2., 14., 1., 13., 10., 6., 9., 5.);
vec3 few(vec3 color) {
	ivec2 p = ivec2(gl_FragCoord.xy) & 3;
	return floor(color * 127.0 + (BAYER[p.x][p.y] + 0.5) / 16.0) / 127.0;
}
vec3 graded(vec3 color) {
	// By the moon there is little colour to be seen.
	color = mix(vec3(dot(color, vec3(0.3, 0.55, 0.15))), color, mix(${OPEN.full}, ${OPEN.pale}, uNight)) * mix(${tone(OPEN.day)}, ${tone(OPEN.night)}, uNight);
	color = mix(color, color * color * (3.0 - 2.0 * min(color, vec3(1.0))), ${OPEN.deep.toFixed(2)});
	// What is brightest goes over into white, and not into the strongest yellow there is.
	return mix(color, 0.62 + 0.38 * (1.0 - exp((0.62 - color) / 0.38)), step(0.62, color));
}
/** A thing some way off, with the air before it. */
vec3 hazy(vec3 color, vec3 way, float far) {
	float haze = 1.0 - exp(-pow(max(0.0, far - ${CLEAR[0].toFixed(1)}) / ${(CLEAR[1] * 0.42).toFixed(1)}, 1.25));
	return mix(color, air(normalize(vec3(way.x, max(0.02, way.y), way.z))), haze);
}`;

/** How many steps clouds are looked through in, and how thick their layer is, in heights of its base. */
const STEPS = 32;
const THICK = 0.75;

/** How many texels the map of the clouds is across, and how many strips it is drawn in, one a frame. */
const MAP = 1024;
const STRIPS = 16;

/** The clouds, on a map of the sky above: its middle is overhead and its rim is the foot of the sky. They go so slowly that it is drawn bit by bit. */
export class Clouds {
	private readonly map = new WebGLRenderTarget(MAP, MAP, { depthBuffer: false });
	private readonly scene = new Scene();
	private readonly eye = new Camera();
	private next = 0;
	private whole = false;

	constructor(private readonly renderer: WebGLRenderer) {
		heavens.uNoise.value = noise();
		heavens.uMurk.value = sliced(noise());
		this.map.scissorTest = true;
		const material = new ShaderMaterial({
			depthTest: false,
			depthWrite: false,
			uniforms: heavens,
			vertexShader: 'varying vec2 vAt;\nvoid main() { vAt = position.xy; gl_Position = vec4(position.xy, 0.0, 1.0); }',
			fragmentShader: /* glsl */ `
uniform vec3 uCloudlight;
uniform vec3 uSkylight;
varying vec2 vAt;
${sky}
float high(vec3 p) {
	return (length(p + vec3(0.0, ${ROUND.toFixed(1)}, 0.0)) - ${(ROUND + 1).toFixed(1)}) / ${THICK.toFixed(2)};
}
/** How thick a cloud is at a place: flat below, and as high as there is much of it. */
float thick(vec3 p, bool rough) {
	float h = high(p);
	if (h < 0.0 || h > 1.0) return 0.0;
	float much = heap(p.xz) - h * h * 0.85 - h * 0.1;
	if (rough && much > -0.1) {
		vec3 at = p - vec3(uDrift.x, 0.0, uDrift.y) * ${(ALOFT / BASE).toFixed(6)};
		much -= (1.0 - texture(uNoise, at * vec3(0.47, 0.62, 0.47)).b) * 0.42 - 0.1 + (0.5 - texture(uNoise, at * 1.31).a) * 0.16;
	}
	return clamp(much * 2.6, 0.0, 1.0) * smoothstep(0.0, 0.1, h);
}
void main() {
	vec2 at = vAt / 0.98;
	float out_ = dot(at, at);
	if (out_ > 1.03) discard;
	vec3 d = normalize(vec3(at * 2.0, max(0.008, 1.0 - out_)).xzy);
	float b = ${ROUND.toFixed(1)} * d.y;
	// High above the rest, thin and drawn out by the wind.
	float veil = sqrt(b * b + ${(2 * ROUND * 3.2 + 3.2 * 3.2).toFixed(2)}) - b;
	vec2 lies = d.xz * veil - uDrift * 0.0025;
	float wisps = texture(uNoise, vec3(lies * vec2(0.028, 0.1) + texture(uNoise, vec3(lies * 0.03, 0.5)).rg * 0.12, 0.35)).g;
	wisps = smoothstep(0.47, 0.8, wisps) * 0.42 * exp(-veil * 0.06);
	vec4 behind = vec4((uCloudlight * 0.82 + uSkylight * 0.2) * wisps, 1.0 - wisps);

	float from = sqrt(b * b + ${(2 * ROUND + 1).toFixed(2)}) - b;
	float till = min(from + 4.5, sqrt(b * b + ${(2 * ROUND * (1 + THICK) + (1 + THICK) ** 2).toFixed(3)}) - b);
	float far = (till - from) / ${STEPS.toFixed(1)};
	// Each pixel starts its steps elsewhere, or they would be seen as layers.
	float start = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
	float through = 1.0;
	vec3 light = vec3(0.0);
	// What is bright about the sun is thin cloud before it.
	float ahead = max(0.0, dot(d, uKey));
	float rim = 0.62 + 0.75 * pow(ahead, 6.0);
	vec3 low = uSkylight * 0.42 + uHaze * 0.1, top = uSkylight * 0.55 + uZenith * 0.5;
	for (int i = 0; i < ${STEPS}; i++) {
		vec3 p = d * (from + (float(i) + start) * far);
		float much = thick(p, true);
		if (much <= 0.0) continue;
		float before = thick(p + uKey * 0.1, true) * 0.1 + thick(p + uKey * 0.28, false) * 0.2 + thick(p + uKey * 0.6, false) * 0.3;
		float lit = exp(-before * 7.0) * 0.85 + exp(-before * 1.6) * 0.15;
		vec3 own = mix(low, top, high(p)) + uCloudlight * lit * rim;
		float part = 1.0 - exp(-much * far * 8.0);
		light += own * part * through;
		through *= 1.0 - part;
		if (through < 0.03) break;
	}
	// Far off they go over into the haze.
	float clear = exp(-max(0.0, from - 1.0) * 0.17) * smoothstep(0.004, 0.05, d.y);
	light = mix(light, air(d) * (1.0 - through), 1.0 - clear);
	gl_FragColor = vec4(behind.rgb * through + light, behind.a * through);
}`,
		});
		const all = new Mesh(new PlaneGeometry(2, 2), material);
		all.frustumCulled = false;
		this.scene.add(all);
	}

	get texture(): Texture {
		return this.map.texture;
	}

	/** Draws the next strip, or all of it the first time and after it was `lost`. */
	draw(): void {
		const high = this.whole ? MAP / STRIPS : MAP;
		this.map.scissor.set(0, this.whole ? this.next * high : 0, MAP, high);
		this.next = (this.next + 1) % STRIPS;
		this.whole = true;
		this.renderer.setRenderTarget(this.map);
		this.renderer.render(this.scene, this.eye);
		this.renderer.setRenderTarget(null);
	}

	/** Nothing of what is on it counts any more. */
	lost(): void {
		this.whole = false;
	}
}

/** The sky, about whoever looks. */
export function heaven(clouds: Clouds): Mesh {
	const material = new ShaderMaterial({
		side: BackSide,
		depthWrite: false,
		uniforms: { ...heavens, uClouds: { value: clouds.texture } },
		vertexShader: /* glsl */ `
varying vec3 vWay;
void main() {
	vWay = position;
	gl_Position = projectionMatrix * vec4(mat3(viewMatrix) * position, 1.0);
	// Behind all else, and never cut off by a near plane that lies along a doorway.
	gl_Position.z = gl_Position.w * 0.99999;
}`,
		// What has no alpha is not darkened by `Shade`.
		fragmentShader: /* glsl */ `
uniform vec3 uMoonWay;
uniform sampler2D uClouds;
uniform mat3 uStars;
varying vec3 vWay;
${sky}
${finish}
vec3 hash(vec3 p) {
	p = fract(p * vec3(0.1031, 0.1030, 0.0973));
	p += dot(p, p.yxz + 33.33);
	return fract((p.xxy + p.yxx) * p.zyx);
}
vec3 stars(vec3 d) {
	vec3 q = uStars * d;
	vec3 light = vec3(0.0);
	for (int i = 0; i < 2; i++) {
		float fine = i == 0 ? 34.0 : 61.0;
		vec3 cell = floor(q * fine);
		vec3 own = hash(cell + 100.0 + float(i) * 71.0);
		vec3 at = normalize((cell + 0.25 + own * 0.5) / fine);
		float big = fract(own.x * 91.7);
		if (fract(own.y * 57.3) > (i == 0 ? 0.2 : 0.3)) continue;
		float shows = smoothstep(0.0024, 0.0008, distance(q, at)) * (0.16 + 0.84 * big * big * big * big);
		shows *= 0.8 + 0.2 * sin(uNow * (2.0 + own.z * 3.0) + own.x * 40.0);
		light += mix(vec3(1.0, 0.82, 0.62), vec3(0.72, 0.85, 1.0), own.z) * shows;
	}
	// The band of those too far off to tell apart.
	float off = dot(q, normalize(vec3(0.55, 0.3, 0.78)));
	float dust = texture(uNoise, q * 0.42 + 0.13).r;
	float band = exp(-off * off * 22.0) * smoothstep(0.34, 0.68, dust + (texture(uNoise, q * 1.3).g - 0.5) * 0.35);
	return light + vec3(0.075, 0.08, 0.11) * band;
}
/** The moon, whose lit side is toward the sun. The last number is how much of the pixel it is. */
vec4 moon(vec3 d) {
	const float BIG = 0.034;
	vec3 side = normalize(cross(uMoonWay, vec3(0.0, 1.0, 0.0)));
	vec2 p = vec2(dot(d, side), dot(d, cross(side, uMoonWay))) / BIG;
	float out_ = dot(p, p);
	if (out_ > 1.1 || dot(d, uMoonWay) < 0.0) return vec4(0.0);
	vec3 n = side * p.x + cross(side, uMoonWay) * p.y - uMoonWay * sqrt(max(0.0, 1.0 - out_));
	float seas = texture(uNoise, vec3(p * 0.17 + 0.3, 0.8)).r;
	float lit = smoothstep(-0.05, 0.3, dot(n, uSunWay)) * mix(0.62, 1.0, smoothstep(0.4, 0.58, seas));
	return vec4(vec3(0.94, 0.95, 0.9) * lit, smoothstep(1.08, 0.92, out_));
}
void main() {
	vec3 d = normalize(vWay);
	vec3 color = air(d);
	if (uNight > 0.0) color += stars(d) * uNight * smoothstep(0.02, 0.3, d.y);
	vec4 disc = moon(d);
	color = mix(color, color * 0.8 + disc.rgb * mix(0.32, 0.95, uNight), disc.a);
	color += vec3(0.2, 0.26, 0.36) * uNight * (pow(max(0.0, dot(d, uMoonWay)), 90.0) * 0.5 + pow(max(0.0, dot(d, uMoonWay)), 9.0) * 0.12);
	float to = dot(d, uSunWay);
	vec3 fire = mix(vec3(1.0, 0.5, 0.2), vec3(1.0, 0.85, 0.58), smoothstep(0.0, 0.35, uSunWay.y));
	color += fire * (smoothstep(0.9988, 0.9993, to) + pow(max(0.0, to), 260.0) * 0.4) * (1.0 - uNight);
	// The map has a texel to spare past the sky's foot.
	vec4 cloud = texture(uClouds, d.xz / (1.0 + max(d.y, 0.0)) * 0.49 + 0.5);
	if (d.y > 0.0) color = color * cloud.a + cloud.rgb;
	gl_FragColor = vec4(few(min(color, vec3(1.0))), 0.0);
}`,
	});
	const mesh = new Mesh(new SphereGeometry(1, 24, 12), material);
	// Last of what is solid, so that only what nothing hides is worked out.
	mesh.renderOrder = 9;
	mesh.frustumCulled = false;
	return mesh;
}

/** The ground's picture: grass and dirt drawn here, rock and paving the dungeon's own, and the mountains' from `bake/crags.mjs`, which are the dungeon's rock until they have come. */
function grounds(page: CanvasTexture): DataArrayTexture {
	const data = new Uint8Array(TILE * TILE * 4 * LAYERS);
	const random = dice(91);
	const some = () => random(4096) / 4095;
	const put = (layer: number, x: number, y: number, color: readonly number[], k: number) => {
		const at = (layer * TILE * TILE + (y & (TILE - 1)) * TILE + (x & (TILE - 1))) * 4;
		color.forEach((c, i) => (data[at + i] = Math.min(255, c * k)));
		data[at + 3] = 255;
	};
	const [GRASS, STRAW, DIRT, PEBBLE] = [[86, 92, 42], [134, 118, 62], [98, 80, 56], [136, 124, 102]];
	for (let y = 0; y < TILE; y++)
		for (let x = 0; x < TILE; x++) {
			put(Layer.grass, x, y, [62, 66, 32], 0.75 + some() * 0.4);
			put(Layer.dirt, x, y, DIRT, 0.8 + some() * 0.35);
		}
	// Blades, each a few texels, lighter toward the tip.
	for (let i = 0; i < 9000; i++) {
		const [x, y, long, lean, bright] = [random(TILE), random(TILE), 3 + random(6), some() - 0.5, 0.7 + some() * 0.6];
		for (let k = 0; k < long; k++) put(Layer.grass, Math.round(x + lean * k), y - k, some() < 0.16 ? STRAW : GRASS, bright * (0.65 + (k / long) * 0.6));
	}
	for (let i = 0; i < 520; i++) {
		const [x, y, r, bright] = [random(TILE), random(TILE), 1 + random(3), 0.7 + some() * 0.5];
		for (let a = -r; a <= r; a++) for (let b = -r; b <= r; b++) if (a * a + b * b <= r * r) put(Layer.dirt, x + a, y + b, PEBBLE, bright * (b < 0 ? 1.1 : b === r ? 0.55 : 0.85));
	}
	const g = (page.image as HTMLCanvasElement).getContext('2d', { willReadFrequently: true })!;
	for (const [layer, tile] of [[Layer.rock, Tile.rock], [Layer.paving, Tile.stone], [Layer.cliff, Tile.rock], [Layer.face, Tile.rock], [Layer.scree, Tile.rock], [Layer.turf, Tile.rock]]) data.set(g.getImageData(tile * TILE, 0, TILE, TILE).data, layer * TILE * TILE * 4);
	const texture = new DataArrayTexture(data, TILE, TILE, LAYERS);
	texture.wrapS = texture.wrapT = RepeatWrapping;
	texture.magFilter = LinearFilter;
	texture.minFilter = LinearMipmapLinearFilter;
	texture.generateMipmaps = true;
	texture.anisotropy = 8;
	texture.needsUpdate = true;
	pictured('crags', (picture) => {
		data.set(picture, Layer.cliff * TILE * TILE * 4);
		texture.needsUpdate = true;
	});
	return texture;
}

/** The texels of what `bake/crags.mjs` made, tile after tile, once they have come. */
function pictured(name: string, came: (texels: Uint8Array) => void): void {
	void new ImageLoader().loadAsync(file(`textures/${name}.png`)).then((picture) => {
		const canvas = document.createElement('canvas');
		[canvas.width, canvas.height] = [picture.width, picture.height];
		const own = canvas.getContext('2d', { willReadFrequently: true })!;
		own.drawImage(picture, 0, 0);
		const many = LAYERS - Layer.cliff;
		const all = new Uint8Array(many * TILE * TILE * 4);
		for (let i = 0; i < many; i++) all.set(own.getImageData(i * TILE, 0, TILE, TILE).data, i * TILE * TILE * 4);
		came(all);
	}, console.error);
}

/** Which way the stone of `Layer.cliff` and those after it faces, and how far it stands out: flat until its picture has come. */
function carved(): DataArrayTexture {
	const many = LAYERS - Layer.cliff;
	const texture = new DataArrayTexture(new Uint8Array(many * TILE * TILE * 4).fill(128), TILE, TILE, many);
	texture.wrapS = texture.wrapT = RepeatWrapping;
	texture.magFilter = LinearFilter;
	texture.minFilter = LinearMipmapLinearFilter;
	texture.generateMipmaps = true;
	texture.anisotropy = 4;
	texture.needsUpdate = true;
	pictured('crags-relief', (picture) => {
		(texture.image.data as Uint8Array).set(picture);
		texture.needsUpdate = true;
	});
	return texture;
}

/** Which way the mountains face, finer than their ground is laid far off, and where they are hollow. */
function reliefs(): DataTexture {
	const texture = new DataTexture(relief(), SIDE, SIDE, RGBAFormat);
	texture.magFilter = LinearFilter;
	texture.minFilter = LinearMipmapLinearFilter;
	texture.generateMipmaps = true;
	texture.anisotropy = 8;
	texture.needsUpdate = true;
	return texture;
}

/** What throws the shadow of something so small that LIFT would leave next to none of it: it is as much nearer the sun. */
const slight = Object.assign(new MeshBasicMaterial({ side: DoubleSide, colorWrite: false }), {
	onBeforeCompile: (shader: { vertexShader: string }) => {
		shader.vertexShader = shader.vertexShader.replace('#include <project_vertex>', `#include <project_vertex>\n	gl_Position.z -= ${(LIFT * 2 * 0.95).toFixed(6)};`);
	},
});
/** Has a small body throw a shadow, by an unseen one beside it that is posed by the same bones. */
export function shadeOf(skin: SkinnedMesh): SkinnedMesh {
	const mesh = sorts(new SkinnedMesh(skin.geometry, slight), skin.boundingSphere?.center);
	mesh.position.copy(skin.position);
	mesh.quaternion.copy(skin.quaternion);
	mesh.scale.copy(skin.scale);
	mesh.bindMode = skin.bindMode;
	mesh.bind(skin.skeleton, skin.bindMatrix);
	mesh.frustumCulled = false;
	mesh.layers.set(CUTS);
	skin.parent!.add(mesh);
	return mesh;
}

/** Whose edges a frame late are not seen beside the other's. */
const FAINT = 0.25;
/** The shadows the sun throws near the player, from two places on its path that it is between. */
export class Sun {
	private readonly eye = new OrthographicCamera(-ABOUT, ABOUT, ABOUT, -ABOUT, 1, 120);
	private readonly maps: WebGLRenderTarget[];
	private readonly cast = new MeshBasicMaterial({ side: DoubleSide, colorWrite: false });
	/** Which step of its path it has come to, and the ways to it from there and from the next. */
	step = NaN;
	private readonly keys = [new Vector3(), new Vector3()];
	readonly uniforms: { uSunMap0: { value: DepthTexture }; uSunMap1: { value: DepthTexture }; uSunSees: { value: Matrix4[] }; uSunPast: { value: number } };

	private readonly thrown = Object.assign(new Scene(), { matrixWorldAutoUpdate: false });

	constructor(private readonly renderer: WebGLRenderer) {
		this.maps = [0, 1].map(() => {
			const depthTexture = new DepthTexture(SIZE, SIZE, UnsignedIntType);
			depthTexture.compareFunction = LessEqualCompare;
			depthTexture.magFilter = depthTexture.minFilter = LinearFilter;
			const map = new WebGLRenderTarget(SIZE, SIZE, { depthTexture });
			renderer.initRenderTarget(map);
			return map;
		});
		const [a, b] = this.maps.map((m) => m.depthTexture!);
		this.uniforms = { uSunMap0: { value: a }, uSunMap1: { value: b }, uSunSees: { value: [new Matrix4(), new Matrix4()] }, uSunPast: { value: 0 } };
	}

	/** Has it be where it is at `hours`. Returns whether that is past another step. */
	goes(hours: number): boolean {
		const step = Math.floor(hours / STEP);
		const part = hours / STEP - step;
		const first = step & 1;
		// Each map is drawn from elsewhere only while nothing is seen of it.
		this.uniforms.uSunPast.value = first ? 1 - part : part;
		if (step === this.step) return false;
		this.step = step;
		this.about = null;
		this.keys[first].set(...hourly(step * STEP).key.toArray());
		this.keys[1 - first].set(...hourly((step + 1) * STEP).key.toArray());
		return true;
	}

	/** What throws shadows, found once for all the pictures, as most of what there is does not: only the topmost, for the renderer finds what hangs on them. */
	private throwers(scene: Scene): Scene {
		const all: Object3D[] = [];
		const look = (o: Object3D) => {
			if (!o.visible) return;
			const one = o as Mesh & Points & Line;
			if ((one.isMesh || one.isPoints || one.isLine) && o.layers.mask & THROWS) all.push(o);
			else for (const c of o.children) look(c);
		};
		look(scene);
		this.thrown.children = all;
		// A material that two scenes share is made ready again whenever their fogs differ.
		this.thrown.fog = scene.fog;
		return this.thrown;
	}

	/** Where the maps were last drawn about, for a place that is seen all the time. */
	private about: Vector3 | null = null;
	private drawn = 0;
	private odd = false;

	/** Draws what is about `at`, as the sun or the moon sees it. It moves by whole texels, or every edge would crawl. For a place that is `seen` frame after frame, the fainter of the two is drawn every other time while it is no more than `FAINT` of the shadow. */
	draw(scene: Scene, at: Vector3, seen = false, last = false): void {
		const past = this.uniforms.uSunPast.value;
		const now = performance.now();
		const lately = seen && now - this.drawn < 250 && this.about && this.about.distanceToSquared(at) < 1;
		this.drawn = now;
		const faint = lately && Math.min(past, 1 - past) < FAINT && (this.odd = !this.odd) ? (past < 0.5 ? 1 : 0) : null;
		if (faint === null) this.about = seen ? at.clone() : null;

		const { eye, renderer } = this;
		const texel = (ABOUT * 2) / SIZE;
		const { autoClear } = renderer;
		// Once for all the pictures of it that follow.
		if (scene instanceof Land) scene.settle(last);
		else scene.updateMatrixWorld();
		scene.matrixWorldAutoUpdate = false;
		const thrown = this.throwers(scene);
		holding(() => this.keys.forEach((key, i) => {
			if (i === faint) return;
			eye.position.copy(key);
			eye.lookAt(0, 0, 0);
			eye.updateMatrixWorld();
			const own = at.clone().applyQuaternion(eye.quaternion.clone().invert());
			own.set(Math.round(own.x / texel) * texel, Math.round(own.y / texel) * texel, own.z).applyQuaternion(eye.quaternion);
			eye.position.copy(own).addScaledVector(key, 60);
			eye.updateMatrixWorld();
			this.uniforms.uSunSees.value[i].makeTranslation(0.5, 0.5, 0.5).scale(new Vector3(0.5, 0.5, 0.5)).multiply(eye.projectionMatrix).multiply(eye.matrixWorldInverse);
			renderer.setRenderTarget(this.maps[i]);
			renderer.autoClear = false;
			renderer.clear();
			thrown.overrideMaterial = this.cast;
			eye.layers.set(CASTS);
			renderer.render(thrown, eye);
			thrown.overrideMaterial = null;
			eye.layers.set(CUTS);
			renderer.render(thrown, eye);
		}));
		// Or it would hold on to what has gone since.
		thrown.children = [];
		scene.matrixWorldAutoUpdate = true;
		renderer.autoClear = autoClear;
		renderer.setRenderTarget(null);
	}
}

/** How much of the sun comes to a place past what is near the player. Toward the edge of the maps it goes over into `beyond`. */
export const shaded = /* glsl */ `
uniform highp sampler2DShadow uSunMap0;
uniform highp sampler2DShadow uSunMap1;
uniform mat4 uSunSees[2];
uniform float uSunPast;
float edged(vec3 at) {
	vec2 off = abs((uSunSees[0] * vec4(at, 1.0)).xy - 0.5);
	return smoothstep(0.4, 0.485, max(off.x, off.y));
}
/** Five looks on a cross that lies askew, about as wide as the sun's own blur some metres up. */
float looks(highp sampler2DShadow map, vec3 at, float soft) {
	float lit = texture(map, at) * 2.0;
	lit += texture(map, at + vec3(soft, soft * 0.4, 0.0)) + texture(map, at - vec3(soft, soft * 0.4, 0.0));
	lit += texture(map, at + vec3(-soft * 0.4, soft, 0.0)) + texture(map, at + vec3(soft * 0.4, -soft, 0.0));
	return lit / 6.0;
}
float shaded(vec3 at, float beyond, float soft) {
	float edge = edged(at);
	if (edge >= 1.0) return beyond;
	soft /= ${SIZE.toFixed(1)};
	const vec3 LIFT = vec3(0.0, 0.0, ${LIFT});
	float a = uSunPast < 1.0 ? looks(uSunMap0, (uSunSees[0] * vec4(at, 1.0)).xyz - LIFT, soft) : 0.0;
	float b = uSunPast > 0.0 ? looks(uSunMap1, (uSunSees[1] * vec4(at, 1.0)).xyz - LIFT, soft) : 0.0;
	return mix(mix(a, b, uSunPast), beyond, edge);
}`;

/** Reads the pictures that lie on the ground, and the stone among them. */
export const masonry = /* glsl */ `
uniform sampler2DArray uGround;
uniform sampler2DArray uCarved;
/** Where to read a picture that lies \`WIDE\` across, for hard texels whose edges are spread over one pixel. */
vec2 texel(vec2 at, vec2 dx, vec2 dy) {
	vec2 uv = at * ${(TILE / WIDE).toFixed(4)};
	vec2 seam = floor(uv + 0.5);
	return (seam + clamp((uv - seam) / clamp((abs(dx) + abs(dy)) * ${(TILE / WIDE).toFixed(4)}, 0.0001, 1.0), -0.5, 0.5)) / ${TILE.toFixed(1)};
}
vec3 lies(vec2 at, float layer) {
	vec2 dx = dFdx(at), dy = dFdy(at);
	return textureGrad(uGround, vec3(texel(at, dx, dy), layer), dx / ${WIDE.toFixed(2)}, dy / ${WIDE.toFixed(2)}).rgb;
}
/** Photographed stone: its colour, which way it leans out of what it lies on, and how far it stands out, 0 to 1. */
struct Stone {
	vec3 color;
	vec3 lean;
	float high;
};
/** What lies wide has texels as large as a hand, which are smoothed over: only the finest are left hard. */
void laid(inout Stone all, float much, vec2 at, vec2 dx, vec2 dy, float layer, float wide, vec3 right, vec3 up) {
	vec3 uv = vec3(wide > ${FINEST.toFixed(2)} ? at / ${WIDE.toFixed(2)} : texel(at, dx, dy), layer);
	dx /= ${WIDE.toFixed(2)};
	dy /= ${WIDE.toFixed(2)};
	vec3 cut = textureGrad(uCarved, uv - vec3(0.0, 0.0, ${Layer.cliff.toFixed(1)}), dx, dy).rgb;
	all.color += textureGrad(uGround, uv, dx, dy).rgb * much;
	all.lean += (right * (cut.r - 0.502) + up * (cut.g - 0.502)) * 2.0 * much;
	all.high += cut.b * much;
}
/** Stone photographed \`wide\` metres across, at a place that faces along \`n\`: from above, or from whichever two of eight sides it faces most, as from fewer it would be drawn out where it turns from them. */
Stone rocky(vec3 at, vec3 n, float layer, float wide) {
	at *= vec3(1.0, -1.0, 1.0) * ${WIDE.toFixed(2)} / wide;
	vec3 dx = dFdx(at), dy = dFdy(at);
	Stone all = Stone(vec3(0.0), vec3(0.0), 0.0);
	float above = smoothstep(0.66, 0.80, abs(n.y));
	if (above > 0.0) laid(all, above, at.xz + 1.7, dx.xz, dy.xz, layer, wide, vec3(1.0, 0.0, 0.0), vec3(0.0, 0.0, -1.0));
	if (above >= 1.0) return all;
	float turn = atan(n.z, n.x) * ${(4 / Math.PI).toFixed(6)};
	float side = floor(turn + 0.5);
	float next = smoothstep(0.32, 0.5, abs(turn - side)) * 0.5;
	for (int i = 0; i < 2; i++) {
		float much = (i == 0 ? 1.0 - next : next) * (1.0 - above);
		if (much <= 0.0) continue;
		float own = i == 0 ? side : side + sign(turn - side);
		// The same from either end of the circle.
		own = mod(own, 8.0);
		vec2 along = vec2(-sin(own * ${(Math.PI / 4).toFixed(6)}), cos(own * ${(Math.PI / 4).toFixed(6)}));
		laid(all, much, vec2(dot(at.xz, along) + own * 1.9, at.y), vec2(dot(dx.xz, along), dx.y), vec2(dot(dy.xz, along), dy.y), layer, wide, vec3(along.x, 0.0, along.y), vec3(0.0, 1.0, 0.0));
	}
	return all;
}
/** Stone as it is within reach: lays the grain of its finest picture over it. */
void near(inout Stone all, vec3 at, vec3 n, float far) {
	if (far > ${NIGH[1].toFixed(1)}) return;
	float by = 1.0 - smoothstep(${NIGH[0].toFixed(1)}, ${NIGH[1].toFixed(1)}, far);
	Stone fine = rocky(at, n, ${Layer.face.toFixed(1)}, ${FINEST.toFixed(2)});
	all.color *= mix(1.0, 0.35 + fine.color.g * 2.1, 0.85 * by);
	all.lean += fine.lean * 0.6 * by;
	all.high = mix(all.high, fine.high, 0.3 * by);
}
Stone mixed(Stone a, Stone b, float much) {
	return Stone(mix(a.color, b.color, much), mix(a.lean, b.lean, much), mix(a.high, b.high, much));
}`;

/** What the ground looks like: grass, dirt where it is worn, rock where it is steep, and the paving of the road. */
export function earth(page: CanvasTexture, sun: Sun, crowns: Texture): ShaderMaterial {
	return new ShaderMaterial({
		uniforms: { uGround: { value: grounds(page) }, ...heavens, ...sun.uniforms, uLamps: shared.uLamps, uLampColors: shared.uLampColors, uBurns: { value: burns }, uCrowns: { value: crowns }, uRelief: { value: reliefs() }, uCarved: { value: carved() }, uLush: lush, ...printed, ...splashed },
		vertexShader: /* glsl */ `
attribute vec4 aKind;
attribute float aWood;
varying vec3 vAt;
varying vec3 vFace;
varying vec4 vKind;
varying float vWood;
void main() {
	vWood = aWood;
	vAt = position;
	vFace = normal;
	vKind = aKind;
	gl_Position = projectionMatrix * viewMatrix * vec4(position, 1.0);
}`,
		fragmentShader: /* glsl */ `
precision highp sampler2DArray;
uniform sampler2D uCrowns;
uniform sampler2D uRelief;
uniform sampler2D uPrints;
uniform float uLush;
uniform float uAngle;
uniform vec3 uSunlight;
uniform vec3 uSkylight;
uniform vec3 uBurns;
uniform vec4 uLamps[${LAMPS}];
uniform vec3 uLampColors[${LAMPS}];
varying vec3 vAt;
varying vec3 vFace;
varying vec4 vKind;
varying float vWood;
${sky}
${finish}
${shaded}
${masonry}
${murk}
${astray}
${bled}
/** A number of its own for a cell, and three more. */
vec4 dice(ivec2 at, uint salt) {
	uvec4 v = uvec4(uint(at.x + 8192), uint(at.y + 8192), salt, 91u) * 1664525u + 1013904223u;
	v += v.yzxy * v.wxyz;
	v ^= v >> 16u;
	v += v.yzxy * v.wxyz;
	return vec4(v >> 8u) / 16777215.0;
}
/** Fallen leaves and twigs at a place: their colour, and how much of it they cover. \`pixel\` is how wide a pixel is there, in metres. */
vec4 litter(vec2 at, float pixel, float many) {
	// In texels as large as those of the trees' leaves.
	if (pixel < ${TEXEL.toFixed(4)}) at = (floor(at / ${TEXEL.toFixed(4)}) + 0.5) * ${TEXEL.toFixed(4)};
	pixel = max(pixel, ${TEXEL.toFixed(4)});
	// The trees' own leaves, most of those that lie having turned.
	const vec3 SUMMER[6] = ${ramp(SUMMER)};
	const vec3 AUTUMN[6] = ${ramp(AUTUMN)};
	vec4 got = vec4(0.0);
	// Two layers of leaves, the second off the grid of the first, so that they lie over each other.
	for (int layer = 0; layer < 2; layer++) {
		const float EACH = 0.2;
		vec2 p = at / EACH + float(layer) * vec2(0.5, 0.37);
		ivec2 cell = ivec2(floor(p));
		vec4 own = dice(cell, uint(layer + 7));
		// Leaves gather in drifts, with bare ground between.
		if (own.w > many) continue;
		vec2 q = p - vec2(cell) - 0.5 - (own.xy - 0.5) * 0.2;
		float turn = own.z * 6.2832;
		q = mat2(cos(turn), sin(turn), -sin(turn), cos(turn)) * q;
		// As long and broad as those on the trees, widest a third of the way along and drawn out to a point.
		float length_ = (${LEAF.long[0].toFixed(3)} + own.x * ${(LEAF.long[1] - LEAF.long[0]).toFixed(3)}) / EACH * 0.5;
		float broad = length_ * (${LEAF.broad[0].toFixed(2)} + own.y * ${(LEAF.broad[1] - LEAF.broad[0]).toFixed(2)});
		float along = q.x / (2.0 * length_) + 0.5;
		float half_ = broad * pow(sin(3.1416 * pow(clamp(along, 0.0, 1.0), 0.7)), 0.85);
		float edge = abs(q.y) - half_;
		float inside = step(abs(q.x), length_);
		float cover = clamp(0.5 - edge * EACH / pixel, 0.0, 1.0) * inside;
		// Each casts a little shadow on what is under it.
		float shadow = clamp(0.5 - (edge - 0.025) * EACH / pixel, 0.0, 1.0) * step(abs(q.x), length_ + 0.03) * (1.0 - cover) * (0.4 + own.x * 0.6);
		float tone = 0.9 + fract(own.w * 7.0) * 2.4;
		int low = int(tone);
		vec3 shade = fract(own.z * 13.0) > 0.3 ? mix(AUTUMN[low], AUTUMN[low + 1], tone - float(low)) : mix(SUMMER[low], SUMMER[low + 1], tone - float(low)) * vec3(0.95, 0.9, 0.75);
		float side = abs(q.y) / max(half_, 0.001);
		// A rib down its middle, and veins off it, as the trees' are painted.
		shade *= (1.0 + 0.12 * step(side, 0.14)) * (1.0 - 0.05 * step(abs(fract(along * 5.0 + side * 0.9) - 0.5), 0.12)) * (1.0 + 0.1 * (0.5 - along));
		got.rgb = mix(got.rgb, got.rgb * 0.7, shadow * got.a);
		got = vec4(mix(got.rgb, shade, cover), max(got.a, cover + shadow * 0.25));
	}
	// Here and there a twig.
	const float TWIGS = 0.6;
	ivec2 cell = ivec2(floor(at / TWIGS));
	vec4 own = dice(cell, 13u);
	if (own.w < 0.4) {
		vec2 middle = (vec2(cell) + 0.2 + own.xy * 0.6) * TWIGS;
		float turn = own.z * 6.2832;
		vec2 way = vec2(cos(turn), sin(turn)) * (0.12 + own.w * 0.35);
		vec2 to = at - middle;
		float d = length(to - way * clamp(dot(to, way) / dot(way, way), -1.0, 1.0));
		float thick = 0.006 + own.y * 0.006;
		float cover = clamp((thick - d) / pixel + 0.5, 0.0, 1.0) * min(1.0, thick * 2.0 / pixel);
		got = vec4(mix(got.rgb, vec3(0.2, 0.15, 0.1), cover), max(got.a, cover));
	}
	return got;
}
/** How high crags stand out of a mountainside, 0 to 1. */
float crags(vec2 at) {
	return murk(at, 230.0) * 0.7 + abs(murk(at + 57.0, 97.0) - 0.5) * 0.6;
}
/** How much of the sky is hidden by crowns over a place. */
uniform vec2 uNear;
float crowns(vec2 at) {
	return texture(uCrowns, (at - uNear) / ${(CROWNS.out * 2).toFixed(1)} + 0.5).r;
}
void main() {
	vec3 n = normalize(vFace);
	vec4 lay = texture(uRelief, (vAt.xz + ${(AWAY + SPACED / 2).toFixed(1)}) / ${(SIDE * SPACED).toFixed(1)});
	lay = (lay * 255.0 - 128.0) / 127.0;
	vec3 gaze = vAt - cameraPosition;
	float far = length(gaze);
	// Far off the ground's corners are too far apart to show its gullies.
	vec2 rim = abs(vAt.xz);
	float known = smoothstep(90.0, 220.0, far) * (1.0 - smoothstep(${(AWAY - 220).toFixed(1)}, ${(AWAY - 60).toFixed(1)}, max(rim.x, rim.y)));
	n = normalize(mix(n, vec3(lay.x, sqrt(max(0.01, 1.0 - dot(lay.xy, lay.xy))), lay.y), known));
	vec3 lean = n;
	float gully = lay.z * 0.6 + lay.w * 0.7;
	// Mountainsides are broken into crags, which their few corners are too far apart to be.
	float sheer = smoothstep(0.92, 0.78, n.y);
	float crag = 0.5;
	if (sheer > 0.0) {
		float reach = max(1.6, length(fwidth(vAt.xz)));
		crag = crags(vAt.xz);
		vec2 leans = vec2(crags(vAt.xz + vec2(reach, 0.0)), crags(vAt.xz + vec2(0.0, reach))) - crag;
		n = normalize(n - vec3(leans.x, 0.0, leans.y) * mix(6.0, 4.0, known) / reach * sheer);
	}
	// Edges between one kind of ground and the next are broken up, texel by texel near by.
	float fray = murk(vAt.xz, 9.0) * 0.6 + murk(vAt.xz + 31.0, 2.1) * 0.4 - 0.5;
	float patches = murk(vAt.xz + 7.0, 58.0);
	vec2 crumb = vAt.xz / 0.0375;
	float crumbs = (textureLod(uMurk, floor(crumb) * 0.0375 / 0.53, 0.0).r - 0.5) * (1.0 - smoothstep(0.6, 1.8, max(length(dFdx(crumb)), length(dFdy(crumb)))));
	float bare = smoothstep(${HEIGHTS.rock.map((v) => v.toFixed(1)).join()}, vAt.y + (murk(vAt.xz, 47.0) - 0.5) * 60.0 + fray * 18.0);
	// Rock is worked out before what lies on it, which keeps to its ledges and cracks.
	Stone rock = Stone(vec3(0.0), vec3(0.0), 0.5);
	vec3 ledge = n;
	float away = smoothstep(60.0, 260.0, far);
	if (n.y < 0.93 || vAt.y > ${(HEIGHTS.rock[0] - 40).toFixed(1)}) {
		float kind = smoothstep(0.42, 0.58, murk(vAt.xz + vAt.y, 210.0) + fray * 0.15);
		// Further off than this its grain is finer than a pixel, and only its mean is left.
		rock = Stone(vec3(0.32, 0.315, 0.3), vec3(0.0), 0.5);
		float grain = 1.0 - smoothstep(330.0, 450.0, far);
		if (grain > 0.0) rock = mixed(rock, mixed(rocky(vAt, lean, ${Layer.cliff.toFixed(1)}, ${SPREAD.cliff.toFixed(1)}), rocky(vAt, lean, ${Layer.face.toFixed(1)}, ${SPREAD.face.toFixed(1)}), 0.25 + 0.5 * kind), grain);
		// The largest that was photographed is nearly all that is seen from far off.
		Stone great = rocky(vAt, lean, ${Layer.cliff.toFixed(1)}, ${(SPREAD.cliff * 8).toFixed(1)});
		rock = Stone(mix(rock.color, great.color, 0.25 + 0.5 * away), rock.lean + great.lean * (0.7 + 0.7 * away), mix(rock.high, great.high, 0.3 + 0.4 * away));
		if (far < 50.0) {
			Stone close = rocky(vAt, lean, ${Layer.cliff.toFixed(1)}, ${(SPREAD.cliff * 0.35).toFixed(1)});
			float by = 1.0 - smoothstep(14.0, 50.0, far);
			rock.color = mix(rock.color, close.color * (0.45 + rock.color * 1.8), 0.72 * by);
			rock.lean += close.lean * 0.8 * by;
			rock.high = mix(rock.high, close.high, 0.35 * by);
			near(rock, vAt, lean, far);
		}
		ledge = normalize(n + rock.lean * 1.1);
	}
	float sits = mix(n.y, ledge.y, 0.45) - (rock.high - 0.5) * 0.16;
	float steep = max(smoothstep(0.80, 0.70, sits + fray * 0.16 + crumbs * 0.08), bare * smoothstep(0.99, 0.86, sits + fray * 0.2));
	float worn = smoothstep(0.1, 0.16, patches - 0.62 + fray * 0.5 + crumbs * 0.12);
	float verge = 1.0 - smoothstep(2.1, 2.6, vKind.x + fray * 2.6 + crumbs * 0.8);
	float paved = 1.0 - smoothstep(1.2, 1.5, vKind.x + fray * 3.4 + crumbs * 0.6);

	// Twice over, the second turned and larger, so that no pattern is seen to repeat.
	vec2 turned = mat2(0.82, 0.57, -0.57, 0.82) * vAt.xz * 0.37;
	vec3 grass = lies(vAt.xz, ${Layer.grass.toFixed(1)});
	vec3 broad = lies(turned, ${Layer.grass.toFixed(1)});
	grass = mix(grass, broad, 0.35 + 0.4 * smoothstep(12.0, 60.0, far));
	grass *= mix(vec3(0.82, 0.95, 0.8), vec3(1.1, 1.02, 0.86), smoothstep(0.35, 0.65, murk(vAt.xz, 83.0) * 0.6 + fray * 0.5 + 0.2));
	vec3 dirt = lies(vAt.xz, ${Layer.dirt.toFixed(1)});
	// Grass at a patch's edge is trodden dry, and its middle is packed darker.
	float packed = smoothstep(0.16, 0.42, patches - 0.62 + fray * 0.5 + crumbs * 0.1);
	float dry = smoothstep(0.0, 0.1, patches - 0.62 + fray * 0.5 + crumbs * 0.12) * (1.0 - worn);
	grass = mix(grass, grass * vec3(1.28, 1.08, 0.72), dry * 0.75);
	dirt *= mix(vec3(1.0), vec3(0.8, 0.78, 0.76), packed);
	vec3 color = mix(grass, dirt, max(worn, verge) * 0.95);
	if (paved > 0.0) color = mix(color, lies(vAt.xz, ${Layer.paving.toFixed(1)}) * vec3(0.98, 0.95, 0.88), paved);
	if (steep > 0.0) {
		// Beds of paler and darker stone, bent and broken.
		float beds = murk(vec2(vAt.y + murk(vAt.xz, 173.0) * 46.0, (vAt.x - vAt.z) * 0.12), 71.0);
		vec3 stone = rock.color * (0.84 + 0.34 * smoothstep(0.3, 0.7, beds)) * (0.74 + 0.48 * rock.high);
		// What falls off it lies in gullies and at its foot, wherever that is not too steep to lie.
		float loose = smoothstep(0.60, 0.70, n.y + gully * 0.35 + fray * 0.12) * (1.0 - smoothstep(0.90, 0.97, lean.y));
		vec3 scree = mix(lies(vAt.xz * ${(WIDE / SPREAD.scree).toFixed(3)}, ${Layer.scree.toFixed(1)}), lies(turned * 0.6, ${Layer.scree.toFixed(1)}), 0.3 + 0.5 * away);
		loose *= 0.85 * (1.0 - 0.5 * smoothstep(0.5, 0.9, rock.high));
		color = mix(color, mix(stone, scree * 1.08, loose), steep);
		n = normalize(mix(n, ledge, steep * (1.0 - 0.6 * loose)));
	}
	// Between trees and bare rock the turf is thin, and rock comes through it.
	float alpine = smoothstep(62.0, 118.0, vAt.y + fray * 20.0) * (1.0 - steep) * (1.0 - max(verge, paved));
	if (alpine > 0.0) color = mix(color, mix(lies(vAt.xz * ${(WIDE / SPREAD.turf).toFixed(4)}, ${Layer.turf.toFixed(1)}), grass, 0.35 * (1.0 - smoothstep(20.0, 90.0, far))) * 0.86, alpine * 0.8);
	// Turf on a slope shows the lie of the stone under it.
	color *= mix(1.0, 0.7 + 0.56 * rock.high, smoothstep(0.95, 0.84, n.y) * (1.0 - steep));
	// High up it lies wherever it can: not on what is sheer, and longest where the sun is least.
	float snow = smoothstep(${HEIGHTS.snow.map((v) => v.toFixed(1)).join()}, vAt.y + n.x * 22.0 + gully * 34.0 + (murk(vAt.xz, 71.0) - 0.5) * 50.0 + fray * 16.0) * smoothstep(0.50, 0.62, sits + fray * 0.14 + crumbs * 0.06);
	color *= 1.0 - 0.3 * clamp(gully, -0.4, 1.0) * sheer;
	color = mix(color, vec3(0.70, 0.74, 0.80) * (0.92 + 0.12 * murk(vAt.xz, 3.1)), snow);
	n = normalize(mix(n, normalize(lean + rock.lean * 0.3), snow));
	steep = max(steep, snow);
	// Past where trees are drawn there is only their colour.
	vec2 beyond = abs(vAt.xz - cameraPosition.xz);
	float woods = smoothstep(${(REACHES.trees - 90).toFixed(1)}, ${(REACHES.trees - 10).toFixed(1)}, max(beyond.x, beyond.y)) * smoothstep(0.12, 0.5, vWood + (murk(vAt.xz, 23.0) - 0.5) * 0.5) * (1.0 - steep);
	color = mix(color, vec3(0.15, 0.19, 0.08) * (0.7 + 0.6 * murk(vAt.xz + 5.0, 11.0)), woods * 0.85);

	float under = crowns(vAt.xz);
	// Among blades it is dark, and green with them.
	float among = uLush * (1.0 - smoothstep(76.0, 104.0, far)) * (1.0 - max(max(worn, verge), steep)) * (1.0 - smoothstep(0.2, 0.7, under));
	color *= mix(vec3(1.0), vec3(0.9, 1.1, 0.84), uLush * (1.0 - max(max(worn, verge), steep)));
	color = mix(color, color * mix(vec3(0.5, 0.55, 0.48), mix(vec3(0.8), vec3(0.94), smoothstep(40.0, 70.0, far)), smoothstep(6.0, 28.0, far)), among);
	// Old leaves lie under trees, and twigs among them. Far off they are seen as no more than their colour.
	float fallen = smoothstep(0.25, 0.8, under + fray * 0.7) * (1.0 - paved * 0.75);
	float drift = smoothstep(0.3, 0.7, murk(vAt.xz + 3.0, 1.6) * 0.7 + murk(vAt.xz, 0.55) * 0.3);
	vec3 floor_ = mix(dirt * vec3(0.88, 0.77, 0.6), vec3(0.33, 0.24, 0.13) * (0.75 + 0.5 * dirt.g / max(dirt.r, 0.05)), drift * 0.6);
	// Moss between the drifts, in cushions.
	float moss = smoothstep(0.52, 0.72, murk(vAt.xz + 31.0, 2.7) * 0.65 + murk(vAt.xz + 7.0, 0.4) * 0.35) * (1.0 - 0.7 * drift);
	floor_ = mix(floor_, vec3(0.24, 0.31, 0.09) * (0.75 + 0.6 * crumbs), moss * 0.8);
	color = mix(color, floor_, fallen * 0.75);
	float pixel = max(length(fwidth(vAt.xz)), 1e-4);
	float clear = 1.0 - smoothstep(0.02, 0.05, pixel);
	if (fallen > 0.05 && clear > 0.0) {
		vec4 leaves = litter(vAt.xz, pixel, smoothstep(0.25, 0.75, murk(vAt.xz + 3.0, 1.6) * 0.7 + murk(vAt.xz, 0.55) * 0.3) * 0.95 * fallen + 0.03);
		color = mix(color, leaves.rgb * (0.85 + 0.3 * dirt), leaves.a * clear * smoothstep(0.05, 0.5, fallen) * (1.0 - steep));
	}

	// Before each barrow's door the ground is trodden bare and dark, and darker still under the lintel. Their edges go over in an
	// ordered dither laid on the ground, which a dither of the screen's would crawl over as the eye moves; too far off for its cells to be seen, it is smooth.
	ivec2 cell = ivec2(mod(floor(vAt.xz / ${TROD.toFixed(2)}), 4.0));
	float dots = (BAYER[cell.x][cell.y] + 0.5) / 16.0;
	float spread = smoothstep(${(TROD * 0.3).toFixed(3)}, ${(TROD * 0.8).toFixed(3)}, pixel);
	float trod = 0.0, sheltered = 0.0;
${BARROWS.map((b) => `	{
		vec2 rel = vAt.xz - vec2(${(b.x + b.dx * DEEP).toFixed(2)}, ${(b.z + b.dz * DEEP).toFixed(2)});
		float ahead = dot(rel, vec2(${b.dx.toFixed(1)}, ${b.dz.toFixed(1)}));
		float side = abs(rel.x * ${b.dz.toFixed(1)} - rel.y * ${b.dx.toFixed(1)});
		trod = max(trod, (1.0 - smoothstep(0.5, 1.5 + ahead * 0.25, side + fray * 0.9 + crumbs * 0.6)) * (1.0 - smoothstep(1.2, 4.2, ahead + fray * 1.6)) * step(-${DEEP.toFixed(1)}, ahead));
		sheltered = max(sheltered, (1.0 - smoothstep(-0.2, 1.1, ahead + fray * 0.5)) * (1.0 - smoothstep(${(DOOR.w / 2).toFixed(2)}, ${(DOOR.w / 2 + 0.9).toFixed(2)}, side + fray * 0.5)) * step(-${DEEP.toFixed(1)}, ahead));
	}`).join('\n')}
	color = mix(color, dirt * vec3(0.66, 0.6, 0.52), mix(step(dots, trod * 1.25), min(1.0, trod * 1.25), spread) * 0.7);
	color *= 1.0 - 0.4 * mix(step(dots, sheltered * 1.2), min(1.0, sheltered * 1.2), spread);

	// Prints pressed where feet came down: dark in their hollow and lit along the far side of it, plainest in soft dirt, faint in grass, none in stone.
	vec2 pt = vAt.xz / ${PRINTS.span.toFixed(1)} * ${PRINTS.side.toFixed(1)};
	float soft = max(max(worn, verge), fallen * 0.6) * (1.0 - paved) * (1.0 - steep);
	soft = mix(0.4 * (1.0 - paved) * (1.0 - steep), 1.0, soft) * (1.0 - smoothstep(${(PRINTS.reach - 4).toFixed(1)}, ${PRINTS.reach.toFixed(1)}, length(vAt.xz - cameraPosition.xz)));
	if (soft > 0.0) {
		vec2 pu = pt / ${PRINTS.side.toFixed(1)};
		const float PT = ${(1 / PRINTS.side).toFixed(6)};
		float pressed = texture(uPrints, pu).r;
		float px = texture(uPrints, pu + vec2(PT, 0.0)).r - texture(uPrints, pu - vec2(PT, 0.0)).r;
		float pz = texture(uPrints, pu + vec2(0.0, PT)).r - texture(uPrints, pu - vec2(0.0, PT)).r;
		color *= 1.0 - 0.34 * pressed * soft;
		n = normalize(n + vec3(px, 0.0, pz) * 0.6 * soft);
	}

	// Two ruts, deeper here and shallower there. Their sides turn to the light and away from it.
	float off = astray(vAt.xz);
	float across = (abs(off) - ${RUT.at.toFixed(2)} - (murk(vAt.xz, 6.0) - 0.5) * 0.12) / ${RUT.w.toFixed(2)};
	float deep = exp(-across * across) * smoothstep(0.3, 0.6, murk(vAt.xz + 13.0, 11.0) + 0.12) * (1.0 - smoothstep(50.0, 110.0, far));
	color = mix(color, dirt * vec3(0.62, 0.58, 0.52), deep * 0.72);
	n = normalize(n + vec3(1.0, 0.0, 0.0) * sign(off) * clamp(across, -1.5, 1.5) * -deep * 0.55);

	// Blood soaks in, and the soil's own grain shows through it.
	vec3 gore = bled(vAt.xz, far);
	if (gore.x > 0.0) color = mix(color, crimson(gore.y, gore.z) * (0.75 + 0.8 * dot(color, vec3(0.333))), gore.x * 0.94);

	// It comes up over the hills at one place on its path, and goes behind them at another.
	float over = smoothstep(vKind.y - ${EDGE}, vKind.y + ${EDGE}, uAngle) * (1.0 - smoothstep(vKind.z - ${EDGE}, vKind.z + ${EDGE}, uAngle));
	float sunny = min(over, shaded(vAt, 1.0 - 0.8 * crowns(vAt.xz + uKey.xz / max(uKey.y, 0.12) * ${CROWNS.high.toFixed(1)}), 1.6)) * max(0.0, dot(n, uKey));
	// Under the very clouds that are seen.
	if (sunny > 0.0) sunny *= 1.0 - 0.72 * heap(vAt.xz / ${BASE.toFixed(1)} + uKey.xz / max(uKey.y, 0.14) * 1.2);
	vec3 light = uSkylight * (0.62 + 0.38 * n.y) * (1.0 - 0.1 * under) + uSunlight * 1.12 * sunny + uBurns * vKind.w;
	for (int i = ${STILL}; i < ${LAMPS}; i++) {
		vec3 to = uLamps[i].xyz - vAt;
		float near = max(0.0, 1.0 - length(to) / max(uLamps[i].w, 0.001));
		// Blades stand up to a light that is held low.
		light += uLampColors[i] * near * near * (0.6 + 0.4 * max(0.0, dot(n, normalize(to))));
	}
	float gloss = gore.x * gore.y * gore.z * pow(max(0.0, dot(n, normalize(uKey - gaze / far))), 24.0) * 0.5;
	color = hazy(graded(color * light + uSunlight * sunny * gloss), gaze / far, far);
	// No corners among grass, as in SPARED.
	gl_FragColor = vec4(few(color), max(max(worn, verge), steep));
}`,
	});
}
