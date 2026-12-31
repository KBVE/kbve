import { BufferGeometry, Float32BufferAttribute, Mesh, NearestFilter, OrthographicCamera, Scene, ShaderMaterial, Vector2, WebGLRenderTarget, type DepthTexture, type Object3D, type PerspectiveCamera, type WebGLRenderer } from 'three';

/** The layer of what has a line round it. */
const LINED = 2;
/** How long the line takes to come up, in seconds. */
const COMES = 0.12;

/** Where the thing is seen: what stands before it hides its part of it. */
const shape = new ShaderMaterial({
	uniforms: { uDepth: { value: null as DepthTexture | null } },
	vertexShader: /* glsl */ `
#include <common>
#include <skinning_pars_vertex>
void main() {
	#include <skinbase_vertex>
	#include <begin_vertex>
	#include <skinning_vertex>
	gl_Position = projectionMatrix * modelViewMatrix * vec4(transformed, 1.0);
}`,
	fragmentShader: /* glsl */ `
uniform highp sampler2D uDepth;
void main() {
	// About 4 cm at arm's length: relief lies a little off its surface.
	if (gl_FragCoord.z > texelFetch(uDepth, ivec2(gl_FragCoord.xy), 0).r + 0.0005) discard;
	gl_FragColor = vec4(1.0);
}`,
});

/** A line round what the player is about to strike or take, one pixel of the picture wide, and some of its colour over the thing itself. */
export class Outline {
	private readonly mask = new WebGLRenderTarget(1, 1, { magFilter: NearestFilter, minFilter: NearestFilter });
	private readonly sheet = new Scene();
	private readonly flat = new OrthographicCamera();
	private readonly line: ShaderMaterial;
	private of: Object3D[] = [];
	private much = 0;

	constructor(
		private readonly renderer: WebGLRenderer,
		private readonly world: Scene,
		private readonly camera: PerspectiveCamera,
	) {
		this.line = new ShaderMaterial({
			transparent: true,
			depthTest: false,
			depthWrite: false,
			uniforms: { uMask: { value: this.mask.texture }, uMuch: { value: 0 } },
			vertexShader: 'void main() { gl_Position = vec4(position.xy, 0.0, 1.0); }',
			fragmentShader: /* glsl */ `
uniform sampler2D uMask;
uniform float uMuch;
const vec3 LINE = vec3(0.93, 0.8, 0.5);
float at(ivec2 off) {
	return texelFetch(uMask, clamp(ivec2(gl_FragCoord.xy) + off, ivec2(0), textureSize(uMask, 0) - 1), 0).r;
}
/** Whether the thing is near on both sides: a crack in it, and not its edge. */
bool crack(ivec2 way) {
	float a = 0.0, b = 0.0;
	for (int i = 1; i <= 4; i++) {
		a = max(a, at(way * i));
		b = max(b, at(-way * i));
	}
	return a * b > 0.5;
}
void main() {
	if (at(ivec2(0)) > 0.5) {
		gl_FragColor = vec4(LINE, 0.16 * uMuch);
		return;
	}
	if (at(ivec2(1, 0)) + at(ivec2(-1, 0)) + at(ivec2(0, 1)) + at(ivec2(0, -1)) < 0.5) discard;
	if (crack(ivec2(1, 0)) || crack(ivec2(0, 1)) || crack(ivec2(1, 1)) || crack(ivec2(1, -1))) discard;
	gl_FragColor = vec4(LINE, 0.75 * uMuch);
}`,
		});
		const whole = new Mesh(new BufferGeometry().setAttribute('position', new Float32BufferAttribute([-1, -1, 0, 3, -1, 0, -1, 3, 0], 3)), this.line);
		whole.frustumCulled = false;
		this.sheet.add(whole);
	}

	/** Puts the line round `of`, or round nothing. */
	show(of: Object3D[], dt: number): void {
		const same = of.length === this.of.length && of.every((o, i) => o === this.of[i]);
		if (!same) {
			for (const o of this.of) o.layers.disable(LINED);
			for (const o of of) o.layers.enable(LINED);
			[this.of, this.much] = [of, 0];
		}
		this.much = Math.min(1, this.much + dt / COMES);
	}

	/** Draws it over the picture. `depth` is how far off the room is. */
	render(depth: DepthTexture | null): void {
		if (!this.of.length) return;
		const { camera, line, mask, renderer, world } = this;
		const { width, height } = renderer.getDrawingBufferSize(new Vector2());
		mask.setSize(width, height);
		shape.uniforms.uDepth.value = depth;
		line.uniforms.uMuch.value = this.much;
		const layers = camera.layers.mask;
		camera.layers.set(LINED);
		[world.overrideMaterial, world.matrixWorldAutoUpdate] = [shape, false];
		renderer.setRenderTarget(mask);
		renderer.setClearColor(0, 0);
		renderer.clear();
		renderer.render(world, camera);
		[world.overrideMaterial, world.matrixWorldAutoUpdate] = [null, true];
		camera.layers.mask = layers;
		renderer.setRenderTarget(null);
		renderer.render(this.sheet, this.flat);
	}
}
