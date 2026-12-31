import { BufferAttribute, BufferGeometry, Mesh, ShaderMaterial } from 'three';
import { finish, heavens, murk, sky } from './day';
import { HEARTHS, LAMPS, scene as shared } from './psx';
import { TARN, height, shore, tarn } from './valley';
import { ringed, type Rings } from './water';

/** How finely its surface is cut, in metres. */
const CUT = 2;

/** The surface of the tarn, out to where its bank comes up through it. */
function surface(): BufferGeometry {
	const [position, deep]: [number[], number[]] = [[], []];
	const level = tarn();
	const [w, l] = [Math.ceil((TARN.wide * 1.4) / CUT) * CUT, Math.ceil((TARN.long * 1.4) / CUT) * CUT];
	for (let z = TARN.z - l; z < TARN.z + l; z += CUT)
		for (let x = TARN.x - w; x < TARN.x + w; x += CUT) {
			const four = [[0, 0], [0, 1], [1, 1], [0, 0], [1, 1], [1, 0]].map(([a, b]) => [x + a * CUT, z + b * CUT]);
			if (four.every(([a, b]) => shore(a, b) > 0)) continue;
			for (const [a, b] of four) {
				position.push(a, level, b);
				deep.push(level - height(a, b));
	}
		}
	return new BufferGeometry().setAttribute('position', new BufferAttribute(new Float32Array(position), 3)).setAttribute('aDeep', new BufferAttribute(new Float32Array(deep), 1));
}

/** Water under the sky: the sky lies in it, the sun glitters on it, and where it is shallow its bed shows through. */
export const open = (rings: Rings): ShaderMaterial =>
	new ShaderMaterial({
		transparent: true,
		depthWrite: false,
		uniforms: { ...heavens, uRings: rings.uniform, uLamps: shared.uLamps, uLampColors: shared.uLampColors, uHearths: shared.uHearths, uHearthCount: shared.uHearthCount, uHearthLight: shared.uHearthLight },
		vertexShader: /* glsl */ `
attribute float aDeep;
varying vec3 vAt;
varying float vDeep;
void main() {
	vAt = (modelMatrix * vec4(position, 1.0)).xyz;
	vDeep = aDeep;
	gl_Position = projectionMatrix * viewMatrix * vec4(vAt, 1.0);
}`,
		fragmentShader: /* glsl */ `
uniform vec3 uSunlight;
uniform vec3 uSkylight;
uniform vec4 uLamps[${LAMPS}];
uniform vec3 uLampColors[${LAMPS}];
uniform vec4 uHearths[${HEARTHS}];
uniform int uHearthCount;
uniform vec3 uHearthLight;
varying vec3 vAt;
varying float vDeep;
${sky}
${finish}
${murk}
${ringed}
void main() {
	if (vDeep <= 0.0) discard;
	vec3 gaze = vAt - cameraPosition;
	float far = length(gaze);
	gaze /= far;
	// Ripples go with the wind, and are too small to be told apart from far off.
	float calm = 1.0 / (1.0 + far * 0.03);
	vec2 at = vAt.xz - uDrift * 0.12;
	vec2 lean = vec2(murk(at, 2.3) + murk(at + 5.0, 0.9) * 0.6, murk(at + 11.0, 2.3) + murk(at + 17.0, 0.9) * 0.6) - 0.8;
	lean *= (0.05 + 0.09 * uWind.z) * calm;
	vec3 rings = ringed(vAt.xz, uNow);
	lean += rings.xy;
	vec3 n = normalize(vec3(lean.x, 1.0, lean.y));
	vec3 r = reflect(gaze, n);
	r.y = abs(r.y);
	// The hills about lie in it lowest down, then the sky with its clouds.
	vec3 hills = vec3(0.10, 0.13, 0.07) * (uSkylight + uSunlight * 0.4);
	vec3 above = air(r);
	above = mix(above, uSkylight * 1.1 + uSunlight * 0.35, 0.6 * heap(vAt.xz / 300.0 + r.xz / max(r.y, 0.14)));
	vec3 seen = mix(hills, above, smoothstep(0.12, 0.34, r.y + (murk(r.xz * 9.0, 4.0) - 0.5) * 0.12));
	float skims = 0.04 + 0.96 * pow(1.0 - max(0.0, dot(n, -gaze)), 4.0);
	vec3 light = uSkylight + uSunlight * max(0.0, uKey.y);
	vec3 own = vec3(0.035, 0.06, 0.05) * light;
	vec3 color = mix(own, seen, skims);
	color += uSunlight * pow(max(0.0, dot(r, uKey)), 220.0) * 1.6 + light * max(0.0, rings.z) * 0.35;
	for (int i = 1; i < ${LAMPS}; i++) {
		vec3 to = uLamps[i].xyz - vAt;
		float lit = max(0.0, 1.0 - length(to) / max(uLamps[i].w, 0.001));
		color += uLampColors[i] * lit * pow(max(0.0, dot(r, normalize(to))), 60.0) * 0.6;
	}
	for (int i = 0; i < uHearthCount; i++) {
		vec3 to = uHearths[i].xyz - vAt;
		float lit = max(0.0, 1.0 - length(to) / uHearths[i].w);
		color += uHearthLight * lit * pow(max(0.0, dot(r, normalize(to))), 60.0) * 0.6;
	}
	float alpha = max(mix(0.25, 0.93, smoothstep(0.0, 0.7, vDeep)), skims) * smoothstep(0.0, 0.05, vDeep);
	gl_FragColor = vec4(few(hazy(graded(color), gaze, far)), alpha);
}`,
	});

export const mere = (rings: Rings): Mesh => new Mesh(surface(), open(rings));
