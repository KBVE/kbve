import { AddEquation, BufferAttribute, BufferGeometry, Camera, CustomBlending, DataTexture, LinearFilter, MaxEquation, Mesh, NoBlending, OneFactor, PlaneGeometry, RGFormat, RedFormat, Scene, ShaderMaterial, Vector2, WebGLRenderTarget, type Vector3, type WebGLRenderer } from 'three';

/** The map of blood on the ground about the player: how many texels a side, how many metres it spans, and how far off blood is still seen. */
const SPLASH = { side: 1536, span: 44, reach: 20 } as const;
/** How far the player goes before it is drawn about them anew, in metres, and how often it is while any of it dries, in seconds. */
const MOVES = 1.5;
const DRIES = { every: 1, over: 45 };
/** A map with a thickness and a wetness to a texel. */
const map = new WebGLRenderTarget(SPLASH.side, SPLASH.side, { depthBuffer: false, format: RGFormat, minFilter: LinearFilter, magFilter: LinearFilter });
const middle = new Vector2(1e6, 1e6);
/** For the shaders of the ground and of what lies and grows on it. */
export const splashed = { uSplash: { value: map.texture }, uSplashed: { value: middle } };

/** Blood at a place on the ground `far` off: how much of it is covered, how thick, both 0 as it is lost to sight, and how wet; and its colour. */
export const bled = /* glsl */ `
uniform sampler2D uSplash;
uniform vec2 uSplashed;
vec3 bled(vec2 at, float far) {
	float near = 1.0 - smoothstep(${(SPLASH.reach - 5).toFixed(1)}, ${SPLASH.reach.toFixed(1)}, far);
	if (near <= 0.0) return vec3(0.0);
	vec2 is = textureLod(uSplash, (at - uSplashed) / ${SPLASH.span.toFixed(1)} + 0.5, 0.0).rg;
	return vec3(smoothstep(0.3, 0.42, is.r) * near, is.r * near, is.g);
}
vec3 crimson(float thick, float wet) {
	return mix(vec3(0.27, 0.085, 0.06), mix(vec3(0.5, 0.03, 0.03), vec3(0.24, 0.0, 0.01), smoothstep(0.35, 0.9, thick)), wet);
}`;

/** A stain as the map has it: half its length and width along `u` and `v`, which of the shapes it has and when it fell. */
export interface Splash {
	at: Vector3;
	u: Vector3;
	v: Vector3;
	/** What is left of its size, 0 to 1. */
	size: number;
	shape: number;
	born: number;
}

/** Draws blood that lies on the ground into the map about the player. */
export class Spatter {
	private readonly geometry = new BufferGeometry();
	private readonly scene = new Scene();
	private readonly eye = new Camera();
	private readonly now = { value: 0 };
	private drawn = -Infinity;
	private fell = -Infinity;
	/** Whether it is to be drawn anew. */
	stale = true;

	constructor(shapes: Uint8Array, side: number, private readonly most: number) {
		const many = shapes.length / side / side;
		const picture = new DataTexture(shapes, side * many, side, RedFormat);
		picture.minFilter = picture.magFilter = LinearFilter;
		picture.needsUpdate = true;
		for (const name of ['position', 'aSpot']) this.geometry.setAttribute(name, new BufferAttribute(new Float32Array(most * 4 * 3), 3));
		this.geometry.setIndex(Array.from({ length: most }, (_, i) => [0, 1, 2, 0, 2, 3].map((k) => i * 4 + k)).flat());
		this.geometry.setDrawRange(0, 0);
		const wipe = new Mesh(new PlaneGeometry(2, 2), new ShaderMaterial({ depthTest: false, depthWrite: false, blending: NoBlending, vertexShader: 'void main() { gl_Position = vec4(position.xy, 0.0, 1.0); }', fragmentShader: 'void main() { gl_FragColor = vec4(0.0); }' }));
		const splashes = new Mesh(
			this.geometry,
			new ShaderMaterial({
				depthTest: false,
				depthWrite: false,
				transparent: true,
				blending: CustomBlending,
				blendEquation: MaxEquation,
				blendEquationAlpha: AddEquation,
				blendSrc: OneFactor,
				blendDst: OneFactor,
				uniforms: { uShapes: { value: picture }, uMiddle: { value: middle }, uNow: this.now },
				vertexShader: /* glsl */ `
attribute vec3 aSpot;
uniform vec2 uMiddle;
varying vec3 vSpot;
varying float vShape;
void main() {
	vSpot = aSpot;
	vShape = position.z;
	gl_Position = vec4((position.xy - uMiddle) / ${(SPLASH.span / 2).toFixed(1)}, 0.0, 1.0);
}`,
				fragmentShader: /* glsl */ `
uniform sampler2D uShapes;
uniform float uNow;
varying vec3 vSpot;
varying float vShape;
void main() {
	float thick = texture(uShapes, vec2((vShape + 0.5 + vSpot.x * 0.5) / ${many.toFixed(1)}, 0.5 + vSpot.y * 0.5)).r;
	float wet = 1.0 - smoothstep(5.0, ${DRIES.over.toFixed(1)}, uNow - vSpot.z);
	gl_FragColor = vec4(thick, wet * step(0.2, thick), 0.0, 1.0);
}`,
			}),
		);
		wipe.renderOrder = 0;
		splashes.renderOrder = 1;
		wipe.frustumCulled = splashes.frustumCulled = false;
		this.scene.add(wipe, splashes);
	}

	/** Puts `all` that lie near `about` into the map. Returns how many do. */
	lay(all: Iterable<Splash>, about: { x: number; z: number }): number {
		const [p, s] = ['position', 'aSpot'].map((name) => this.geometry.getAttribute(name) as BufferAttribute);
		let n = 0;
		this.fell = -Infinity;
		for (const { at, u, v, size, shape, born } of all) {
			if (n >= this.most || Math.max(Math.abs(at.x - about.x), Math.abs(at.z - about.z)) > SPLASH.span / 2 + 1) continue;
			[[-1, -1], [1, -1], [1, 1], [-1, 1]].forEach(([a, b], k) => {
				p.setXYZ(n * 4 + k, at.x + (u.x * a + v.x * b) * size, at.z + (u.z * a + v.z * b) * size, shape);
				s.setXYZ(n * 4 + k, a, b, born);
			});
			this.fell = Math.max(this.fell, born);
			n++;
		}
		p.needsUpdate = s.needsUpdate = true;
		this.geometry.setDrawRange(0, n * 6);
		return n;
	}

	/** Draws the map again if anything in it has changed, or the player has gone on from its middle. */
	draw(renderer: WebGLRenderer, now: number, about: { x: number; z: number }, all: () => Iterable<Splash>): void {
		const moved = Math.hypot(about.x - middle.x, about.z - middle.y) > MOVES;
		const dries = this.drawn - this.fell < DRIES.over + DRIES.every && now - this.drawn > DRIES.every;
		if (!this.stale && !moved && !dries) return;
		this.stale = false;
		this.drawn = this.now.value = now;
		if (moved) middle.set(about.x, about.z);
		this.lay(all(), { x: middle.x, z: middle.y });
		const was = renderer.getRenderTarget();
		renderer.setRenderTarget(map);
		renderer.render(this.scene, this.eye);
		renderer.setRenderTarget(was);
	}
}
