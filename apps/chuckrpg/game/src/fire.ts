import { type Camera, CustomBlending, Data3DTexture, LinearFilter, OneFactor, OneMinusSrcAlphaFactor, PlaneGeometry, RGBAFormat, RepeatWrapping, ShaderMaterial, ZeroFactor } from 'three';
import { dice } from './dungeon';
import { scene as shared } from './psx';

/** A campfire as it was first made is this wide and tall, in metres, and a torch's is this much smaller. */
const WIDE = 2.25;
const TALL = 2.45;
const SMALL = 0.36;
/** How far from its middle any of it is seen, in the campfire's metres. */
const SEEN = 0.8;
/** What it is drawn on, with room for its glow and sparks, in metres. */
const ACROSS = 1.1;
const UPRIGHT = 1.3;
/** How far toward the eye it is drawn, so that leaning back it is not cut off by the wall it hangs on, in metres. */
const OFF = 0.12;
const STEPS = 12;

/** Noise that repeats, as rough small as it is large, and the same three more times from elsewhere in it. */
function mixed(side = 48): Data3DTexture {
	const roll = dice(321);
	const ease = (t: number) => t * t * t * (t * (t * 6 - 15) + 10);
	const field = new Float32Array(side ** 3);
	const loud = new Float32Array(side ** 3).fill(1);
	for (const cells of [5, 15, 45]) {
		const slopes = Float32Array.from({ length: cells ** 3 * 3 }, () => roll(2048) / 1023.5 - 1);
		// Where each texel is between two cells, worked out once for all three ways.
		const line = Array.from({ length: side }, (_, i) => {
			const at = (i / side) * cells;
			const low = Math.floor(at);
			return { low, high: (low + 1) % cells, t: at - low, e: ease(at - low) };
		});
		let i = 0;
		for (const z of line)
			for (const y of line)
				for (const x of line) {
					const on = (cx: number, cy: number, cz: number, dx: number, dy: number, dz: number) => {
						const k = ((cz * cells + cy) * cells + cx) * 3;
						return slopes[k] * dx + slopes[k + 1] * dy + slopes[k + 2] * dz;
					};
					const row = (cy: number, cz: number, dy: number, dz: number) => {
						const a = on(x.low, cy, cz, x.t, dy, dz);
						return a + (on(x.high, cy, cz, x.t - 1, dy, dz) - a) * x.e;
					};
					const flat = (cz: number, dz: number) => {
						const a = row(y.low, cz, y.t, dz);
						return a + (row(y.high, cz, y.t - 1, dz) - a) * y.e;
					};
					const near = flat(z.low, z.t);
					const n = Math.max(-1, Math.min(1, (near + (flat(z.high, z.t - 1) - near) * z.e) * 1.6));
					field[i] += n * loud[i];
					// It is smooth where it is low.
					loud[i++] *= (n + 1) / 2;
				}
	}
	const data = new Uint8Array(side ** 3 * 4);
	for (let i = 0; i < side ** 3; i++) for (let c = 0; c < 4; c++) data[i * 4 + c] = 255 * Math.max(0, Math.min(1, 0.5 - field[(i + c * 29873) % side ** 3] / 1.5));
	const map = new Data3DTexture(data, side, side, side);
	map.format = RGBAFormat;
	map.wrapS = map.wrapT = map.wrapR = RepeatWrapping;
	map.magFilter = map.minFilter = LinearFilter;
	map.needsUpdate = true;
	return map;
}

let made: Data3DTexture | null = null;
/** The one such noise there is. */
export const noise = (): Data3DTexture => (made ??= mixed());

/** What a flame is drawn on: its foot is at the origin, and it turns to the eye by itself. */
export const flame = () => new PlaneGeometry(ACROSS, UPRIGHT).translate(0, (TALL * SMALL) / 2, 0);

/** Fire with a body, looked through step by step, after Dari0us's Godot-Spatial-Fire-Raymarched. Given the `eye`, it burns in that camera's own space, but upright in the room. One that `roams` is carried about; it is a number and not a shader of its own, which would be compiled when the first is thrown. */
export function fire(eye?: Camera, roams = !!eye): ShaderMaterial {
	return new ShaderMaterial({
		defines: eye ? { HELD: 1 } : {},
		transparent: true,
		blending: CustomBlending,
		blendSrc: OneFactor,
		blendDst: OneMinusSrcAlphaFactor,
		// What alpha it leaves tells `Shade` where not to darken. One that is held comes after that, on the screen itself.
		blendSrcAlpha: ZeroFactor,
		blendDstAlpha: eye ? OneFactor : OneMinusSrcAlphaFactor,
		depthWrite: false,
		uniforms: { uFogRange: shared.uFogRange, uNow: shared.uNow, uRoams: { value: roams ? 1 : 0 }, uNoise: { value: noise() }, ...(eye && { uPlace: { value: eye.matrixWorld }, uBack: { value: eye.matrixWorldInverse } }) },
		vertexShader: /* glsl */ `
uniform vec2 uFogRange;
uniform float uRoams;
#ifdef HELD
uniform mat4 uPlace;
uniform mat4 uBack;
#endif
varying vec2 vAt;
varying float vOwn;
varying float vClear;
varying vec3 vEye;
varying vec3 vSide;
varying vec3 vRise;
void main() {
#ifdef HELD
	vec3 foot = (uPlace * modelMatrix[3]).xyz;
	vec3 from = uPlace[3].xyz;
#else
	vec3 foot = modelMatrix[3].xyz;
	vec3 from = cameraPosition;
#endif
	float big = length(modelMatrix[1].xyz);
	float unit = ${SMALL.toFixed(3)} * big;
	// One that is carried would race through the noise.
	vOwn = mix(fract(foot.x * 0.37 + foot.z * 0.73) * 17.0, 5.0, uRoams);
	vec3 middle = foot + vec3(0.0, ${(TALL / 2).toFixed(3)} * unit, 0.0);
	vec3 eye = from - middle;
	vec3 to = normalize(eye);
	vSide = normalize(vec3(to.z, 0.0, -to.x) + vec3(1e-5, 0.0, 0.0));
	vRise = cross(to, vSide);
	vec2 at = vec2(position.x, position.y - ${((TALL * SMALL) / 2).toFixed(4)}) * big;
#ifdef HELD
	float off = 0.0;
#else
	float off = min(${OFF} * big, length(eye) * 0.5);
#endif
	// Nearer and as much smaller, so that it looks the same.
	vec3 place = middle + to * off + (vSide * at.x + vRise * at.y) * (1.0 - off / length(eye));
	// From here on in the campfire's metres, from its middle.
	vAt = at / unit;
	vEye = eye / unit;
#ifdef HELD
	vec4 view = viewMatrix * uBack * vec4(place, 1.0);
#else
	vec4 view = viewMatrix * vec4(place, 1.0);
#endif
	// Fire is seen from further off than stone is.
	vClear = 1.0 - smoothstep(uFogRange.x + 4.0, uFogRange.y + 3.0, -view.z);
	gl_Position = projectionMatrix * view;
}`,
		fragmentShader: /* glsl */ `
precision highp sampler3D;
uniform sampler3D uNoise;
uniform float uNow;
varying vec2 vAt;
varying float vOwn;
varying float vClear;
varying vec3 vEye;
varying vec3 vSide;
varying vec3 vRise;
const vec3 CORE = vec3(1.0, 0.64, 0.2);
const vec3 MID = vec3(1.0, 0.3, 0.015);
const vec3 OUTER = vec3(0.6, 0.07, 0.0);
const vec3 SMOKE = vec3(-0.067);
const float TALL = ${TALL.toFixed(2)};
const float HALF = ${(WIDE / 2).toFixed(3)};
float speck(float n) { return fract(sin(n * 12.9898 + vOwn) * 43758.5453); }
void main() {
	float now = uNow + vOwn;
	vec3 way = normalize(vSide * vAt.x + vRise * vAt.y - vEye);
	vec3 big = vec3(${SEEN}, TALL * 0.5, ${SEEN});
	vec3 a = (-big - vEye) / way, b = (big - vEye) / way;
	vec3 low = min(a, b), high = max(a, b);
	float from = max(0.0, max(low.x, max(low.y, low.z))), to = min(high.x, min(high.y, high.z));
	vec3 color = vec3(0.0);
	float alpha = 0.0;
	if (to > from) {
		float far = (to - from) / ${STEPS}.0;
		// Each pixel starts its steps elsewhere, or they would be seen as layers.
		float start = 0.25 + 0.5 * fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
		for (int i = 0; i < ${STEPS}; i++) {
			vec3 p = vEye + way * (from + (float(i) + start) * far);
			float up = p.y / TALL + 0.5;
			// A torch's head is narrower than a fire of logs.
			float foot = mix(0.4, 0.95, smoothstep(0.0, 0.3, up)) * (1.0 - 0.45 * smoothstep(0.3, 0.9, up));
			float out_ = length(p.xz) / (HALF * foot);
			if (out_ > 0.7) continue;
			vec3 own = p + vOwn;
			vec3 wobble = (texture(uNoise, own * 0.125 - vec3(0.0, now * 0.16, 0.0)).gba - 0.5) * 2.0;
			vec2 q = abs(p.xz) / (1.0 - up * 0.425) - HALF;
			// Nothing eats at it from below, where it burns.
			float edge = max(max(q.x, q.y), p.y - TALL * 0.5) + texture(uNoise, (own + wobble) * 0.225 - vec3(0.0, now * 0.54, 0.0)).r * 0.3;
			if (edge > 0.0) continue;
			float lick = texture(uNoise, (own * vec3(1.0, 0.75, 1.0) + wobble * 0.7) * 0.43 - vec3(0.0, now * 0.81, 0.0)).r - 0.26 * pow(1.0 - up, 1.5) * smoothstep(0.6, 0.05, out_);
			float thick = smoothstep(0.0, 4.5, -edge * 0.5 + 1.0 - smoothstep(0.344, 0.516, lick));
			thick *= (1.0 - pow(smoothstep(0.5, 1.0, up), 0.333)) * smoothstep(0.7, 0.0, out_);
			float part = (1.0 - exp(-thick * far * 34.0)) * (1.0 - alpha);
			vec3 tint = mix(mix(OUTER, MID, smoothstep(0.015, 0.09, thick)), CORE, smoothstep(0.08, 0.2, thick));
			color += mix(tint, SMOKE, smoothstep(0.6, 1.0, up * (1.0 - thick))) * part;
			alpha += part;
		}
	}
	// Brighter than a screen goes, so what is brightest turns white.
	color = 1.0 - exp(-max(color, 0.0) * 4.8);
	vec2 about = (vAt + vec2(0.0, 0.45)) / vec2(1.25, 1.5);
	float glow = pow(max(0.0, 1.0 - length(about)), 2.0) * (0.9 + 0.1 * sin(now * 11.0) * sin(now * 7.3));
	// What is thin is seen through, and lets its light through too.
	vec3 light = color * mix(alpha, 1.0, 0.35) + vec3(0.5, 0.2, 0.04) * glow * (1.0 - alpha);
	for (int i = 0; i < 4; i++) {
		float turn = now * 0.6 + float(i) / 4.0;
		float go = fract(turn), mine = floor(turn) + float(i) * 7.0;
		vec2 spark = vec2((speck(mine) - 0.5) * 0.8 + sin(go * 9.0 + mine) * 0.15, mix(-0.4, 1.7, go));
		if (speck(mine + 3.0) < 0.6 && distance(vAt, spark) < 0.022) {
			light = mix(vec3(1.0, 0.8, 0.4), vec3(0.9, 0.25, 0.04), go);
			alpha = 1.0 - go * go;
			light *= alpha;
		}
	}
	gl_FragColor = vec4(light, alpha) * vClear;
}`,
	});
}
