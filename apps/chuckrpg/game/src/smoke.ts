import { Color, PlaneGeometry, ShaderMaterial } from 'three';
import { scene as shared } from './psx';

/** How wide and high a plume is drawn, in metres. Its foot is at the origin. */
const PLUME = { w: 0.55, h: 1.15 };
export const plume = () => new PlaneGeometry(PLUME.w, PLUME.h).translate(0, PLUME.h / 2, 0);

/** Smoke that rises in hard puffs, thinning as it goes. `uMuch` is how thick it is, 0 to 1. */
export function smoke(): ShaderMaterial {
	return new ShaderMaterial({
		transparent: true,
		depthWrite: false,
		uniforms: { uNow: shared.uNow, uMuch: { value: 1 }, uInk: { value: new Color(0.8, 0.77, 0.72) } },
		vertexShader: /* glsl */ `
varying vec2 vAt;
void main() {
	vAt = uv;
	// It stands upright and turns to the eye.
	vec3 foot = modelMatrix[3].xyz;
	vec2 to = normalize(cameraPosition.xz - foot.xz);
	vec3 place = foot + vec3(to.y, 0.0, -to.x) * position.x + vec3(0.0, position.y, 0.0);
	gl_Position = projectionMatrix * viewMatrix * vec4(place, 1.0);
}`,
		fragmentShader: /* glsl */ `
uniform float uNow;
uniform float uMuch;
uniform vec3 uInk;
varying vec2 vAt;
float hash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
float puff(vec2 p) {
	vec2 i = floor(p), f = fract(p);
	f = f * f * (3.0 - 2.0 * f);
	return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), f.x), mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0)), f.x), f.y);
}
void main() {
	vec2 at = (floor(vAt * vec2(36.0, 84.0)) + 0.5) / vec2(36.0, 84.0);
	float up = at.y;
	float bend = (puff(vec2(up * 2.5 - uNow * 0.7, 3.0)) - 0.5) * 0.5 * up;
	float off = abs(at.x - 0.5 - bend) / mix(0.12, 0.42, up);
	float n = puff(vec2(at.x * 7.0, up * 8.0 - uNow * 2.2)) * 0.65 + puff(vec2(at.x * 15.0 + 9.0, up * 17.0 - uNow * 3.4)) * 0.35;
	float much = (1.0 - off * off) * (1.0 - up) * smoothstep(0.0, 0.06, up) * uMuch;
	float thick = floor(clamp(much * 2.4 - n * 1.1, 0.0, 1.0) * 5.0) / 5.0;
	if (thick <= 0.0) discard;
	gl_FragColor = vec4(uInk * (0.7 + 0.45 * n), thick * 0.85);
}`,
	});
}
