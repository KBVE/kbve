import { CustomBlending, DoubleSide, Mesh, OneFactor, OneMinusSrcAlphaFactor, Plane, PlaneGeometry, Quaternion, ShaderMaterial, Vector3, Vector4, ZeroFactor, type PerspectiveCamera } from 'three';
import type { Spot } from './dungeon';
import { noise } from './fire';
import { TORCH, scene as shared } from './psx';
import type { Footing } from './walker';

/** Half of how wide and how high it is, how high its middle is, in metres, and how long it takes to open, in seconds. */
const SIZE = [0.78, 1.12] as const;
const MIDDLE = 1.22;
const OPENS = 1.1;
/** How far from its middle the player may go through, how near they can come before they do, or the picture would be cut open, and how far beyond they come out, in metres: no nearer than that, or who turns round there would see it cut open. */
const WIDE = 0.62;
const TAKES = 0.1;
const OUT = 0.1;
/** How far from the player it may open, and the room it needs about it, in metres: the best first. */
const FAR = [2, 2.4, 1.6, 2.8];
const ROOM = [0.75, 0.5];
const EYE = 1.4;

const UP = new Vector3(0, 1, 0);

/** The colour of the light that comes from the soul realm. */
const SOULS = new Vector3(0.75, 1.35, 1.4);

const look = (home: boolean) =>
	new ShaderMaterial({
		defines: home ? { HOME: 1 } : {},
		side: DoubleSide,
		transparent: true,
		depthWrite: false,
		blending: CustomBlending,
		blendSrc: OneFactor,
		blendDst: OneMinusSrcAlphaFactor,
		// What alpha it leaves tells `Shade` where not to darken.
		blendSrcAlpha: ZeroFactor,
		blendDstAlpha: OneMinusSrcAlphaFactor,
		uniforms: { uNoise: { value: noise() }, uNow: shared.uNow, uBeyond: shared.uBeyond, uOpen: { value: 0 } },
		vertexShader: /* glsl */ `
varying vec2 vAt;
void main() {
	vAt = position.xy / vec2(${SIZE[0]}, ${SIZE[1]});
	vec4 world = modelMatrix * vec4(position, 1.0);
	gl_Position = projectionMatrix * viewMatrix * world;
}`,
		fragmentShader: /* glsl */ `
precision highp sampler3D;
uniform sampler3D uNoise;
uniform float uNow;
uniform float uOpen;
uniform sampler2D uBeyond;
varying vec2 vAt;
#ifdef HOME
const vec3 RIM = vec3(1.0, 0.5, 0.14);
#else
const vec3 RIM = vec3(0.36, 0.95, 0.9);
#endif
void main() {
	float r = length(vAt) / max(uOpen, 0.001);
	float turn = atan(vAt.y, vAt.x);
	// Further out it is further behind, so it winds.
	float wound = turn * 0.95493 + uNow * 0.5 - r * 1.6;
	vec3 on = vec3(cos(wound * 1.0472), sin(wound * 1.0472), 0.0) * 0.24;
	float lick = texture(uNoise, on + vec3(0.0, 0.0, uNow * 0.05 - r * 0.22)).r;
	float fine = texture(uNoise, on * 3.0 + vec3(0.0, 0.0, r * 0.6 - uNow * 0.16)).g;
	float edge = r + (lick - 0.5) * 0.5 + (fine - 0.5) * 0.22;
	float within = smoothstep(0.97, 0.86, edge);
	float band = exp(-pow((edge - 0.95) * 9.0, 2.0));
	float halo = pow(max(0.0, 1.0 - max(0.0, r - 0.8) / 0.62), 3.0) * 0.4;
	// Arms that are drawn in from the rim.
	float arms = smoothstep(0.52, 0.75, fine) * smoothstep(0.35, 0.95, r) * within * 0.5;
	// It wavers by the rim.
	vec2 shift = vec2(lick - 0.5, fine - 0.5) * 0.1 * smoothstep(0.55, 1.0, r);
	vec3 color = texture(uBeyond, gl_FragCoord.xy / vec2(textureSize(uBeyond, 0)) + shift).rgb * within;
	color += RIM * (halo * (1.0 - within) + band * 0.75 + arms) + vec3(0.4) * pow(band, 3.0) * smoothstep(0.45, 0.65, fine);
	gl_FragColor = vec4(color * uOpen, max(within, band * 0.8) * smoothstep(0.0, 0.2, uOpen));
}`,
	});

/** Where one can open by the player, as near to `by` as there is room. */
export function beside(feet: Spot, by: Spot, { collide, struck }: Footing): Spot | null {
	const eye = new Vector3(feet.x, EYE, feet.z);
	for (const room of ROOM) {
		let [best, least]: [Spot | null, number] = [null, Infinity];
		FAR.forEach((far, i) => {
			for (let k = 0; k < 16; k++) {
				const at = { x: feet.x + Math.cos((k * Math.PI) / 8) * far, z: feet.z + Math.sin((k * Math.PI) / 8) * far };
				const off = Math.hypot(at.x - by.x, at.z - by.z) + i * 0.3;
				if (off >= least || struck(eye, new Vector3(at.x, EYE, at.z))) continue;
				const pushed = { ...at };
				collide(pushed, room, 0);
				if (Math.hypot(pushed.x - at.x, pushed.z - at.z) < 1e-4) [best, least] = [at, off];
			}
		});
		if (best) return best;
	}
	return null;
}

/** A way between the dungeon and the soul realm. One that leads `home` is seen from the realm. */
export class Portal {
	readonly mesh: Mesh<PlaneGeometry, ShaderMaterial>;
	/** Whether it should be open, and how far it is, 0 to 1. */
	wanted = false;
	open = 0;
	/** How it lights what is about it. */
	readonly glow: { at: Vector3; lit: number; tint: Vector3 };

	constructor(home = false, mesh = new Mesh(new PlaneGeometry(SIZE[0] * 3, SIZE[1] * 2.3), look(home))) {
		this.mesh = mesh;
		this.mesh.position.y = -9;
		// It is drawn until it is first updated, or it would be compiled when it first opens.
		this.mesh.frustumCulled = false;
		this.glow = { at: new Vector3(), lit: 0, tint: home ? TORCH : SOULS };
	}

	/** Opens it at a spot, with its front to another. */
	call(at: Spot, to: Spot): void {
		this.mesh.position.set(at.x, MIDDLE, at.z);
		this.mesh.rotation.y = Math.atan2(to.x - at.x, to.z - at.z);
		this.open = 0;
		this.wanted = true;
	}

	/** The spot `far` metres before it, and the way someone looks who comes out of it. */
	front(far: number): Spot & { yaw: number } {
		const { position, rotation } = this.mesh;
		return { x: position.x + Math.sin(rotation.y) * far, z: position.z + Math.cos(rotation.y) * far, yaw: rotation.y + Math.PI };
	}

	far(from: Spot): number {
		return Math.hypot(from.x - this.mesh.position.x, from.z - this.mesh.position.z);
	}

	/** Whether someone there, who goes `by` so far in the next frame, steps into it. Who stands still or goes away from it does not. */
	takes(from: Spot, by: Spot): boolean {
		if (!this.wanted || this.open <= 0.85) return false;
		const { position, rotation } = this.mesh;
		const [sin, cos] = [Math.sin(rotation.y), Math.cos(rotation.y)];
		const [x, z] = [from.x - position.x, from.z - position.z];
		const off = x * sin + z * cos;
		const nearer = -Math.sign(off) * (by.x * sin + by.z * cos);
		return nearer > 0 && Math.abs(off) - nearer < TAKES && Math.abs((x + by.x) * cos - (z + by.z) * sin) < WIDE;
	}

	/** Where something by this is as seen through `to`, and how far round that is turned, in radians. Whichever side it is on, it looks out of the front of the other. */
	map(at: Vector3, to: Portal): { at: Vector3; turn: number } {
		const { position, rotation } = this.mesh;
		const own = at.clone().sub(position);
		const behind = own.x * Math.sin(rotation.y) + own.z * Math.cos(rotation.y) < 0;
		const turn = to.mesh.rotation.y - rotation.y + (behind ? 0 : Math.PI);
		return { at: own.applyAxisAngle(UP, turn).add(to.mesh.position), turn };
	}

	/** Where someone comes out who steps in at `at`. */
	exit(at: Vector3, to: Portal): { at: Vector3; turn: number } {
		const out = this.map(at, to);
		const { position, rotation } = to.mesh;
		const way = new Vector3(Math.sin(rotation.y), 0, Math.cos(rotation.y));
		out.at.addScaledVector(way, OUT - out.at.clone().sub(position).dot(way));
		return out;
	}

	/** Has `there` see out of the front of `to` what `eye` sees through this, and nothing that is behind it. How far it sees is its own. */
	look(eye: PerspectiveCamera, to: Portal, there: PerspectiveCamera): void {
		const { at, turn } = this.map(eye.position, to);
		there.position.copy(at);
		there.quaternion.copy(eye.quaternion).premultiply(new Quaternion().setFromAxisAngle(UP, turn));
		there.updateMatrixWorld();
		[there.fov, there.aspect, there.near] = [eye.fov, eye.aspect, eye.near];
		there.updateProjectionMatrix();
		const { position, rotation } = to.mesh;
		const way = new Vector3(Math.sin(rotation.y), 0, Math.cos(rotation.y));
		// Closer than that its own near plane will do.
		if (position.clone().sub(at).dot(way) > eye.near) {
			const { normal, constant } = new Plane().setFromNormalAndCoplanarPoint(way, position).applyMatrix4(there.matrixWorldInverse);
			const { elements: e } = there.projectionMatrix;
			const cut = new Vector4(normal.x, normal.y, normal.z, constant);
			// Lengyel, "Oblique View Frustum Depth Projection and Clipping".
			const corner = new Vector4((Math.sign(cut.x) + e[8]) / e[0], (Math.sign(cut.y) + e[9]) / e[5], -1, (1 + e[10]) / e[14]);
			cut.multiplyScalar(2 / cut.dot(corner));
			[e[2], e[6], e[10], e[14]] = [cut.x, cut.y, cut.z + 1, cut.w];
		}
		there.projectionMatrixInverse.copy(there.projectionMatrix).invert();
	}

	update(dt: number): void {
		this.open = Math.min(1, Math.max(0, this.open + (this.wanted ? dt : -dt) / OPENS));
		const eased = this.open * this.open * (3 - 2 * this.open);
		this.mesh.material.uniforms.uOpen.value = eased;
		this.mesh.visible = this.open > 0;
		this.glow.at.copy(this.mesh.position);
		this.glow.lit = eased;
	}
}
