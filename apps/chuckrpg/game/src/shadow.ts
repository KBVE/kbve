import { DepthTexture, DoubleSide, LessEqualCompare, LinearFilter, OrthographicCamera, Scene, ShaderMaterial, SkinnedMesh, UnsignedIntType, Vector3, WebGLRenderTarget, type Object3D, type WebGLRenderer } from 'three';
import { CELL } from './dungeon';
import { CASTERS, scene as shared } from './psx';
import { sorts } from './sorts';

/** The layer of what throws a shadow. */
export const CASTS = 1;
const SIZE = 768;

/** Everything round a torch on one map: each way it can look, squeezed into a disc. */
const material = new ShaderMaterial({
	side: DoubleSide,
	uniforms: { uFrom: { value: new Vector3() }, uAhead: { value: new Vector3() }, uReach: { value: 1 } },
	vertexShader: /* glsl */ `
#include <common>
#include <skinning_pars_vertex>
uniform vec3 uFrom;
uniform vec3 uAhead;
uniform float uReach;
void main() {
	#include <skinbase_vertex>
	#include <begin_vertex>
	#include <skinning_vertex>
	vec3 d = (modelMatrix * vec4(transformed, 1.0)).xyz - uFrom;
	float far = length(d);
	vec3 way = (uAhead.y < 0.0 ? vec3(d.x, d.z, -d.y) : vec3(d.x * uAhead.z - d.z * uAhead.x, d.y, dot(d, uAhead))) / far;
	// Past the far plane for what is behind the wall the torch hangs on.
	gl_Position = way.z < -0.3 ? vec4(0.0, 0.0, 2.0, 1.0) : vec4(way.xy / (1.0 + way.z), far / uReach * 2.0 - 1.0, 1.0);
}`,
	fragmentShader: 'void main() { gl_FragColor = vec4(1.0); }',
});

export interface Light {
	torch: { x: number; y: number; z: number; hangs?: boolean; wax?: boolean };
	/** How far off it counts as, by which they are sorted. */
	far: number;
}

/** The way into the room from a torch, which is near an edge of its cell, or down from one that stands free. */
export function ahead(torch: { x: number; z: number; hangs?: boolean; wax?: boolean }, to = new Vector3()): Vector3 {
	if (torch.hangs || torch.wax) return to.set(0, -1, 0);
	const off = (v: number) => (Math.floor(v / CELL) + 0.5) * CELL - v;
	const [x, z] = [off(torch.x), off(torch.z)];
	return Math.abs(x) > Math.abs(z) ? to.set(Math.sign(x), 0, 0) : to.set(0, 0, Math.sign(z) || 1);
}

/** Makes everything in `of` throw a shadow. */
export function casts<T extends Object3D>(of: T): T {
	of.traverse((o) => o.layers.enable(CASTS));
	return of;
}

/** Makes something throw a shadow and not be drawn itself. */
export function unseen<T extends Object3D>(one: T): T {
	one.layers.set(CASTS);
	return one;
}

/** An unseen `outline` that throws the shadow of a body, posed by the same bones. */
export function ghost(outline: SkinnedMesh, posed: Object3D): SkinnedMesh {
	const skin = posed.getObjectByProperty('isSkinnedMesh', true) as SkinnedMesh;
	const mesh = sorts(new SkinnedMesh(outline.geometry, outline.material));
	mesh.bindMode = 'detached';
	mesh.bind(skin.skeleton, skin.bindMatrix);
	mesh.frustumCulled = false;
	return unseen(mesh);
}

/** The shadows thrown by the torches nearest the player. */
export class Shadows {
	private readonly eye = new OrthographicCamera();
	private readonly maps: WebGLRenderTarget[];

	constructor(private readonly renderer: WebGLRenderer) {
		this.eye.layers.set(CASTS);
		this.maps = Array.from({ length: CASTERS }, (_, i) => {
			const depthTexture = new DepthTexture(SIZE, SIZE, UnsignedIntType);
			depthTexture.compareFunction = LessEqualCompare;
			depthTexture.magFilter = depthTexture.minFilter = LinearFilter;
			shared[`uShade${i as 0 | 1}`].value = depthTexture;
			const map = new WebGLRenderTarget(SIZE, SIZE, { depthTexture });
			// Surfaces read it even while no torch has drawn on it.
			renderer.initRenderTarget(map);
			return map;
		});
	}

	/** `lit` is the torches as `uLamps` has them, nearest first. */
	draw(world: Scene, lit: Light[]): void {
		const next = lit[CASTERS]?.far ?? Infinity;
		world.overrideMaterial = material;
		this.maps.forEach((map, i) => {
			const l = lit[i];
			// Gone by the time another torch takes its place, so that none is seen to switch.
			const strength = l ? Math.min(1, Math.max(0, next - l.far)) : 0;
			const way = shared.uShadeWays.value[i];
			if (!strength) return void way.set(0, 0, 1, 0);
			const { uFrom, uAhead, uReach } = material.uniforms;
			uReach.value = shared.uLamps.value[i].w;
			uFrom.value.copy(l.torch);
			ahead(l.torch, uAhead.value);
			way.set(uAhead.value.x, uAhead.value.y, uAhead.value.z, strength);
			const reach = uReach.value;
			this.eye.position.copy(uFrom.value);
			[this.eye.left, this.eye.right, this.eye.top, this.eye.bottom, this.eye.near, this.eye.far] = [-reach, reach, reach, -reach, -reach, reach];
			this.eye.updateProjectionMatrix();
			material.uniformsNeedUpdate = true;
			this.renderer.setRenderTarget(map);
			this.renderer.clear();
			this.renderer.render(world, this.eye);
		});
		world.overrideMaterial = null;
		this.renderer.setRenderTarget(null);
	}
}
