import { BufferAttribute, BufferGeometry, DataTexture, Mesh, PlaneGeometry, ShaderMaterial, Vector3 } from 'three';
import { noise } from './fire';
import { scene as shared, surface } from './psx';
import { over } from './sorcery';

/** Crystals that can stand at once. Past it the oldest go. */
const MOST = 150;
const SIDES = 4;
/** Each side is a shaft of two triangles and one of the point. */
const CORNERS = SIDES * 9;
/** How long one takes to shoot up, and to sink away, in seconds. */
const GROWS = 0.13;
const SINKS = 0.7;

interface Crystal {
	root: Vector3;
	/** In seconds: until it comes, since it did, and how long it stands. */
	waits: number;
	t: number;
	stands: number;
}

/** How much of a crystal is out of the ground after `t` seconds, of `stands` that it has: a little past whole as it shoots up. */
export function out(t: number, stands: number): number {
	if (t <= 0 || t >= stands) return 0;
	const up = Math.min(1, t / GROWS);
	return Math.min(up * (1 + 0.6 * (1 - up)), (stands - t) / SINKS);
}

/** Clear and blue at the foot, white and flawed at the tip. */
export function picture(): DataTexture {
	const [w, h] = [16, 32];
	const of = new Uint8Array(w * h * 4);
	for (let y = 0; y < h; y++)
		for (let x = 0; x < w; x++) {
			const flaw = Math.sin(x * 2.7 + y * 0.55) * Math.sin(x * 1.3 - y * 0.9) > 0.55 ? 34 : 0;
			const up = y / (h - 1);
			of.set([70 + 135 * up + flaw, 118 + 112 * up + flaw, 158 + 90 * up + flaw, 255].map((v) => Math.min(255, v)), (y * w + x) * 4);
		}
	return new DataTexture(of, w, h);
}

/** Ice that shoots up out of the ground and sinks away again, in one draw. */
export class Crystals {
	readonly mesh: Mesh<BufferGeometry, ShaderMaterial>;
	private readonly all: Crystal[];
	/** Where each corner is from its root when it is whole. */
	private readonly whole: Float32Array;
	private next = 0;

	constructor(private readonly most = MOST) {
		this.all = Array.from({ length: most }, () => ({ root: new Vector3(), waits: 0, t: 0, stands: 0 }));
		this.whole = new Float32Array(most * CORNERS * 3);
		const g = new BufferGeometry();
		for (const [name, n] of [['position', 3], ['normal', 3], ['uv', 2]] as const) g.setAttribute(name, new BufferAttribute(new Float32Array(most * CORNERS * n), n));
		this.mesh = new Mesh(g, surface({ map: picture(), glow: 0.12, shine: 0.9 }));
		this.mesh.frustumCulled = false;
		this.mesh.visible = false;
	}

	/** Has one come up at `root` in `waits` seconds, `high` metres along `up` and `wide` across. */
	grow(root: Vector3, up: Vector3, high: number, wide: number, waits: number, stands: number): void {
		const n = this.next++ % this.most;
		const c = this.all[n];
		c.root.copy(root);
		Object.assign(c, { waits, t: 0, stands });
		const axis = up.clone().normalize();
		const side = new Vector3(axis.y, -axis.x, 0.01).cross(axis).normalize();
		const ahead = axis.clone().cross(side);
		const spun = Math.random() * Math.PI;
		const shoulder = 0.55 + 0.2 * Math.random();
		const at = (i: number, r: number, y: number) => {
			const a = spun - (i / SIDES) * Math.PI * 2;
			return side.clone().multiplyScalar(Math.cos(a) * r * wide).addScaledVector(ahead, Math.sin(a) * r * wide).addScaledVector(axis, y * high);
		};
		const tip = axis.clone().multiplyScalar(high).addScaledVector(side, wide * 0.3 * (Math.random() - 0.5));
		const [normal, uv] = ['normal', 'uv'].map((k) => this.mesh.geometry.getAttribute(k) as BufferAttribute);
		let k = n * CORNERS;
		for (let i = 0; i < SIDES; i++) {
			const [a, b, c_, d] = [at(i, 0.75, -0.08), at(i + 1, 0.75, -0.08), at(i, 1, shoulder), at(i + 1, 1, shoulder)];
			for (const face of [[a, c_, b], [b, c_, d], [c_, tip, d]]) {
				const out_ = face[1].clone().sub(face[0]).cross(face[2].clone().sub(face[0])).normalize();
				for (const p of face) {
					p.toArray(this.whole, k * 3);
					normal.setXYZ(k, out_.x, out_.y, out_.z);
					uv.setXY(k++, (i + (p === b || p === d ? 0.9 : 0.1)) / SIDES, Math.max(0.02, Math.min(0.98, p.dot(axis) / high)));
				}
			}
		}
		normal.needsUpdate = uv.needsUpdate = true;
	}

	update(dt: number): void {
		const live = this.all.some((c) => c.stands > 0);
		if (!live && !this.mesh.visible) return;
		this.mesh.visible = live;
		const p = this.mesh.geometry.getAttribute('position') as BufferAttribute;
		this.all.forEach((c, n) => {
			if (c.stands > 0) {
				if (c.waits > 0) c.waits -= dt;
				else c.t += dt;
				if (c.t >= c.stands) c.stands = 0;
			}
			const much = out(c.t, c.stands);
			for (let k = n * CORNERS; k < (n + 1) * CORNERS; k++) p.setXYZ(k, c.root.x + this.whole[k * 3] * much, c.root.y + this.whole[k * 3 + 1] * much, c.root.z + this.whole[k * 3 + 2] * much);
		});
		p.needsUpdate = true;
	}
}

/** The cold that runs out over the ground from who cast it, `reach` metres each way. */
export class Chill {
	readonly mesh: Mesh<PlaneGeometry, ShaderMaterial>;

	constructor(reach: number) {
		this.mesh = new Mesh(
			new PlaneGeometry(reach * 2.4, reach * 2.4).rotateX(-Math.PI / 2),
			new ShaderMaterial({
				...over,
				uniforms: { uNoise: { value: noise() }, uNow: shared.uNow, uDone: { value: 0 } },
				vertexShader: /* glsl */ `
varying vec2 vAt;
void main() {
	vAt = (uv - 0.5) * 2.4;
	gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
}`,
				fragmentShader: /* glsl */ `
precision highp sampler3D;
uniform sampler3D uNoise;
uniform float uNow;
uniform float uDone;
varying vec2 vAt;
void main() {
	float r = length(vAt);
	float front = 1.0 - pow(1.0 - uDone, 2.5);
	float torn = texture(uNoise, vec3(vAt * 0.9, uNow * 0.1)).r * 0.6 + texture(uNoise, vec3(vAt * 2.6, 0.4)).r * 0.4 - 0.5;
	float edge = r + torn * 0.35;
	float light = smoothstep(front - 0.4, front, edge) * smoothstep(front + 0.05, front, edge);
	// Needles of rime, left where it has been.
	float needles = smoothstep(0.62, 0.78, texture(uNoise, vec3(normalize(vAt + 1e-4) * 2.2, r * 0.35)).r);
	light += needles * 0.35 * step(edge, front) * smoothstep(1.0, 0.5, r);
	light *= (1.0 - uDone) * smoothstep(1.15, 0.95, r);
	gl_FragColor = vec4(mix(vec3(0.22, 0.5, 0.75), vec3(0.8, 0.95, 1.0), light) * light, 0.0);
}`,
			}),
		);
		this.mesh.frustumCulled = false;
		this.mesh.visible = false;
	}

	/** `done` is how long ago it was let go, 0 to 1. */
	at(done: number): void {
		this.mesh.visible = done > 0 && done < 1;
		this.mesh.material.uniforms.uDone.value = done;
	}
}
