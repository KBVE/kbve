import { BufferAttribute, BufferGeometry, DoubleSide, Mesh, PlaneGeometry, ShaderMaterial, Vector2, Vector3 } from 'three';
import { finish, heavens, murk, sky } from './day';

const G = 9.8;
/** How a stream is cut: along it, and round it. */
const ALONG = 22;
const ROUND = 9;
/** How many drops there are at once. */
const DROPS = 90;

const lit = /* glsl */ `
uniform vec3 uSunlight;
uniform vec3 uSkylight;
${sky}
${finish}
${murk}
/** Water with air in it, seen along \`gaze\`, whose skin faces \`n\`. */
vec3 wet(vec3 n, vec3 gaze, float white) {
	vec3 r = reflect(gaze, n);
	r.y = abs(r.y);
	float skims = 0.05 + 0.95 * pow(1.0 - abs(dot(n, gaze)), 3.0);
	vec3 light = uSkylight + uSunlight * (0.35 + 0.35 * max(0.0, dot(n, uKey)));
	vec3 own = mix(vec3(0.16, 0.25, 0.27), vec3(0.72, 0.8, 0.82), white) * light;
	return mix(own, air(r), skims * 0.6) + uSunlight * pow(max(0.0, dot(r, uKey)), 60.0) * 0.9;
}`;

/** How long water that leaves level takes to fall so far, in seconds. */
export const falls = (high: number): number => Math.sqrt((2 * high) / G);

/** Water that runs out of a pipe and falls: it thins as it gathers speed, and breaks up on its way. */
export class Stream {
	readonly mesh: Mesh<BufferGeometry, ShaderMaterial>;
	/** How long ago the water that leads left the pipe, and the last of it did, in seconds. */
	private head = 0;
	private tail = 0;
	private readonly uniforms = { ...heavens, uWay: { value: new Vector2() }, uSpan: { value: new Vector2() }, uLong: { value: 1 }, uWide: { value: 0.02 } };

	constructor(wide: number) {
		this.uniforms.uWide.value = wide;
		const at: number[] = [];
		const index: number[] = [];
		for (let i = 0; i <= ALONG; i++) for (let k = 0; k <= ROUND; k++) at.push(i / ALONG, k / ROUND, 0);
		for (let i = 0; i < ALONG; i++)
			for (let k = 0; k < ROUND; k++) {
				const a = i * (ROUND + 1) + k;
				index.push(a, a + 1, a + ROUND + 1, a + 1, a + ROUND + 2, a + ROUND + 1);
			}
		const g = new BufferGeometry().setAttribute('position', new BufferAttribute(new Float32Array(at), 3));
		g.setIndex(index);
		this.mesh = new Mesh(g, new ShaderMaterial({
			transparent: true,
			depthWrite: false,
			side: DoubleSide,
			uniforms: this.uniforms,
			vertexShader: /* glsl */ `
uniform vec2 uWay;
uniform float uLong;
uniform float uWide;
uniform float uNow;
${murk}
varying vec3 vAt;
varying vec3 vOut;
varying float vT;
varying float vRound;
void main() {
	float t = position.x * uLong, turn = position.y * 6.28318;
	float speed = length(vec2(uWay.x, ${G.toFixed(1)} * t));
	vec3 at = vec3(uWay.x * t, -${(G / 2).toFixed(1)} * t * t, 0.0);
	vec3 along = normalize(vec3(uWay.x, -${G.toFixed(1)} * t - 0.001, 0.0));
	vec3 up = vec3(-along.y, along.x, 0.0);
	vec3 out_ = up * cos(turn) + vec3(0.0, 0.0, 1.0) * sin(turn);
	float broken = t / uLong;
	float swells = murk(vec2(position.y, (t - uNow) * 2.2), 1.0) - 0.5;
	float r = uWide * (sqrt(uWay.x / speed) * 0.75 + 0.25) * (1.0 + swells * 1.5 * broken);
	vAt = (modelMatrix * vec4(at + out_ * r, 1.0)).xyz;
	vOut = normalize(mat3(modelMatrix) * out_);
	vT = t;
	vRound = position.y;
	gl_Position = projectionMatrix * viewMatrix * vec4(vAt, 1.0);
}`,
			fragmentShader: /* glsl */ `
uniform vec2 uSpan;
uniform float uLong;
varying vec3 vAt;
varying vec3 vOut;
varying float vT;
varying float vRound;
${lit}
void main() {
	if (vT > uSpan.x || vT < uSpan.y) discard;
	vec3 gaze = normalize(vAt - cameraPosition);
	vec3 n = normalize(vOut);
	if (dot(n, gaze) > 0.0) n = -n;
	float broken = vT / uLong;
	float strands = murk(vec2(vRound * 1.0, (vT - uNow) * 1.1), 1.0);
	float fine = murk(vec2(vRound * 3.0 + 0.3, (vT - uNow) * 2.7), 1.0);
	float white = smoothstep(0.42, 0.72, strands * 0.6 + fine * 0.4 + broken * 0.16);
	n = normalize(n + vec3(strands - 0.5, 0.0, fine - 0.5) * 0.9);
	// Low down there are gaps in it.
	if (broken > 0.55 && fine < (broken - 0.55) * 0.75) discard;
	float rim = 1.0 - abs(dot(normalize(vOut), gaze));
	gl_FragColor = vec4(few(graded(wet(n, gaze, white))), clamp(0.34 + 0.3 * rim + 0.5 * white, 0.0, 0.92));
}`,
		}));
		this.mesh.frustumCulled = this.mesh.visible = false;
	}

	/** Has it fall from where it is to `far` metres along and `down` metres under. */
	aim(far: number, down: number): void {
		const long = falls(down);
		this.uniforms.uLong.value = long;
		this.uniforms.uWay.value.set(far / long, 0);
	}

	/** Whether it has come all the way down, and still does. */
	get lands(): boolean {
		const long = this.uniforms.uLong.value;
		return this.head >= long && this.tail < long;
	}

	update(dt: number, runs: boolean): void {
		const long = this.uniforms.uLong.value;
		if (runs) {
			if (this.tail > 0) this.head = this.tail = 0;
			this.head = Math.min(long, this.head + dt);
		} else if (this.head > 0) {
			this.head = Math.min(long, this.head + dt);
			this.tail += dt;
			if (this.tail >= long) this.head = this.tail = 0;
		}
		this.uniforms.uSpan.value.set(this.head, this.tail);
		this.mesh.visible = this.head > 0;
	}
}

/** Drops thrown up by water, each falling by itself until it is gone. */
export class Spray {
	readonly mesh: Mesh<BufferGeometry, ShaderMaterial>;
	private next = 0;
	private last = -99;

	constructor() {
		const g = new BufferGeometry();
		const corner = new Float32Array(DROPS * 12);
		const index: number[] = [];
		for (let i = 0; i < DROPS; i++) {
			corner.set([-1, -1, 0, 1, -1, 0, 1, 1, 0, -1, 1, 0], i * 12);
			index.push(...[0, 1, 2, 0, 2, 3].map((k) => i * 4 + k));
		}
		g.setAttribute('position', new BufferAttribute(corner, 3));
		g.setAttribute('aFrom', new BufferAttribute(new Float32Array(DROPS * 12), 3));
		g.setAttribute('aSpeed', new BufferAttribute(new Float32Array(DROPS * 12), 3));
		g.setAttribute('aBorn', new BufferAttribute(new Float32Array(DROPS * 12).fill(-99), 3));
		g.setIndex(index);
		this.mesh = new Mesh(g, new ShaderMaterial({
			transparent: true,
			depthWrite: false,
			uniforms: { ...heavens },
			vertexShader: /* glsl */ `
attribute vec3 aFrom;
attribute vec3 aSpeed;
attribute vec3 aBorn;
uniform float uNow;
varying vec2 vOn;
varying vec3 vAt;
void main() {
	float age = uNow - aBorn.x;
	vOn = position.xy;
	vAt = aFrom + aSpeed * age - vec3(0.0, ${(G / 2).toFixed(1)}, 0.0) * age * age;
	vec4 view = viewMatrix * vec4(vAt, 1.0);
	vec2 falls = (mat3(viewMatrix) * (aSpeed - vec3(0.0, ${G.toFixed(1)}, 0.0) * age)).xy;
	float fast = length(falls);
	vec2 along = fast > 0.01 ? falls / fast : vec2(0.0, 1.0);
	view.xy += (vec2(along.y, -along.x) * position.x + along * position.y * (1.0 + min(1.6, fast * 0.5))) * aBorn.z;
	gl_Position = age >= 0.0 && age < aBorn.y ? projectionMatrix * view : vec4(2.0, 2.0, 2.0, 1.0);
}`,
			fragmentShader: /* glsl */ `
varying vec2 vOn;
varying vec3 vAt;
${lit}
void main() {
	float off = dot(vOn, vOn);
	if (off > 1.0) discard;
	vec3 gaze = normalize(vAt - cameraPosition);
	vec3 n = normalize(-gaze * sqrt(1.0 - off) + vec3(0.0, vOn.y, 0.0) * 0.7);
	gl_FragColor = vec4(few(graded(wet(n, gaze, 0.35 + 0.4 * off))), 0.75);
}`,
		}));
		this.mesh.frustumCulled = this.mesh.visible = false;
	}

	/** One of `size` metres across leaves `at` with `speed`, to be seen for `long` seconds. */
	add(at: Vector3, speed: Vector3, long: number, size: number): void {
		const now = heavens.uNow.value;
		const i = this.next++ % DROPS;
		const g = this.mesh.geometry;
		for (const [name, of] of [['aFrom', at.toArray()], ['aSpeed', speed.toArray()], ['aBorn', [now, long, size / 2]]] as const) {
			const a = g.getAttribute(name) as BufferAttribute;
			for (let k = 0; k < 4; k++) a.setXYZ(i * 4 + k, of[0], of[1], of[2]);
			a.needsUpdate = true;
		}
		this.last = Math.max(this.last, now + long);
		this.mesh.visible = true;
	}

	/** `n` of them fly out from a place, most of them toward `way`. */
	burst(at: Vector3, way: Vector3, n: number, fast: number, long = 0.5): void {
		for (let i = 0; i < n; i++) {
			const off = new Vector3(Math.random() - 0.5, Math.random() * 0.5, Math.random() - 0.5).multiplyScalar(1.3);
			this.add(at, off.add(way).multiplyScalar(fast * (0.4 + 0.6 * Math.random())), long * (0.6 + 0.4 * Math.random()), 0.006 + 0.01 * Math.random());
		}
	}

	update(): void {
		if (heavens.uNow.value > this.last) this.mesh.visible = false;
	}
}

/** The surface of water in a trough, so deep all over. */
export function basin(w: number, d: number, deep: number): BufferGeometry {
	const g = new PlaneGeometry(w, d).rotateX(-Math.PI / 2);
	return g.setAttribute('aDeep', new BufferAttribute(new Float32Array(g.getAttribute('position').count).fill(deep), 1));
}
