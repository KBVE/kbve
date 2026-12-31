import { BufferAttribute, BufferGeometry, DynamicDrawUsage, Frustum, Group, IcosahedronGeometry, InstancedBufferAttribute, InstancedMesh, Matrix4, Object3D, Quaternion, ShaderMaterial, Sphere, Vector3, type Camera } from 'three';
import { ABOUT, BASE, EDGE, Layer, SPREAD, STILL, finish, masonry, murk, shaded, sky } from './day';
import { dice } from './dungeon';
import { LAMPS } from './psx';
import { HEIGHTS } from './relief';
import { unseen } from './shadow';
import { bled } from './spatter';
import { CROWNS, TOP, type Boulder } from './valley';

/** How many shapes there are, and how many flat faces each was broken along. */
const SHAPES = 5;
const BREAKS = 13;
/** How wide a square of them is, that is drawn or not as a whole, in metres. */
const WIDE = 128;
/** How far off one is drawn, in lengths of its own. */
const SEEN = 160;

/** `up` is how far out of the earth it is at a height, dark with it at 0. */
function finished(geometry: BufferGeometry, up: (y: number) => number): BufferGeometry {
	geometry.computeVertexNormals();
	geometry.computeBoundingSphere();
	geometry.deleteAttribute('uv');
	const at = geometry.getAttribute('position');
	geometry.setAttribute('aUp', new BufferAttribute(Float32Array.from({ length: at.count }, (_, i) => up(at.getY(i))), 1));
	return geometry;
}

/** One boulder, about a metre out from its middle: a ball broken along flat faces, one of which it lies on; `fine` is how finely it is made. */
export function broken(n: number, fine = 3): BufferGeometry {
	const random = dice(700 + n);
	const some = () => random(4096) / 4095;
	const faces = Array.from({ length: BREAKS }, () => {
		const way = new Vector3(some() * 2 - 1, some() * 1.7 - 0.7, some() * 2 - 1).normalize();
		return { way, off: 0.66 + some() * 0.26 };
	});
	const geometry = new IcosahedronGeometry(1, fine);
	const at = geometry.getAttribute('position') as BufferAttribute;
	const v = new Vector3();
	for (let i = 0; i < at.count; i++) {
		v.fromBufferAttribute(at, i).normalize();
		const out = faces.reduce((least, { way, off }) => Math.min(least, off / Math.max(0.05, v.dot(way))), 1.04);
		v.multiplyScalar(out);
		at.setXYZ(i, v.x, v.y, v.z);
	}
	return finished(geometry, (y) => y);
}

/** How many shapes a crag's blocks have, how high each of its beds is, and how far one stands out over the next. */
const BLOCKS = 5;
/** How finely the blocks of the beds beside the road are made, which nobody comes nearer to than a dozen metres. */
const FAR = 3;
const BED = { high: 0.27, out: 0.09 };
/** How much deeper than high it goes, so that no underside is seen where the ground falls away beside it. */
const ROOT = 2.6;
/** One block of a crag, about a metre out from its middle: beds of rock that lean, broken off along few and steep faces. */
export function block(n: number, fine = 6): BufferGeometry {
	const random = dice(900 + n);
	const some = () => random(4096) / 4095;
	const bed = new Vector3((some() - 0.5) * 0.3, 1, 0.45 + some() * 0.25).normalize();
	const faces = Array.from({ length: 6 }, (_, i) => {
		const turn = ((i + some() * 0.6) / 6) * Math.PI * 2;
		return { way: new Vector3(Math.cos(turn), (some() - 0.4) * 0.3, Math.sin(turn)).normalize(), off: 0.74 + some() * 0.2 };
	});
	// Its top is broken off on either side, to an edge that is not in its middle.
	const top = some() * Math.PI * 2;
	for (const [side, steep] of [[0, 0.5 + some() * 0.4], [Math.PI * (0.8 + some() * 0.4), 1.1 + some() * 0.9]]) faces.push({ way: new Vector3(Math.cos(top + side) * steep, 1, Math.sin(top + side) * steep).normalize(), off: 0.62 + some() * 0.16 });
	const geometry = new IcosahedronGeometry(1, fine);
	const at = geometry.getAttribute('position') as BufferAttribute;
	const v = new Vector3();
	for (let i = 0; i < at.count; i++) {
		v.fromBufferAttribute(at, i).normalize();
		v.multiplyScalar(faces.reduce((least, { way, off }) => Math.min(least, off / Math.max(0.05, v.dot(way))), Math.min(1.25, 1.06 / Math.max(0.05, Math.hypot(v.x, v.z)))));
		const own = Math.floor(v.dot(bed) / BED.high + 40);
		const [x, z] = [1 - BED.out * 2 * ((own * 0.618 + n * 0.31) % 1), 1 - BED.out * 2 * ((own * 0.414 + n * 0.17) % 1)];
		at.setXYZ(i, v.x * x, v.y * (v.y < 0 ? ROOT : 1), v.z * z);
	}
	return finished(geometry, (y) => 0.35 + y * 0.5);
}

/** The stone of the mountains, lit as the ground is, whose `uniforms` it shares: of boulders, and of what stands alone, whose `aOwn` has the height of its foot third and whose stone goes on from that of the ground about it. */
export const stone = (ground: ShaderMaterial, alone = false): ShaderMaterial => new ShaderMaterial({ defines: alone ? { ALONE: '' } : {}, uniforms: ground.uniforms, vertexShader: vertex, fragmentShader: fragment });

const UP = new Vector3(0, 1, 0);

const alike = (a: readonly Boulder[], b: readonly Boulder[]) => a.length === b.length && a.every((one, i) => (Object.keys(one) as (keyof Boulder)[]).every((k) => one[k] === b[i][k]));

/** How far the eye goes before they are looked over again, in metres. */
const STEP = 0.25;
/** How far off one may be that throws a shadow into the sun's maps, in metres. */
const THROWS = Math.hypot(ABOUT * Math.SQRT2, 60) + 2;

/** Some boulders of one shape in one square, the largest first, as the graphics card is told of them. */
interface Square {
	shape: number;
	some: readonly Boulder[];
	places: Float32Array;
	own: Float32Array;
	about: Sphere;
	/** How many of them are large enough to be seen from where the eye is. */
	many: number;
}

/** Copies of one shape, those of a few squares at a time. */
class Copies {
	private held: Square[] = [];
	private counts: number[] = [];

	constructor(readonly mesh: InstancedMesh, private readonly owned: boolean) {
		mesh.frustumCulled = false;
		mesh.matrixAutoUpdate = false;
		mesh.count = 0;
		mesh.visible = false;
	}

	/** Has room for as many as there are, and forgets what it held. */
	fits(most: number): void {
		this.held = [];
		this.counts = [];
		this.mesh.count = 0;
		this.mesh.visible = false;
		if (this.mesh.instanceMatrix.count >= most) return;
		const room = Math.ceil(most * 1.5);
		this.mesh.instanceMatrix = new InstancedBufferAttribute(new Float32Array(room * 16), 16).setUsage(DynamicDrawUsage);
		if (this.owned) this.mesh.geometry.setAttribute('aOwn', new InstancedBufferAttribute(new Float32Array(room * 4), 4).setUsage(DynamicDrawUsage));
	}

	/** Shows the boulders of `all`, and tells the graphics card if they are others than before. */
	hold(all: Square[]): void {
		if (all.length === this.held.length && all.every((s, i) => s === this.held[i] && s.many === this.counts[i])) return;
		this.held = all;
		this.counts = all.map((s) => s.many);
		const { mesh } = this;
		const own = this.owned ? (mesh.geometry.getAttribute('aOwn') as InstancedBufferAttribute) : null;
		let n = 0;
		for (const s of all) {
			mesh.instanceMatrix.array.set(s.places.subarray(0, s.many * 16), n * 16);
			own?.array.set(s.own.subarray(0, s.many * 4), n * 4);
			n += s.many;
		}
		mesh.count = n;
		mesh.visible = n > 0;
		for (const a of own ? [mesh.instanceMatrix, own] : [mesh.instanceMatrix]) {
			a.clearUpdateRanges();
			a.addUpdateRange(0, n * a.itemSize);
			a.needsUpdate = true;
		}
	}
}

/** The boulders about the player, lit as the ground is, whose `uniforms` they share: one draw for each shape, and one more for its shadows. */
export class Boulders extends Group {
	private squares = new Map<string, Square>();
	private readonly seen: Copies[];
	private readonly thrown: Copies[];
	private readonly from = new Vector3(Infinity, 0, 0);
	private readonly view = new Frustum();
	private readonly sees = new Matrix4();

	constructor(ground: ShaderMaterial) {
		super();
		const stuff = stone(ground);
		const shapes = [...Array.from({ length: SHAPES }, (_, n) => broken(n)), ...Array.from({ length: BLOCKS }, (_, n) => block(n)), ...Array.from({ length: BLOCKS }, (_, n) => block(n, FAR))];
		this.seen = shapes.map((shape) => {
			const geometry = new BufferGeometry();
			for (const [name, a] of Object.entries(shape.attributes)) geometry.setAttribute(name, a);
			return new Copies(new InstancedMesh(geometry, stuff, 0), true);
		});
		this.thrown = shapes.map((shape) => new Copies(unseen(new InstancedMesh(shape, stuff, 0)), false));
		this.add(...[...this.seen, ...this.thrown].map((c) => c.mesh));
	}

	/** Has these be all there are. */
	lie(all: readonly Boulder[]): void {
		const by = new Map<string, Boulder[]>();
		for (const b of all) {
			const k = `${Math.floor(b.x / WIDE)},${Math.floor(b.z / WIDE)},${b.tall > 1 ? SHAPES + ('bed' in b ? BLOCKS : 0) + (Math.floor(b.own * BLOCKS * 4) % BLOCKS) : Math.floor(b.own * SHAPES * 4) % SHAPES}`;
			by.get(k)?.push(b) ?? by.set(k, [b]);
		}
		this.from.x = Infinity;
		const [put, lean, turn] = [new Object3D(), new Vector3(), new Quaternion()];
		const had = this.squares;
		this.squares = new Map([...by].map(([k, some]) => {
			// The largest first, so that those too small to be seen are left out at the end.
			some.sort((a, b) => b.r - a.r);
			const same = had.get(k);
			// Most are where they were when the ground is laid anew, and to make them all again would hold up a frame.
			if (same && alike(same.some, some)) return [k, same];
			const shape = +k.split(',')[2];
			const [places, own] = [new Float32Array(some.length * 16), new Float32Array(some.length * 4)];
			const about = new Sphere();
			const round = this.thrown[shape].mesh.geometry.boundingSphere!;
			some.forEach((b, i) => {
				const [p, q] = [(b.own * 7.3) % 1, (b.own * 31.7) % 1];
				// It lies along the slope and in it, with none of its underside to be seen.
				lean.set(b.nx, Math.sqrt(Math.max(0, 1 - b.nx ** 2 - b.nz ** 2)), b.nz);
				put.position.set(b.x, b.y, b.z).addScaledVector(lean, b.r * (TOP - 1.13));
				put.quaternion.setFromUnitVectors(UP, lean).multiply(turn.setFromAxisAngle(UP, b.yaw));
				// A crag's blocks lean as one.
				const tips = b.tall > 1 ? 0.16 : 0.5;
				put.rotateX((p - 0.5) * tips).rotateZ((q - 0.5) * tips);
				put.scale.set(b.r * (1.06 + p * 0.16), b.r * b.tall * (0.84 + q * 0.2), b.r * (1.22 - p * 0.16));
				put.updateMatrix();
				put.matrix.toArray(places, i * 16);
				own.set([b.from, b.to, b.sunk, b.own], i * 4);
				const one = round.clone().applyMatrix4(put.matrix);
				if (i) about.union(one);
				else about.copy(one);
			});
			return [k, { shape, some, places, own, about, many: 0 }];
		}));
		const counts = this.seen.map(() => 0);
		for (const s of this.squares.values()) counts[s.shape] += s.some.length;
		counts.forEach((n, i) => [this.seen[i], this.thrown[i]].forEach((c) => c.fits(n)));
	}

	/** Leaves out those that are too far off for their size, and what is out of the sight of `by`, if it is given. */
	look(eye: Vector3, by?: Camera): void {
		const moved = Math.hypot(eye.x - this.from.x, eye.z - this.from.z) >= STEP;
		if (moved) this.from.copy(eye);
		if (by) {
			by.updateMatrixWorld();
			this.view.setFromProjectionMatrix(this.sees.multiplyMatrices(by.projectionMatrix, by.matrixWorldInverse));
		}
		const seen: Square[][] = this.seen.map(() => []);
		const thrown: Square[][] = this.seen.map(() => []);
		for (const s of this.squares.values()) {
			const { about, some, shape } = s;
			if (moved) {
				const far = Math.max(0, Math.hypot(about.center.x - eye.x, about.center.z - eye.z) - WIDE * 0.71);
				s.many = some.length;
				while (s.many && some[s.many - 1].r * SEEN < far) s.many--;
			}
			if (!s.many) continue;
			if (!by || this.view.intersectsSphere(about)) seen[shape].push(s);
			if (moved && about.center.distanceTo(eye) < about.radius + THROWS) thrown[shape].push(s);
		}
		seen.forEach((all, i) => this.seen[i].hold(all));
		if (moved) thrown.forEach((all, i) => this.thrown[i].hold(all));
	}
}

const vertex = /* glsl */ `
attribute vec4 aOwn;
#ifdef ALONE
attribute vec4 aStain;
varying vec4 vStain;
#endif
attribute float aUp;
varying vec3 vAt;
varying vec3 vFace;
varying vec4 vOwn;
varying float vWide;
varying float vUp;
void main() {
#ifndef ALONE
	vec4 at = modelMatrix * instanceMatrix * vec4(position, 1.0);
	mat3 turned = mat3(instanceMatrix);
	vec3 size = vec3(dot(turned[0], turned[0]), dot(turned[1], turned[1]), dot(turned[2], turned[2]));
	vFace = turned * (normal / size);
	vWide = sqrt(size.x);
	// It goes into the ground before it is left out.
	float far = distance(at.xyz, cameraPosition) / vWide;
	at.y -= max(vWide, sqrt(size.y)) * 1.9 * smoothstep(${(SEEN * 0.62).toFixed(1)}, ${(SEEN * 0.8).toFixed(1)}, far);
	at.y -= aOwn.z * smoothstep(60.0, 80.0, distance(at.xz, cameraPosition.xz));
	vUp = aUp;
#else
	vec4 at = modelMatrix * vec4(position, 1.0);
	vFace = normal;
	vWide = 1.0;
	vUp = at.y - aOwn.z;
	vStain = aStain;
#endif
	vAt = at.xyz;
	vOwn = aOwn;
	gl_Position = projectionMatrix * viewMatrix * at;
}`;

const fragment = /* glsl */ `
precision highp sampler2DArray;
uniform sampler2D uCrowns;
uniform vec2 uNear;
uniform float uAngle;
uniform vec3 uSunlight;
uniform vec3 uSkylight;
uniform vec4 uLamps[${LAMPS}];
uniform vec3 uLampColors[${LAMPS}];
varying vec3 vAt;
varying vec3 vFace;
varying vec4 vOwn;
varying float vUp;
#ifdef ALONE
varying vec4 vStain;
#endif
${sky}
${finish}
${shaded}
${masonry}
${murk}
${bled}
void main() {
	vec3 n = normalize(vFace);
	vec3 gaze = vAt - cameraPosition;
	float far = length(gaze);
#ifdef ALONE
	// Along its rim by the flat of each cell, as a rounder way would draw the stone out there.
	vec3 facet = normalize(mix(n, normalize(cross(dFdx(vAt), dFdy(vAt))), smoothstep(0.35, 0.55, n.y)));
	Stone rock = mixed(rocky(vAt, facet, ${Layer.cliff.toFixed(1)}, ${SPREAD.cliff.toFixed(1)}), rocky(vAt, facet, ${Layer.face.toFixed(1)}, ${SPREAD.face.toFixed(1)}), 0.5);
	Stone great = rocky(vAt, facet, ${Layer.cliff.toFixed(1)}, ${(SPREAD.cliff * 8).toFixed(1)});
	rock = Stone(mix(rock.color, great.color, 0.25), rock.lean + great.lean * 0.7, mix(rock.high, great.high, 0.3));
	if (far < 50.0) {
		Stone close = rocky(vAt, facet, ${Layer.cliff.toFixed(1)}, ${(SPREAD.cliff * 0.35).toFixed(1)});
		float by = 1.0 - smoothstep(14.0, 50.0, far);
		rock.color = mix(rock.color, close.color * (0.45 + rock.color * 1.8), 0.6 * by);
		rock.lean += close.lean * 0.6 * by;
		rock.high = mix(rock.high, close.high, 0.35 * by);
	}
	// Worked with the eye close to it, where a photograph so wide is all blur.
	if (far < 5.0) {
		Stone grain = rocky(vAt, facet, ${Layer.cliff.toFixed(1)}, 0.9);
		float by = 1.0 - smoothstep(2.0, 5.0, far);
		rock.color *= mix(vec3(1.0), 0.55 + grain.color * 1.5, 0.75 * by);
		rock.lean += grain.lean * 0.5 * by;
	}
	vec3 color = rock.color * 1.02 * (0.84 + 0.34 * smoothstep(0.3, 0.7, murk(vec2(vAt.y + murk(vAt.xz, 173.0) * 46.0, (vAt.x - vAt.z) * 0.12), 71.0))) * (0.74 + 0.48 * rock.high);
	// Rain has washed the ore down it in streaks.
	float runs = murk(vec2(dot(vAt.xz, vec2(0.8, 0.6)), vAt.y * 0.22), 2.6) * 0.7 + murk(vAt.xz + vAt.y, 1.7) * 0.3;
	float ore = vStain.a * smoothstep(0.3, 0.6, runs + (vStain.a - 0.5) * 0.35);
	color = mix(color, vStain.rgb * (0.35 + 2.0 * dot(color, vec3(0.3, 0.55, 0.15))), ore);
#else
	// Each is cut from another part of the stone.
	vec3 from = vAt + vOwn.w * vec3(71.0, 13.0, 37.0);
	Stone rock = mixed(rocky(from, n, ${Layer.cliff.toFixed(1)}, 5.5), rocky(from, n, ${Layer.face.toFixed(1)}, 9.0), 0.25 + 0.5 * vOwn.w);
	if (far < 40.0) {
		Stone close = rocky(from, n, ${Layer.cliff.toFixed(1)}, 2.1);
		float by = 1.0 - smoothstep(12.0, 40.0, far);
		rock.color = mix(rock.color, close.color * (0.45 + rock.color * 1.8), 0.6 * by);
		rock.lean += close.lean * 0.7 * by;
		near(rock, from, n, far);
	}
	vec3 color = rock.color * (1.0 + 0.3 * fract(vOwn.w * 5.7)) * (0.74 + 0.48 * rock.high);
#endif
	vec3 faces = normalize(n + rock.lean);
	float fray = murk(vAt.xz + vAt.y, 2.1) - 0.5;
	float sits = mix(n.y, faces.y, 0.5) + fray * 0.5 - (rock.high - 0.5) * 0.2;
	// Moss where it is not too high for it, and snow where it is.
	float moss = smoothstep(0.62, 0.8, sits) * (1.0 - smoothstep(${(HEIGHTS.trees[0] - 20).toFixed(1)}, ${HEIGHTS.trees[1].toFixed(1)}, vAt.y)) * smoothstep(0.35, 0.6, fract(vOwn.w * 3.1) + fray);
#ifdef ALONE
	// None where a blow has just laid the stone open.
	moss *= smoothstep(0.9, 1.3, vUp);
#endif
	color = mix(color, lies(vAt.xz, ${Layer.grass.toFixed(1)}) * vec3(0.86, 0.95, 0.7), moss * 0.8);
	float snow = smoothstep(${HEIGHTS.snow.map((v) => v.toFixed(1)).join()}, vAt.y + (murk(vAt.xz, 71.0) - 0.5) * 50.0 + fray * 16.0) * smoothstep(0.42, 0.58, sits);
	color = mix(color, vec3(0.70, 0.74, 0.80), snow);
	n = normalize(mix(faces, n, max(moss, snow) * 0.7));
#ifdef ALONE
	// Lit much as the slope it stands out of, or it would be a dark slab before it.
	n = normalize(n + vec3(0.0, 0.55, 0.0));
#endif
	// Little light comes in under it, where earth clings to it too.
	color *= mix(vec3(0.5, 0.46, 0.4), vec3(1.0), smoothstep(-0.12, 0.22, vUp + fray * 0.25));

	float under = texture(uCrowns, (vAt.xz - uNear) / ${(CROWNS.out * 2).toFixed(1)} + 0.5).r;
	float over = smoothstep(vOwn.x - ${EDGE}, vOwn.x + ${EDGE}, uAngle) * (1.0 - smoothstep(vOwn.y - ${EDGE}, vOwn.y + ${EDGE}, uAngle));
	float sunny = min(over, shaded(vAt + normalize(vFace) * 0.06, 1.0 - 0.8 * under, 1.6)) * max(0.0, dot(n, uKey));
	if (sunny > 0.0) sunny *= 1.0 - 0.72 * heap(vAt.xz / ${BASE.toFixed(1)} + uKey.xz / max(uKey.y, 0.14) * 1.2);
	vec3 light = uSkylight * (0.62 + 0.38 * n.y) * (1.0 - 0.4 * under) + uSunlight * 1.12 * sunny;
	for (int i = ${STILL}; i < ${LAMPS}; i++) {
		vec3 to = uLamps[i].xyz - vAt;
		float near = max(0.0, 1.0 - length(to) / max(uLamps[i].w, 0.001));
		light += uLampColors[i] * near * near * (0.3 + 0.7 * max(0.0, dot(n, normalize(to))));
	}
	vec3 gore = bled(vAt.xz, far);
	color = mix(color, crimson(gore.y, gore.z) * (0.75 + 0.8 * dot(color, vec3(0.333))), gore.x * 0.94);
	gl_FragColor = vec4(few(hazy(graded(color * light), gaze / far, far)), 1.0);
}`;
