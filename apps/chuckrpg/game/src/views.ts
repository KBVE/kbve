import { Camera, Color, DoubleSide, LinearFilter, LinearMipmapLinearFilter, Mesh, NoBlending, PlaneGeometry, Scene, ShaderMaterial, Vector2, Vector4, WebGLRenderTarget, type InstancedBufferGeometry, type Texture, type WebGLRenderer } from 'three';
import { KINDS } from './flowers';

/** The pictures flowers and leafy plants have further off: each kind from many ways, drawn once from its own shape. */

/** From how many ways about it, and how far above the ground each is, in degrees: four in five plants are seen from between 0 and 20, on foot or on horseback, and few from over 30 or from below. */
export const WAYS = 24;
export const RISES = [8, 22] as const;
/** From what height the upper ones are taken, and how much each plant is before or after others in it, in degrees. */
const UPPER = 15;
const STRAY = 4;
/** Over which part of the way to the next picture it comes, and the last one goes. */
const OVER = [0.4, 0.6] as const;
/** Texels to a metre, as many as a plant has pixels where its shape goes; the page's width; and what is left free about a picture, so that no smaller one of the page mixes two. */
export const SCALE = { fine: 56, wide: 3072, free: 4 } as const;
const { fine: FINE, wide: WIDE, free: FREE } = SCALE;
/** What a plant's light is made up for where its corners are not known: see `facing` in flora.ts. */
const LIT = 0.955;

/** Where the pictures of one kind from one height are: a row of `WAYS` of them, each `w` by `h` texels, how far below its foot they begin, in metres, and how much of the ground's slope all of it follows, 0 to 1: its lowest leaves lie on that, and what is over them does not. */
export type Strip = { x: number; y: number; w: number; h: number; low: number; lies: number };

/** Those of each kind, by height, and how high the page is. */
export function strips(): { all: Strip[]; high: number } {
	const all = KINDS.flatMap(({ at }) =>
		RISES.map((degrees) => {
			const [c, s] = [Math.cos((degrees * Math.PI) / 180), Math.sin((degrees * Math.PI) / 180)];
			let [out, low, top, follows, all] = [0, 0, 0, 0, 0];
			for (let i = 0; i < at.length; i += 3) {
				const [r, y] = [Math.hypot(at[i], at[i + 2]) / 1000, at[i + 1] / 1000];
				[out, low, top] = [Math.max(out, r), Math.min(low, y * c - r * s), Math.max(top, y * c + r * s)];
				[follows, all] = [follows + r * r * (1 - Math.min(1, Math.max(0, y) * 3)), all + r * r];
			}
			const texels = (metres: number) => Math.ceil((metres * FINE + FREE * 2) / 8) * 8;
			return { x: 0, y: 0, w: texels(out * 2), h: texels(top - low), low, lies: follows / all };
		}),
	);
	const rows: { x: number; y: number }[] = [];
	let high = 0;
	for (const one of [...all].sort((a, b) => b.h - a.h)) {
		let row = rows.find(({ x }) => x + one.w * WAYS <= WIDE);
		if (!row) {
			rows.push((row = { x: 0, y: high }));
			high += one.h;
		}
		[one.x, one.y] = [row.x, row.y];
		row.x += one.w * WAYS;
	}
	return { all, high };
}
const PAGE = strips();

/** Which pictures a plant has: the row, the first of two in it and how far it has gone over into the next. `x` and `z` are the way to the eye, `up` how far above the foot that is, and `stray` the plant's own number, 0 to 1. */
export function viewed(turn: number, x: number, z: number, up: number, stray: number): { rise: number; way: number; over: number } {
	const rises = (Math.atan2(up, Math.hypot(x, z)) * 180) / Math.PI + (stray - 0.5) * STRAY;
	const about = (Math.atan2(z, x) - turn) / (Math.PI * 2);
	const way = (about - Math.floor(about)) * WAYS;
	const t = Math.max(0, Math.min(1, (way - Math.floor(way) - OVER[0]) / (OVER[1] - OVER[0])));
	return { rise: rises < UPPER ? 0 : 1, way: Math.floor(way) % WAYS, over: t * t * (3 - 2 * t) };
}

/** How many are drawn at once: a whole row at twice its size would be wider than some graphics cards can have. */
const SOME = WAYS / 2;
const float = (v: number) => v.toFixed(4);
/** The same for a shader, and where on the page a corner of a picture is. */
export const views = /* glsl */ `
const vec4 STRIPS[${PAGE.all.length}] = vec4[${PAGE.all.length}](${PAGE.all.map(({ x, y, w, h }) => `vec4(${[x, y, w, h].map(float).join()})`).join()});
const vec2 FEET[${PAGE.all.length}] = vec2[${PAGE.all.length}](${PAGE.all.map(({ low, lies }) => `vec2(${float(low)}, ${float(lies)})`).join()});
const float RISES[${RISES.length}] = float[${RISES.length}](${RISES.map((v) => float(Math.cos((v * Math.PI) / 180))).join()});
vec3 viewed(float turn, vec2 to, float up, float stray) {
	float rises = degrees(atan(up, length(to))) + (stray - 0.5) * ${float(STRAY)};
	float way = fract((atan(to.y, to.x) - turn) / 6.2831853) * ${float(WAYS)};
	return vec3(step(${float(UPPER)}, rises), mod(floor(way), ${float(WAYS)}), smoothstep(${OVER.map(float).join()}, fract(way)));
}
vec2 paged(vec4 strip, float way, vec2 corner) {
	return (strip.xy + vec2((way + 0.5) * strip.z + (corner.x - 0.5) * (strip.z - ${float(FREE * 2)}), ${float(FREE)} + corner.y * (strip.w - ${float(FREE * 2)}))) / vec2(${float(WIDE)}, ${float(PAGE.high)});
}
/** How wide and high a picture is, in metres. */
vec2 spans(vec4 strip) {
	return (strip.zw - ${float(FREE * 2)}) / ${float(FINE)};
}
/** How the sun lights the whole of a plant seen from a way, where its shape is lit corner by corner. */
float faced(vec3 to, vec3 key) {
	return ${float(1.08 * (0.86 + 0.08))} + ${float(1.08 * 0.26)} * (0.3625 + 0.1375 * dot(to, key));
}`;

/** Draws them, a kind each frame, and hands over the page: its colours are as strong as they cover a texel, so what is cut away has none to give. */
export async function drawn(renderer: WebGLRenderer, kinds: readonly InstancedBufferGeometry[], page: Texture): Promise<Texture> {
	const { all, high } = PAGE;
	const map = new WebGLRenderTarget(WIDE, high, { depthBuffer: false, minFilter: LinearMipmapLinearFilter, magFilter: LinearFilter, generateMipmaps: true });
	const [wide, tall] = [Math.max(...all.map(({ w }) => w)) * SOME * 2, Math.max(...all.map(({ h }) => h)) * 2];
	const large = new WebGLRenderTarget(wide, tall, { minFilter: LinearFilter, magFilter: LinearFilter, samples: 4 });
	const strip = { value: new Vector4() };
	const rise = { value: new Vector4() };
	const stuff = new ShaderMaterial({
		side: DoubleSide,
		blending: NoBlending,
		uniforms: { uPage: { value: page }, uStrip: strip, uRise: rise },
		vertexShader: /* glsl */ `
attribute float aOut;
uniform vec4 uStrip;
// The sine and cosine of the height it is seen from, and how far down the picture begins, and which way is the first.
uniform vec4 uRise;
varying vec3 vFace;
centroid varying vec2 vLie;
varying float vDark;
void main() {
	float turn = (float(gl_InstanceID) + uRise.w) * ${float((Math.PI * 2) / WAYS)};
	vec2 to = vec2(cos(turn), sin(turn));
	float near = dot(position.xz, to);
	vec2 at = vec2(dot(position.xz, vec2(to.y, -to.x)), position.y * uRise.y - near * uRise.x - uRise.z) * ${float(FINE)};
	at += vec2((float(gl_InstanceID) + 0.5) * uStrip.z, ${float(FREE)});
	gl_Position = vec4(at / vec2(uStrip.z * ${float(SOME)}, uStrip.w) * 2.0 - 1.0, -0.4 * (near * uRise.y + position.y * uRise.x), 1.0);
	vFace = normal;
	vLie = uv;
	vDark = mix(0.45, 1.08, smoothstep(0.0, 0.4, position.y)) / 1.08 * mix(0.35, 1.0, aOut * aOut);
}`,
		fragmentShader: /* glsl */ `
uniform sampler2D uPage;
varying vec3 vFace;
centroid varying vec2 vLie;
varying float vDark;
void main() {
	vec4 page = texture(uPage, vLie);
	if (page.a < 0.5) discard;
	float up = normalize(vFace).y * (gl_FrontFacing ? 1.0 : -1.0);
	gl_FragColor = vec4(page.rgb * vDark * (${float(LIT)} + 0.08 * up) / ${float(LIT + 0.08)}, 1.0);
}`,
	});
	const less = new ShaderMaterial({
		blending: NoBlending,
		depthTest: false,
		depthWrite: false,
		uniforms: { uLarge: { value: large.texture }, uPart: { value: new Vector2() } },
		vertexShader: 'uniform vec2 uPart;\nvarying vec2 vAt;\nvoid main() { vAt = (position.xy * 0.5 + 0.5) * uPart; gl_Position = vec4(position.xy, 0.0, 1.0); }',
		fragmentShader: 'uniform sampler2D uLarge;\nvarying vec2 vAt;\nvoid main() { gl_FragColor = texture(uLarge, vAt); }',
	});
	const eye = new Camera();
	const [plants, whole] = [new Scene(), new Scene()];
	const mesh = new Mesh(kinds[0], stuff);
	const sheet = new Mesh(new PlaneGeometry(2, 2), less);
	mesh.frustumCulled = sheet.frustumCulled = false;
	plants.add(mesh);
	whole.add(sheet);
	renderer.setRenderTarget(large);
	const made = [plants, whole].map((scene) => renderer.compileAsync(scene, eye));
	renderer.setRenderTarget(null);
	await Promise.all(made);
	const was = new Color();
	for (const [k, kind] of kinds.entries()) {
		await new Promise(requestAnimationFrame);
		const [on, alpha, count] = [renderer.getRenderTarget(), renderer.getClearAlpha(), kind.instanceCount];
		renderer.getClearColor(was);
		renderer.setClearColor(0, 0);
		mesh.geometry = kind;
		kind.instanceCount = SOME;
		for (let n = 0; n < RISES.length * 2; n++) {
			const [up, first] = [n >> 1, (n & 1) * SOME];
			const { x, y, w, h, low } = all[k * RISES.length + up];
			const angle = (RISES[up] * Math.PI) / 180;
			strip.value.set(x, y, w, h);
			rise.value.set(Math.sin(angle), Math.cos(angle), low, first);
			large.viewport.set(0, 0, w * SOME * 2, h * 2);
			renderer.setRenderTarget(large);
			renderer.clear();
			renderer.render(plants, eye);
			less.uniforms.uPart.value.set((w * SOME * 2) / wide, (h * 2) / tall);
			map.viewport.set(x + first * w, y, w * SOME, h);
			renderer.setRenderTarget(map);
			renderer.render(whole, eye);
		}
		kind.instanceCount = count;
		renderer.setRenderTarget(on);
		renderer.setClearColor(was, alpha);
	}
	for (const one of [large, stuff, less, sheet.geometry]) one.dispose();
	return map.texture;
}
