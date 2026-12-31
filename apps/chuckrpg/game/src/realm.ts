import { AdditiveBlending, AnimationMixer, BackSide, BufferGeometry, CircleGeometry, CustomBlending, Float32BufferAttribute, Fog, Group, Matrix4, Mesh, OneFactor, OneMinusSrcAlphaFactor, Points, Quaternion, Scene, ShaderMaterial, SkinnedMesh, SphereGeometry, Vector3, ZeroFactor, type Material, type Object3D, type Texture } from 'three';
import { Coat } from './blood';
import { part, type Figures } from './figures';
import { noise } from './fire';
import { GIRTH } from './foe';
import { heavens } from './heavens';
import { lathe } from './lathe';
import { chance } from './masonry';
import { Portal } from './portal';
import { scene as shared, surface } from './psx';
import { Builder, Tile } from './room';
import { casts } from './shadow';
import { stranger } from './looks';
import { MIDDLE, sorts } from './sorts';
import type { Footing } from './walker';

/** Where the keeper stands, where the way in and out is, and how far from between them anyone can go, in metres. */
export const KEEPER = { x: 0, z: -1 };
export const DOOR = { x: 0, z: 9.5 };
const EDGE = { x: 0, z: 4, r: 10.5 };
/** The fog there, and what light falls where none else does. */
export const FOG = { colour: [0.2, 0.28, 0.31], range: [11, 27], ambient: [0.42, 0.52, 0.6] } as const;
/** The light over the keeper: where it is, how far it reaches, and its colour. */
export const LAMP = { x: 0.7, y: 5.2, z: 1.7, reach: 11, colour: [1.5, 1.75, 1.8] } as const;
/** What stands of the pillars: where, and how high. */
const PILLARS = [[-3.1, 6.6, 1.1], [3.2, 6.2, 2.9], [-3.4, 2.6, 3.3], [3.3, 2.2, 0.7], [-2.6, -3.2, 4.4], [2.6, -3.2, 4.4], [-6.8, -0.5, 2.2], [7, 4.6, 1.7]];
const THICK = 0.36;
/** How far the floor the keeper stands on goes, in metres. */
const DAIS = 2.4;
const UP = new Vector3(0, 1, 0);
/** How far round the keeper looks after someone, in radians. */
const TURNS = 1.1;
/** How long a soul takes to leave, in seconds. */
const LEAVES = 2.4;
const WISPS = 46;

/** The ground of the realm: shallow water within an edge, pillars, and the keeper. */
export const footing: Footing = {
	collide(at, r) {
		for (const [x, z, near] of [[KEEPER.x, KEEPER.z, GIRTH], ...PILLARS.map(([x, z]) => [x, z, THICK])]) {
			const [dx, dz] = [at.x - x, at.z - z];
			const far = Math.hypot(dx, dz);
			if (far >= near + r) continue;
			const [ux, uz] = far > 1e-6 ? [dx / far, dz / far] : [0, 1];
			[at.x, at.z] = [x + ux * (near + r), z + uz * (near + r)];
		}
		const [dx, dz] = [at.x - EDGE.x, at.z - EDGE.z];
		const far = Math.hypot(dx, dz);
		if (far > EDGE.r - r) [at.x, at.z] = [EDGE.x + (dx / far) * (EDGE.r - r), EDGE.z + (dz / far) * (EDGE.r - r)];
	},
	ground: () => 0,
	struck: () => null,
};

const through = { transparent: true, depthWrite: false, blending: CustomBlending, blendSrc: OneFactor, blendDst: OneMinusSrcAlphaFactor, blendSrcAlpha: ZeroFactor, blendDstAlpha: OneMinusSrcAlphaFactor } as const;
const PLACED = /* glsl */ `
varying vec3 vWorld;
void main() {
	vec4 world = modelMatrix * vec4(position, 1.0);
	vWorld = world.xyz;
	gl_Position = projectionMatrix * viewMatrix * world;
}`;

/** The steps from the way in to the keeper, the floor they stand on, and what is left of a hall about them. */
function ruin(): BufferGeometry {
	const b = new Builder();
	for (let z = 8.2; z > 2; z -= 1.15) {
		const on = (salt: number) => chance(z * 20, 0, salt);
		b.box((on(1) - 0.5) * 0.5, -0.2, z, 1.3 + on(2) * 0.7, 0.2, 0.85 + on(3) * 0.2, Tile.rock);
	}
	lathe(b, { outline: [[DAIS, -0.2], [DAIS, 0]], round: 10, tile: Tile.rock });
	const rim = Array.from({ length: 10 }, (_, k) => new Vector3(Math.cos((k * Math.PI) / 5) * DAIS, 0, Math.sin((k * Math.PI) / 5) * DAIS));
	rim.forEach((p, k) => b.face([new Vector3(), p, rim[(k + 1) % 10]], UP, new Vector3(-DAIS, 0, -DAIS), new Vector3(DAIS * 2, 0, 0), new Vector3(0, 0, DAIS * 2), Tile.stone));
	PILLARS.forEach(([x, z, high], i) => {
		b.box(x, -0.2, z, 0.86, 0.34, 0.86, Tile.rock);
		// The top is broken off in lumps.
		b.box(x, 0.14, z, 0.6, high - 0.14, 0.6, Tile.rock);
		if (high < 4) for (const k of [0, 1]) b.box(x + (chance(i, k, 4) - 0.5) * 0.3, high, z + (chance(i, k, 5) - 0.5) * 0.3, 0.28, 0.1 + chance(i, k, 6) * 0.22, 0.28, Tile.rock);
		else b.box(x, high, z, 0.8, 0.22, 0.8, Tile.rock);
	});
	// The beam over the keeper, broken in the middle.
	for (const side of [-1, 1]) b.box(side * 1.95, 4.62, -3.2, 1.9, 0.42, 0.5, Tile.rock);
	// Where it fell.
	b.box(0.9, -0.14, -4.3, 0.7, 0.42, 0.5, Tile.rock).box(-1.2, -0.2, -4.9, 0.5, 0.36, 0.6, Tile.rock);
	return b.build();
}

function dome(): Mesh {
	const material = new ShaderMaterial({
		side: BackSide,
		depthWrite: false,
		uniforms: { uNoise: { value: noise() }, uNow: shared.uNow },
		vertexShader: PLACED,
		// What has no alpha is not darkened by `Shade`.
		fragmentShader: /* glsl */ `
precision highp sampler3D;
uniform sampler3D uNoise;
uniform float uNow;
varying vec3 vWorld;
${heavens}
void main() { gl_FragColor = vec4(heavens(normalize(vWorld - cameraPosition)), 0.0); }`,
	});
	const mesh = new Mesh(new SphereGeometry(34, 24, 8, 0, Math.PI * 2, 0, Math.PI / 2 + 0.06), material);
	mesh.renderOrder = -1;
	mesh.frustumCulled = false;
	return mesh;
}

/** Still water that the sky lies in. What stands over it is drawn once more below, and shows through. */
function water(): Mesh<CircleGeometry, ShaderMaterial> {
	const material = new ShaderMaterial({
		...through,
		uniforms: { uNoise: { value: noise() }, uNow: shared.uNow, uFeet: { value: new Vector3() } },
		vertexShader: PLACED,
		fragmentShader: /* glsl */ `
precision highp sampler3D;
uniform sampler3D uNoise;
uniform float uNow;
uniform vec3 uFeet;
varying vec3 vWorld;
${heavens}
void main() {
	vec3 way = vWorld - cameraPosition;
	float far = length(way);
	way /= far;
	vec2 slope = (texture(uNoise, vec3(vWorld.xz * 0.21, uNow * 0.03)).rg - 0.5) + (texture(uNoise, vec3(vWorld.xz * 0.06 + 0.4, uNow * 0.02)).ba - 0.5);
	// Rings go out from whoever walks in it.
	vec2 from = vWorld.xz - uFeet.xy;
	float off = length(from) + 1e-4;
	float ring = sin(off * 13.0 - uNow * 9.0) * exp(-off * 1.5) * uFeet.z;
	slope = slope * 0.12 / (1.0 + far * 0.1) + from / off * ring * 0.16;
	vec3 n = normalize(vec3(slope.x, 1.0, slope.y));
	vec3 back = reflect(way, n);
	float flat_ = pow(1.0 - clamp(-way.y, 0.0, 1.0), 3.0);
	vec3 color = mix(vec3(0.015, 0.03, 0.045), heavens(back), 0.3 + 0.7 * flat_);
	color += vec3(0.5, 0.7, 0.7) * max(0.0, ring) * 0.25;
	float edge = smoothstep(9.0, 30.0, far);
	float alpha = mix(0.5, 1.0, max(edge, flat_));
	gl_FragColor = vec4(mix(color * alpha, heavens(way), edge), alpha);
}`,
	});
	const mesh = new Mesh(new CircleGeometry(34, 48).rotateX(-Math.PI / 2), material);
	mesh.position.y = -0.03;
	mesh.frustumCulled = false;
	return mesh;
}

/** Small lights that drift up. */
function wisps(): Points {
	const at = Array.from({ length: WISPS }, (_, i) => [(chance(i, 1, 7) - 0.5) * 19, chance(i, 2, 7) * 4, 4 + (chance(i, 3, 7) - 0.5) * 19]).flat();
	const made = new Points(
		new BufferGeometry().setAttribute('position', new Float32BufferAttribute(at, 3)),
		new ShaderMaterial({
			transparent: true,
			depthWrite: false,
			blending: AdditiveBlending,
			uniforms: { uNow: shared.uNow },
			vertexShader: /* glsl */ `
uniform float uNow;
varying float vLit;
void main() {
	vec3 p = position;
	float own = fract(p.x * 7.31 + p.z * 3.17);
	p.y = mod(p.y + uNow * (0.08 + own * 0.12), 4.0);
	p.xz += vec2(sin(uNow * 0.4 + own * 40.0), cos(uNow * 0.33 + own * 25.0)) * 0.35;
	vLit = sin(p.y / 4.0 * 3.14159) * (0.7 + 0.3 * sin(uNow * 2.0 + own * 30.0));
	gl_Position = projectionMatrix * viewMatrix * vec4(p, 1.0);
	gl_PointSize = clamp(34.0 / gl_Position.w, 2.0, 14.0);
}`,
			fragmentShader: /* glsl */ `
varying float vLit;
void main() {
	float off = length(gl_PointCoord - 0.5) * 2.0;
	gl_FragColor = vec4(mix(vec3(0.2, 0.65, 0.7), vec3(0.8, 1.0, 0.95), smoothstep(0.4, 0.0, off)) * pow(max(0.0, 1.0 - off), 2.0) * vLit, 0.0);
}`,
		}),
	);
	made.frustumCulled = false;
	return made;
}

/** Someone who is dead: their shape, in pale light, that comes apart as `uGone` goes from 0 to 1. */
const spirit = (skin: Texture) =>
	new ShaderMaterial({
		...through,
		// Only what is nearest of them shows.
		depthWrite: true,
		uniforms: { map: { value: skin }, uNoise: { value: noise() }, uNow: shared.uNow, uGone: { value: 0 } },
		vertexShader: /* glsl */ `
#include <common>
#include <skinning_pars_vertex>
uniform float uGone;
varying vec2 vUv;
varying vec3 vWorld;
varying vec3 vFace;
void main() {
	vUv = uv;
	#include <skinbase_vertex>
	#include <beginnormal_vertex>
	#include <skinnormal_vertex>
	#include <begin_vertex>
	#include <skinning_vertex>
	vec4 world = modelMatrix * vec4(transformed, 1.0);
	world.y += uGone * uGone * 1.2;
	vWorld = world.xyz;
	vFace = normalize(mat3(modelMatrix) * objectNormal);
	gl_Position = projectionMatrix * viewMatrix * world;
}`,
		fragmentShader: /* glsl */ `
precision highp sampler3D;
uniform sampler3D uNoise;
uniform float uNow;
uniform float uGone;
uniform sampler2D map;
varying vec2 vUv;
varying vec3 vWorld;
varying vec3 vFace;
void main() {
	vec4 skin = texture2D(map, vUv);
	if (skin.a < 0.5) discard;
	float edge = pow(1.0 - abs(dot(normalize(vFace), normalize(cameraPosition - vWorld))), 1.6);
	float mist = texture(uNoise, vWorld * vec3(0.5, 0.3, 0.5) - vec3(0.0, uNow * 0.09, 0.0)).r;
	// Their feet are lost in the mist.
	float there = smoothstep(0.05, 0.9, vWorld.y) * smoothstep(uGone * 1.3 - 0.3, uGone * 1.3, mist * 0.999);
	// By their own picture, or they would stand there without the clothes that are drawn on them.
	float own = dot(skin.rgb, vec3(0.3, 0.55, 0.15));
	float lit = 0.55 + 0.45 * dot(normalize(vFace), normalize(vec3(0.3, 0.6, 0.75)));
	vec3 color = vec3(0.5, 0.86, 0.9) * (own * 1.15 * lit + edge * 0.28) * (0.75 + 0.5 * mist);
	if (there < 0.02) discard;
	gl_FragColor = vec4(color * there, 0.78 * there);
}`,
	});

/** Where the dead are kept, by someone who can be talked to. */
export class Realm {
	readonly scene = new Scene();
	readonly door = new Portal(true);
	private readonly sea = water();
	private readonly sky = dome();
	private readonly mixers: AnimationMixer[] = [];
	private readonly souls: { figure: Object3D; look: ShaderMaterial; gone: number; leaves: boolean }[];
	private readonly head: Object3D;
	private readonly neck: Object3D;
	/** How far the keeper's head is turned, in radians to the left. */
	private turned = 0;

	constructor(figures: Figures, stone: Material, count: number) {
		const { scene } = this;
		scene.fog = new Fog(0, ...FOG.range);
		/** All that the water shows again, upside down. */
		const below = new Group();
		below.scale.y = -1;
		const walls = casts(new Mesh(ruin(), stone));
		below.add(new Mesh(walls.geometry, stone));

		const { keeper } = figures;
		keeper.body.material = surface({ map: keeper.skin, smooth: true, cut: true });
		keeper.body.frustumCulled = false;
		keeper.scene.position.set(KEEPER.x, 0, KEEPER.z);
		const idle = new AnimationMixer(keeper.scene);
		idle.clipAction(keeper.idle).play();
		this.mixers.push(idle);
		[this.neck, this.head] = ['neck_01', 'head'].map((name) => keeper.scene.getObjectByName(name)!);
		const again = sorts(new SkinnedMesh(keeper.body.geometry, keeper.body.material), keeper.scene.position.clone().add(MIDDLE));
		// Posed by the same bones where they are, and then turned over.
		again.bindMode = 'detached';
		again.bind(keeper.body.skeleton, new Matrix4());
		again.frustumCulled = false;
		below.add(again);

		this.souls = Array.from({ length: count }, (_, i) => {
			const figure = figures.copy('body', new Coat());
			const look = spirit(figures.ally);
			part(figure, 'body').material = look;
			for (const { mesh } of figures.clothe(part(figure, 'body'), [], new Coat(), stranger(i)).worn) {
				mesh.material = spirit((mesh.material as ShaderMaterial).uniforms.map.value);
				(mesh.material as ShaderMaterial).uniforms.uGone = look.uniforms.uGone;
			}
			const side = i % 2 ? 1 : -1;
			figure.position.set(KEEPER.x + side * 1.75, 0, KEEPER.z - 0.5);
			figure.rotation.y = -side * 0.35;
			const mixer = new AnimationMixer(figure);
			mixer.clipAction(figures.clip('idle')).play();
			mixer.update(i * 1.7);
			this.mixers.push(mixer);
			return { figure, look, gone: 0, leaves: false };
		});
		// Nothing stands below the water but what is above it.
		scene.add(this.sky, walls, casts(keeper.scene), below, this.sea, wisps(), this.door.mesh, ...this.souls.map((s) => s.figure));
		this.sea.renderOrder = 1;
		for (const { figure } of this.souls) figure.traverse((o) => (o.renderOrder = 2));
		this.door.mesh.renderOrder = 3;
	}

	/** Has so many of the dead be there. */
	gather(count: number): void {
		this.souls.forEach((s, i) => Object.assign(s, { gone: i < count ? 0 : 1, leaves: false }));
	}

	/** Lets so many of them go. */
	free(count: number): void {
		for (const s of this.souls.filter((s) => !s.gone && !s.leaves).slice(0, count)) s.leaves = true;
	}

	/** `feet` is whoever walks there, at `pace` from 0 to 1. */
	update(dt: number, eye: Vector3, feet: { x: number; z: number }, pace: number): void {
		for (const m of this.mixers) m.update(dt);
		for (const s of this.souls) {
			if (s.leaves) s.gone = Math.min(1, s.gone + dt / LEAVES);
			s.look.uniforms.uGone.value = s.gone;
			s.figure.visible = s.gone < 1;
		}
		this.door.update(dt);
		this.sky.position.set(eye.x, 0, eye.z);
		const ripple = this.sea.material.uniforms.uFeet.value as Vector3;
		ripple.set(feet.x, feet.z, ripple.z + (pace - ripple.z) * (1 - Math.exp(-dt * 4)));
		this.sea.position.set(eye.x, this.sea.position.y, eye.z);

		const to = Math.atan2(feet.x - KEEPER.x, feet.z - KEEPER.z);
		const want = Math.abs(to) > 2.2 ? 0 : Math.max(-TURNS, Math.min(TURNS, to));
		this.turned += (want - this.turned) * (1 - Math.exp(-dt * 3));
		const [up, way] = [new Quaternion(), new Quaternion()];
		for (const bone of [this.neck, this.head]) {
			bone.parent!.updateWorldMatrix(true, false);
			bone.parent!.getWorldQuaternion(up);
			way.setFromAxisAngle(UP, this.turned / 2);
			bone.quaternion.premultiply(up.clone().invert().multiply(way).multiply(up));
		}
	}
}
