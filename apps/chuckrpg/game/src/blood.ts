import { BufferAttribute, BufferGeometry, Camera, CustomBlending, DataTexture, DoubleSide, LinearFilter, LinearMipmapLinearFilter, MaxEquation, Matrix4, Mesh, OneFactor, PlaneGeometry, RGFormat, RedFormat, ReverseSubtractEquation, ShaderMaterial, SkinnedMesh, Vector2, Vector3, Vector4, WebGLRenderTarget, type Bone, type Object3D, type Texture, type WebGLRenderer } from 'three';
import { SIZE, cutOut, type Skin, type Spot } from './decal';
import { STILL } from './day';
import { scene, surface, type Blood, type Relief } from './psx';
import { Builder, Tile, type Face, type Struck } from './room';
import { Spatter, type Splash } from './spatter';

/** How thick blood lies, in metres: what turns the size of a stain into how much there is of it. */
const FILM = 0.0012;
/** In cubic metres, as all blood is counted, so what is taken from one place turns up in another. */
export const volume = (half: number) => 4 * half * half * FILM;
const halfOf = (v: number) => Math.sqrt(v / 4 / FILM);

/** Something blood can be drawn out of. */
export interface Source {
	/** Where it leaves from, or null once there is none to take. */
	at(): Vector3 | null;
	/** The way off whatever it is on; up, if it does not say. */
	out?(): Vector3;
	/** How fast it comes, in cubic metres a second, if not as fast as it can be drawn. */
	flow?: number;
	/** Takes up to `v`, and gives what there was, less what came off as beads. */
	take(v: number): number;
	/** The beads that have come off since this was last asked. */
	beads?(): Bead[];
}

/** Blood that comes off by itself. */
export interface Bead {
	/** Where it stands on the skin, which may be moving. */
	at(): Vector3;
	out: Vector3;
	volume: number;
}

/** Where a body was cut, kept by the bone there, so that its blood can be drawn out of the cut wherever it has gone. */
export interface Mark {
	on: Object3D;
	mesh: Mesh;
	/** In the bone's own axes: where it is, and the way out of the skin. */
	at: Vector3;
	out: Vector3;
	/** How far round it blood lies, in metres. */
	reach: number;
	whole: number;
	left: number;
	owed: number;
	/** The same in the axes the skin was modelled in, if it has bones. */
	rest: { at: Vector3; out: Vector3 } | null;
	/** Corners of the skin that beads are still to come off, and when, as shares of the whole that has gone by then. */
	beads: { corner: number; when: number }[] | null;
	/** What has come off since the last bead, for the next. */
	pot: number;
}

/** A mark to leave on a body. Lengths are metres. */
export interface Brush {
	at: Vector3;
	/** Half the cut, which narrows to both ends. */
	along: Vector3;
	/** Half the cut's width; 0 leaves flecks only. */
	size: number;
	/** How far it runs down. */
	drip: number;
	/** How far round it flecks reach. */
	flecks: number;
	/** The way it is seen. Given, it marks whatever faces that way behind `at`, however far. */
	from?: Vector3;
	/** How much blood it is, in cubic metres, if its shape is not to say. */
	holds?: number;
	/** The bone it is by, if it is to be drawn out of again from there. Needs `from`. */
	on?: Object3D;
}

const clean = new DataTexture(new Uint8Array(4), 1, 1, RedFormat);
clean.needsUpdate = true;

/** Lays a skin out as its picture is. */
const UNFOLD = /* glsl */ `
#include <common>
#include <skinning_pars_vertex>
uniform mat4 uInto;
uniform vec2 uShift;
varying vec3 vAt;
varying vec3 vFace;
void main() {
	#include <skinbase_vertex>
	#include <beginnormal_vertex>
	#include <skinnormal_vertex>
	#include <begin_vertex>
	#include <skinning_vertex>
	mat4 into = uInto * modelMatrix;
	vAt = (into * vec4(transformed, 1.0)).xyz;
	vFace = mat3(into) * objectNormal;
	gl_Position = vec4(uv * 2.0 - 1.0 + uShift, 0.0, 1.0);
}`;

const NOISE = /* glsl */ `
float hash(vec3 p) {
	p = fract((p + uSeed) * vec3(0.1031, 0.103, 0.0973));
	p += dot(p, p.yzx + 33.33);
	return fract((p.x + p.y) * p.z);
}
float noise(vec3 p) {
	vec3 i = floor(p);
	vec3 f = fract(p);
	f *= f * (3.0 - 2.0 * f);
	vec2 o = vec2(0.0, 1.0);
	return mix(
		mix(mix(hash(i), hash(i + o.yxx), f.x), mix(hash(i + o.xyx), hash(i + o.yyx), f.x), f.y),
		mix(mix(hash(i + o.xxy), hash(i + o.yxy), f.x), mix(hash(i + o.xyy), hash(i + o.yyy), f.x), f.y), f.z);
}`;

const brush = new ShaderMaterial({
	side: DoubleSide,
	depthTest: false,
	depthWrite: false,
	blending: CustomBlending,
	blendEquation: MaxEquation,
	blendSrc: OneFactor,
	blendDst: OneFactor,
	uniforms: {
		uInto: { value: new Matrix4() },
		uShift: { value: new Vector2() },
		uAt: { value: new Vector3() },
		uAlong: { value: new Vector3() },
		uFrom: { value: new Vector3() },
		uSize: { value: 0 },
		uDrip: { value: 0 },
		uFlecks: { value: 0 },
		uSeed: { value: 0 },
	},
	vertexShader: UNFOLD,
	fragmentShader: /* glsl */ `
uniform vec3 uAt;
uniform vec3 uAlong;
uniform vec3 uFrom;
uniform float uSize;
uniform float uDrip;
uniform float uFlecks;
uniform float uSeed;
varying vec3 vAt;
varying vec3 vFace;
${NOISE}
void main() {
	vec3 d = vAt - uAt;
	if (dot(uFrom, uFrom) > 0.0) {
		if (dot(normalize(vFace), uFrom) > -0.1) discard;
		d -= uFrom * dot(d, uFrom);
	}
	float thick = 0.0;
	float run = clamp(dot(d, uAlong) / dot(uAlong, uAlong), -1.0, 1.0);
	vec3 off = d - run * uAlong;
	if (uSize > 0.0) {
		float r = length(off) / (uSize * (1.0 - 0.7 * abs(run)));
		thick = 1.1 - r + (noise(vAt * 60.0) - 0.5) * 0.8 + (noise(vAt * 170.0) - 0.5) * 0.6;
		float strand = noise(vec3(vAt.x * 75.0, 0.5, vAt.z * 75.0)) - 0.5;
		float down = -off.y;
		if (down > 0.0 && strand > 0.0 && length(off.xz) < uSize && down < uDrip * strand * 2.5) thick = max(thick, 0.65);
	}
	vec3 cell = vAt * 110.0;
	float near = length(d) / uFlecks;
	if (near < 1.0 && hash(floor(cell)) > 0.8 + 0.2 * near && length(fract(cell) - 0.5) < 0.2 + 0.3 * hash(floor(cell) + 7.0)) thick = max(thick, 0.6);
	gl_FragColor = vec4(clamp(thick, 0.0, 1.0), 0.0, 0.0, 0.0);
}`,
});
/** Blackens the skin about a line, in the picture's second colour, in patches that each go round more of it. */
const char = new ShaderMaterial({
	side: DoubleSide,
	depthTest: false,
	depthWrite: false,
	blending: CustomBlending,
	blendEquation: MaxEquation,
	blendSrc: OneFactor,
	blendDst: OneFactor,
	uniforms: { uInto: { value: new Matrix4() }, uShift: { value: new Vector2() }, uA: { value: new Vector3() }, uB: { value: new Vector3() }, uReach: { value: 0 }, uFrom: { value: new Vector3() }, uSeed: { value: 0 } },
	vertexShader: UNFOLD,
	fragmentShader: /* glsl */ `
uniform vec3 uA;
uniform vec3 uB;
uniform vec3 uFrom;
uniform float uReach;
uniform float uSeed;
varying vec3 vAt;
varying vec3 vFace;
${NOISE}
void main() {
	vec3 way = uB - uA;
	float along = clamp(dot(vAt - uA, way) / max(dot(way, way), 1e-6), 0.0, 1.0);
	vec3 off = vAt - uA - way * along;
	// What comes from one side chars that side, however far in its line runs.
	float deep = dot(off, uFrom);
	if (deep > 0.1 || deep < -0.25 || dot(vFace, uFrom) > 0.1) discard;
	float far = length(off - uFrom * deep) / uReach;
	float much = 0.85 - far * 0.7 + (noise(vAt * 13.0) - 0.5) * 1.5 + (noise(vAt * 45.0) - 0.5) * 0.6;
	gl_FragColor = vec4(0.0, clamp(much, 0.0, 1.0) * smoothstep(1.6, 1.1, far), 0.0, 0.0);
}`,
});
/** How many other cuts on a body are told apart as one is drawn from. */
const OTHERS = 8;
/** Takes blood off a skin from outside in toward one cut, up to a ragged front, which leaves threads behind it. */
const lift = new ShaderMaterial({
	side: DoubleSide,
	depthTest: false,
	depthWrite: false,
	blending: CustomBlending,
	blendEquation: ReverseSubtractEquation,
	blendSrc: OneFactor,
	blendDst: OneFactor,
	uniforms: {
		uInto: { value: new Matrix4() },
		uShift: { value: new Vector2() },
		uAt: { value: new Vector4() },
		uOut: { value: new Vector3() },
		/** The other cuts, whose blood is their own, each with its reach; 0 is none. */
		uOthers: { value: Array.from({ length: OTHERS }, () => new Vector4()) },
		uFront: { value: 0 },
		uTake: { value: 0 },
		uSeed: { value: 0 },
	},
	vertexShader: UNFOLD,
	fragmentShader: /* glsl */ `
uniform vec4 uAt;
uniform vec3 uOut;
uniform vec4 uOthers[${OTHERS}];
uniform float uFront;
uniform float uTake;
uniform float uSeed;
varying vec3 vAt;
varying vec3 vFace;
${NOISE}
void main() {
	vec3 d = vAt - uAt.xyz;
	float far = length(d) / uAt.w;
	bool alone = true;
	for (int i = 0; i < ${OTHERS}; i++) {
		if (uOthers[i].w <= 0.0) continue;
		alone = false;
		if (length(vAt - uOthers[i].xyz) / uOthers[i].w < far) discard;
	}
	// A cut marks what is behind it too, so depth counts for less.
	d -= uOut * dot(d, uOut) * 0.75;
	far = length(d) / uAt.w;
	if (far > 1.0 && !alone) discard;
	vec3 way = d / max(length(d), 0.001);
	float thread = noise(way * 5.0 + 9.0) * 0.6 + noise(way * 13.0) * 0.4;
	float past = min(far, 1.0) - (thread - 0.5) * 0.7 * min(far * 2.0, 1.0) + (noise(vAt * 90.0) - 0.5) * 0.12;
	gl_FragColor = vec4(uTake * smoothstep(uFront, uFront + 0.18, past), 0.0, 0.0, 0.0);
}`,
});
const rinse = new Mesh(
	new PlaneGeometry(2, 2),
	new ShaderMaterial({
		depthTest: false,
		depthWrite: false,
		blending: CustomBlending,
		blendEquation: ReverseSubtractEquation,
		blendSrc: OneFactor,
		blendDst: OneFactor,
		uniforms: { uTake: { value: 0 } },
		vertexShader: 'void main() { gl_Position = vec4(position.xy, 0.0, 1.0); }',
		fragmentShader: 'uniform float uTake; void main() { gl_FragColor = vec4(uTake, 0.0, 0.0, 0.0); }',
	}),
);
rinse.frustumCulled = false;
/** The mask's value under which no blood shows, and the least it can be lowered by. */
const BARE = 0.3;
const NOTCH = 2 / 255;
/** Less of a cut than this is not worth drawing a body for. */
const LIFT = 0.025;
/** How much of a cut's blood comes off in beads, in how many, and how far apart on the skin they stand, in metres. */
const LOOSE = 0.5;
const BEADS = 20;
const APART = 0.022;
/** How long a cut takes to be drawn dry, in seconds, and how near each other two are one. */
const DRAINS = 0.9;
const SAME = 0.07;
const still = new Camera();
/** A stain is drawn a texel to each side too, or the seams of the skin would show through it. */
const SHIFTS = [[0, 0], [-1, -1], [1, -1], [-1, 1], [1, 1]];

/**
 * The blood on one body, and where fire has charred it, kept in a picture laid out as its skin is. It moves with the skin,
 * never runs out of room, and costs a frame the same for one cut as for a hundred.
 */
export class Coat implements Blood {
	readonly mask: { value: Texture } = { value: clean };
	readonly born = { value: 0 };
	readonly singed = { value: -99 };
	/** How much is on it. */
	load = 0;
	marks: Mark[] = [];
	/** The thickest of it, and what is still to be taken off the picture. */
	private thick = 0;
	private owed = 0;
	private target: WebGLRenderTarget | null = null;
	/** The same each time, so that what is charred grows and is not filled in. */
	private readonly patches = Math.floor(Math.random() * 64);

	constructor(
		private readonly width = 1024,
		private readonly height = 512,
		/** The most that stays on; the rest is wiped or runs off. */
		private readonly most = 1.5e-3,
	) {}

	/** `into` takes the mesh's world to the axes the brush is given in. Meshes that share a skin share a coat. */
	paint(renderer: WebGLRenderer, mesh: Mesh, b: Brush, into = new Matrix4()): void {
		const u = brush.uniforms;
		u.uInto.value.copy(into);
		u.uAt.value.copy(b.at);
		u.uAlong.value.copy(b.along);
		u.uFrom.value.copy(b.from ?? u.uFrom.value.set(0, 0, 0));
		u.uSize.value = b.size;
		u.uDrip.value = b.drip;
		u.uFlecks.value = b.flecks;
		u.uSeed.value = Math.floor(Math.random() * 64);

		this.unfold(renderer, mesh, brush);
		const much = Math.min(this.most - this.load, b.holds ?? (4 * b.along.length() * b.size + 0.15 * b.flecks ** 2) * FILM);
		this.load += much;
		if (b.on && b.from) this.mark(mesh, b, much);
		this.thick = 1;
		this.born.value = scene.uNow.value;
	}

	/** Chars the skin within about `reach` of the line from `a` to `b`, in metres: all round, or on the side that faces `from`. It never comes off. */
	char(renderer: WebGLRenderer, mesh: Mesh, { a, b, from, reach }: { a: Vector3; b: Vector3; from?: Vector3; reach: number }): void {
		const u = char.uniforms;
		u.uA.value.copy(a);
		u.uB.value.copy(b);
		u.uReach.value = reach;
		if (from) u.uFrom.value.copy(from);
		else u.uFrom.value.setScalar(0);
		u.uSeed.value = this.patches;
		this.unfold(renderer, mesh, char);
		this.singed.value = scene.uNow.value;
	}

	/** Draws a mesh into the picture as `material` would have it. */
	private unfold(renderer: WebGLRenderer, mesh: Mesh, material: ShaderMaterial): void {
		this.target ??= new WebGLRenderTarget(this.width, this.height, { format: RGFormat, depthBuffer: false, minFilter: LinearFilter, magFilter: LinearFilter, generateMipmaps: false });
		this.mask.value = this.target.texture;
		let root: Object3D = mesh;
		while (root.parent) root = root.parent;
		root.updateMatrixWorld();
		// A place leaves out those who rest.
		mesh.parent?.updateWorldMatrix(true, true);
		const own = { material: mesh.material, frustumCulled: mesh.frustumCulled, children: mesh.children };
		// What hangs on it would be drawn with it.
		mesh.children = [];
		mesh.material = material;
		mesh.frustumCulled = false;
		this.onto(renderer, () => {
			for (const [x, y] of SHIFTS) {
				material.uniforms.uShift.value.set((x * 2) / this.width, (y * 2) / this.height);
				renderer.render(mesh, still);
			}
		});
		Object.assign(mesh, own);
	}

	private mark(mesh: Mesh, { on, at, from, along, size, drip, flecks }: Brush, much: number): void {
		on!.updateWorldMatrix(true, false);
		const here = on!.worldToLocal(at.clone());
		const reach = Math.max(flecks, along.length() + size, drip);
		const same = this.marks.find((m) => m.on === on && m.left > 0 && m.at.distanceTo(here) < SAME);
		if (same) {
			same.whole = same.left += much;
			same.reach = Math.max(same.reach, reach);
			same.beads = null;
			return;
		}
		if (much <= 0) return;
		const out = on!.worldToLocal(at.clone().sub(from!)).sub(here).normalize();
		this.marks = this.marks.filter((m) => m.left > 0);
		let rest: Mark['rest'] = null;
		const bone = mesh instanceof SkinnedMesh ? mesh.skeleton.bones.indexOf(on as Bone) : -1;
		if (mesh instanceof SkinnedMesh && bone >= 0) {
			const into = mesh.skeleton.boneInverses[bone].clone().multiply(mesh.bindMatrix).invert();
			rest = { at: here.clone().applyMatrix4(into), out: out.clone().transformDirection(into) };
		}
		this.marks.push({ on: on!, mesh, at: here, out, reach, whole: much, left: much, owed: 0, rest, beads: null, pot: 0 });
	}

	/** Has the cuts that `went` says are on what has come off go with it, as `mesh`. */
	part(went: (m: Mark, at: Vector3) => boolean, onto: Object3D, mesh: Mesh): void {
		onto.updateWorldMatrix(true, false);
		for (const m of this.marks) {
			const at = m.on.localToWorld(m.at.clone());
			if (!went(m, at.clone())) continue;
			const out = m.on.localToWorld(m.out.clone().add(m.at));
			m.at = onto.worldToLocal(at);
			m.out = onto.worldToLocal(out).sub(m.at).normalize();
			[m.on, m.mesh] = [onto, mesh];
		}
	}

	/** Corners of the skin about a cut for beads to stand on, the furthest first, since that is how the blood draws in. */
	private stand({ mesh, rest, reach }: Mark): { corner: number; when: number }[] {
		if (!rest) return [];
		const { index, attributes } = mesh.geometry;
		const [p, n] = [attributes.position, attributes.normal];
		const [at, face] = [new Vector3(), new Vector3()];
		const near: { corner: number; at: Vector3; far: number }[] = [];
		const count = index?.count ?? p.count;
		// Any will do, so not all are looked at, and never in the order they were modelled in.
		for (let k = 0, i = Math.floor(Math.random() * count); k < count && near.length < BEADS; k++, i = (i + 7919) % count) {
			const corner = index ? index.getX(i) : i;
			const far = at.fromBufferAttribute(p, corner).distanceTo(rest.at) / reach;
			// Most of the blood is by the cut.
			if (far > 0.9 || Math.random() < far * 0.8 || face.fromBufferAttribute(n, corner).dot(rest.out) < 0.1) continue;
			if (near.every((b) => b.at.distanceTo(at) > APART)) near.push({ corner, at: at.clone(), far });
		}
		return near.sort((a, b) => b.far - a.far).map(({ corner, far }) => ({ corner, when: (1 - far) * 0.95 }));
	}

	/** One cut, to be drawn dry. */
	source(renderer: WebGLRenderer, m: Mark): Source {
		let off: Bead[] = [];
		const at = () => m.on.localToWorld(m.at.clone());
		const out = () => m.on.localToWorld(m.out.clone().add(m.at)).sub(at()).normalize();
		return {
			// What has come off and been cleared away is nowhere.
			at: () => (m.left > 0 && m.on.parent ? at() : null),
			out,
			// It starts slowly, and comes faster as the rest is drawn after it.
			get flow() {
				return (m.whole / DRAINS) * (0.4 + 1.2 * (1 - m.left / m.whole));
			},
			take: (v) => {
				const got = Math.min(v, m.left, this.load);
				if (got <= 0) return 0;
				const all = m.left - got < m.whole * 1e-3;
				m.left = all ? 0 : m.left - got;
				m.owed += got / m.whole;
				this.load = Math.max(0, this.load - got);
				// Drawn at, it runs wet again.
				this.born.value += (scene.uNow.value - this.born.value) * 0.05;
				if (this.load < 1e-9) this.wipe(renderer, 1);
				else if (all || m.owed >= LIFT) this.recede(renderer, m, at(), out());

				m.beads ??= this.stand(m);
				const gone = 1 - m.left / m.whole;
				const loose = m.beads.length > 0;
				if (loose) m.pot += got * LOOSE;
				for (; m.beads.length && m.beads[0].when <= gone; m.beads.shift()) {
					if (m.pot <= 0) continue;
					const { corner } = m.beads[0];
					const { mesh } = m;
					off.push({ at: () => mesh.localToWorld(mesh.getVertexPosition(corner, new Vector3())), out: out(), volume: m.pot });
					m.pot = 0;
				}
				if (m.beads.length) return got * (1 - LOOSE);
				// What no bead is left to take goes with the stream.
				const rest = m.pot;
				m.pot = 0;
				return (loose ? got * (1 - LOOSE) : got) + rest;
			},
			beads: () => {
				const some = off;
				off = [];
				return some;
			},
		};
	}

	/** Draws the blood about a cut in to as much as is left of it. */
	private recede(renderer: WebGLRenderer, m: Mark, at: Vector3, out: Vector3): void {
		const u = lift.uniforms;
		u.uAt.value.set(at.x, at.y, at.z, m.reach * 1.15);
		u.uOut.value.copy(out);
		const others = this.marks.filter((o) => o !== m && o.left > 0 && o.on.parent);
		(u.uOthers.value as Vector4[]).forEach((o, i) => {
			if (!others[i]) return void o.set(0, 0, 0, 0);
			const p = others[i].on.localToWorld(others[i].at.clone());
			o.set(p.x, p.y, p.z, others[i].reach);
		});
		u.uFront.value = m.left > 0 ? 1.25 * (m.left / m.whole) ** 0.6 - 0.25 : -9;
		u.uTake.value = m.left > 0 ? 0.22 : 1;
		u.uSeed.value = this.marks.indexOf(m);
		this.unfold(renderer, m.mesh, lift);
		m.owed = 0;
	}

	private wipe(renderer: WebGLRenderer, much: number): void {
		if (!this.target) return;
		(rinse.material as ShaderMaterial).uniforms.uTake.value = much;
		this.onto(renderer, () => renderer.render(rinse, still));
	}

	private onto(renderer: WebGLRenderer, draw: () => void): void {
		const { autoClear } = renderer;
		const before = renderer.getRenderTarget();
		renderer.autoClear = false;
		renderer.setRenderTarget(this.target);
		draw();
		renderer.setRenderTarget(before);
		Object.assign(renderer, { autoClear });
	}

	/** Takes up to `v` off, thinnest first, so what is left draws in from its edges. Gives what there was. */
	take(renderer: WebGLRenderer, v: number): number {
		const got = Math.min(v, this.load);
		if (got <= 0) return 0;
		const all = this.load - got < 1e-7;
		this.owed += all ? 1 : ((this.thick - BARE) * got) / this.load;
		this.load = all ? 0 : this.load - got;
		if (this.owed >= NOTCH && this.target) {
			this.wipe(renderer, this.owed);
			this.thick = Math.max(BARE, this.thick - this.owed);
			this.owed = 0;
		}
		return got;
	}

	/** Looks as `other` does, which is left clean. None of it can be drawn off again. */
	become(other: Coat): void {
		this.target?.dispose();
		[this.target, this.thick] = [other.target, other.thick];
		[this.mask.value, this.born.value, this.singed.value] = [other.mask.value, other.born.value, other.singed.value];
		other.target = null;
		other.load = 0;
		other.mask.value = clean;
	}

	/** Seconds since it was last wet. */
	get age(): number {
		return scene.uNow.value - this.born.value;
	}

	dispose(): void {
		this.marks = [];
		this.target?.dispose();
		this.target = null;
		this.mask.value = clean;
	}
}

const SHAPES = 4;
const SPLAT = 32;
/** The last shape is a run down a wall; the others are splashes thrown toward +u. */
const RUN = SHAPES - 1;

/** The shapes blood lands in, side by side, each clear at its border. */
export function splats(): Uint8Array {
	const out = new Uint8Array(SPLAT * SHAPES * SPLAT);
	let seed = 23;
	const random = () => (seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0) / 2 ** 32;
	const blot = (shape: number, x: number, y: number, r: number) => {
		for (let j = 1; j < SPLAT - 1; j++)
			for (let i = 1; i < SPLAT - 1; i++) {
				const near = 1 - Math.hypot(i + 0.5 - x, j + 0.5 - y) / r;
				const at = j * SPLAT * SHAPES + shape * SPLAT + i;
				if (near > 0) out[at] = Math.max(out[at], Math.min(255, 90 + near * 240));
			}
	};
	for (let shape = 0; shape < RUN; shape++) {
		blot(shape, 13, 16, 7);
		for (let i = 0; i < 7; i++) blot(shape, 13 + (random() - 0.4) * 11, 16 + (random() - 0.5) * 11, 2.5 + random() * 2.5);
		for (let i = 0; i < 6 + shape * 3; i++) {
			const [a, far] = [(random() - 0.5) * 2.2, 10 + random() * 7];
			blot(shape, 13 + Math.cos(a) * far, 16 + Math.sin(a) * far, 0.8 + random() * 1.2);
		}
	}
	blot(RUN, 7, 16, 5.5);
	for (const [y, far] of [[13, 19], [16, 29], [19, 23]]) {
		for (let x = 7; x < far; x++) blot(RUN, x, y, 1.3);
		blot(RUN, far - 1, y, 2);
	}
	return out;
}

/** The shapes fire leaves black, side by side: thickest in the middle, ragged and clear at the border. */
export function smuts(): Uint8Array {
	const out = new Uint8Array(SPLAT * SHAPES * SPLAT);
	let seed = 41;
	const random = () => (seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0) / 2 ** 32;
	for (let shape = 0; shape < SHAPES; shape++) {
		const lobes = [2, 3, 5, 9].map((n) => ({ n, turn: random() * 7, much: 0.05 + random() * 0.06 }));
		for (let j = 1; j < SPLAT - 1; j++)
			for (let i = 1; i < SPLAT - 1; i++) {
				const [x, y] = [i + 0.5 - SPLAT / 2, j + 0.5 - SPLAT / 2];
				const round = Math.atan2(y, x);
				const edge = (SPLAT / 2 - 1) * lobes.reduce((r, l) => r + l.much * (Math.sin(round * l.n + l.turn) - 1) * 0.8, 1);
				const near = 1 - Math.hypot(x, y) / edge;
				if (near > 0) out[j * SPLAT * SHAPES + shape * SPLAT + i] = 255 * Math.min(1, near * 1.35) * (0.8 + 0.2 * random());
			}
	}
	return out;
}

/** How far apart stains are drawn up together, in metres. */
const POOL = 0.3;
/** How many stains a level keeps. Past it, the oldest goes. */
const MOST = 512;
/** The same of what fire has blackened. */
const BLACK = 96;
/** What is kept of each corner: first what it is cut out with, then where on the stain it is, and when that fell and in what shape. */
const ATTRIBUTES: [name: string, size: number][] = [['position', 3], ['normal', 3], ['uv', 2], ['aAlong', 3], ['aRise', 3], ['aSpotU', 4], ['aSpotV', 4], ['aLife', 2]];

/** How many corners there is room for, for each stain, and the most for one; and the same under the sky, where houses are of many small pieces. */
const ROOM = 24;
const EACH = 120;
const OPEN = { room: 60, each: 900 };

interface Stain extends Spot {
	whole: number;
	left: number;
	/** Where its corners are kept, and how many. */
	first: number;
	count: number;
	/** Which shape it has and when it fell, and whether it is on the ground outside, where it has no corners. */
	shape: number;
	born: number;
	soft: boolean;
}

/** A level of nothing but the flat face that was struck. */
function flat({ normal, lo, hi }: Face): Skin {
	const [u, v] = [0, 1, 2].filter((k) => !normal.getComponent(k)).map((k) => new Vector3().setComponent(k, hi.getComponent(k) - lo.getComponent(k)));
	if (u.clone().cross(v).dot(normal) < 0) [u.x, u.y, u.z, v.x, v.y, v.z] = [v.x, v.y, v.z, u.x, u.y, u.z];
	const g = new Builder().quad(lo, u, v, Tile.steel, 1e3).build();
	return (_lo, _hi, each) => each(g, null, [0, 3], 0.01, 0.01);
}

/** Blood on the level, or what fire has left black, cut out of the faces it lies on: one draw, written only as each stain lands. */
export class Stains {
	readonly mesh: Mesh;
	/** Oldest first, which is also the order their corners are kept in, round and round. */
	private readonly lying: Stain[] = [];
	private next = 0;
	private readonly most: number;
	private readonly rooms: number;
	/** Those that lie on the ground, if this is the valley's blood. */
	private readonly ground: Spatter | null;

	/** `skin` gives the level as it is drawn, sunk by `sunk`; without one, stains lie on the flat faces they strike. Out `under` the sky each lies on what it struck, and on the ground is drawn with that. */
	constructor(
		private readonly skin: Skin | null = null,
		sunk: Relief = { map: new DataTexture(new Uint8Array(1), 1, 1, RedFormat), deepest: 0 },
		private readonly soot = false,
		private readonly under = false,
	) {
		this.most = soot ? BLACK : MOST;
		this.rooms = this.most * (under ? OPEN.room : ROOM);
		this.ground = under ? new Spatter(splats(), SPLAT, this.most) : null;
		const g = new BufferGeometry();
		for (const [name, size] of ATTRIBUTES) g.setAttribute(name, new BufferAttribute(new Float32Array(this.rooms * size), size));
		g.setDrawRange(0, 0);
		const shapes = new DataTexture(soot ? smuts() : splats(), SPLAT * SHAPES, SPLAT, RedFormat);
		shapes.minFilter = LinearMipmapLinearFilter;
		shapes.generateMipmaps = true;
		shapes.needsUpdate = true;
		this.mesh = new Mesh(g, surface({ blood: { mask: { value: shapes }, born: { value: 0 } }, stain: true, ...(under ? { open: STILL } : { relief: sunk }), soot }));
		this.mesh.frustumCulled = false;
		// After the level, which does not write over them, and before whoever stands on it.
		this.mesh.renderOrder = soot ? -1 : 1;
	}

	/** `way` is how it was flying, `size` half its width, in metres, and `share` how much of its blood is here. */
	add(face: Face, way: Vector3, size: number, share = 1): void {
		const { normal } = face;
		const wall = Math.abs(normal.y) < 0.5;
		const runs = wall && !this.soot && Math.random() < 0.5;
		const u = way.clone().normalize();
		const steep = Math.abs(u.dot(normal));
		if (wall) u.y -= runs ? 8 : 0.5;
		u.addScaledVector(normal, -u.dot(normal));
		if (u.lengthSq() < 1e-4) u.set(normal.y, normal.z, normal.x);
		u.normalize();
		const v = normal.clone().cross(u);
		// What lands at a slant smears.
		u.multiplyScalar(size * (runs ? 1.6 : Math.min(2.2, 1 / Math.max(steep, 0.01))));
		v.multiplyScalar(size);

		const spot = { at: face.at.clone(), normal: normal.clone(), u, v };
		const soft = !!this.ground && !!face.soft;
		const corners = soft ? [] : cutOut(spot, face.skin ?? this.skin ?? flat(face), this.under ? OPEN.each : EACH);
		const count = corners.length / SIZE;
		const whole = volume(size) * share;
		const shape = runs ? RUN : Math.floor(Math.random() * (this.soot ? SHAPES : RUN));
		const s: Stain = { ...spot, whole, left: whole, first: this.room(count), count, shape, born: scene.uNow.value, soft };
		this.lying.push(s);
		let from = 0;
		for (const [name, wide] of ATTRIBUTES.slice(0, 5)) {
			const a = this.mesh.geometry.getAttribute(name) as BufferAttribute;
			for (let i = 0; i < count; i++) for (let k = 0; k < wide; k++) a.array[(s.first + i) * wide + k] = corners[i * SIZE + from + k];
			from += wide;
			this.send(a, s);
		}
		const life = this.mesh.geometry.getAttribute('aLife') as BufferAttribute;
		for (let i = 0; i < count; i++) life.setXY(s.first + i, s.born, shape);
		this.send(life, s);
		this.lay(s, 1, 1);
		this.mesh.geometry.setDrawRange(0, Math.max(this.mesh.geometry.drawRange.count, s.first + count));
	}

	private send(a: BufferAttribute, { first, count }: Stain): void {
		if (!count) return;
		a.addUpdateRange(first * a.itemSize, count * a.itemSize);
		a.needsUpdate = true;
	}

	/** Where the next `count` corners go. The oldest stains make way. */
	private room(count: number): number {
		if (this.lying.length >= this.most) this.erase(this.lying.shift()!);
		// Those kept past here are older than any kept before.
		if (this.next + count > this.rooms) {
			while (this.lying.length && this.lying[0].first >= this.next) this.erase(this.lying.shift()!);
			this.next = 0;
		}
		const first = this.next;
		while (this.lying.length && this.lying[0].first >= first && this.lying[0].first < first + count) this.erase(this.lying.shift()!);
		this.next += count;
		return first;
	}

	private erase(s: Stain): void {
		s.left = 0;
		if (s.soft) this.ground!.stale = true;
		const position = this.mesh.geometry.getAttribute('position') as BufferAttribute;
		position.array.fill(0, s.first * 3, (s.first + s.count) * 3);
		this.send(position, s);
	}

	/** Has a stain drawn at shares `su` and `sv` of its size. */
	private lay(s: Stain, su: number, sv: number): void {
		if (s.soft) this.ground!.stale = true;
		for (const [name, way, share] of [['aSpotU', s.u, su], ['aSpotV', s.v, sv]] as const) {
			const a = this.mesh.geometry.getAttribute(name) as BufferAttribute;
			const k = 1 / way.lengthSq() / share;
			for (let i = 0; i < s.count; i++) a.setXYZW(s.first + i, way.x * k, way.y * k, way.z * k, -way.dot(s.at) * k);
			this.send(a, s);
		}
	}

	/** Has what lies on the ground drawn for whoever is at `about`. */
	show(renderer: WebGLRenderer, about: { x: number; z: number }): void {
		this.ground?.draw(renderer, scene.uNow.value, about, () => this.splashes());
	}

	private *splashes(): Generator<Splash> {
		for (const s of this.lying) if (s.soft && s.left > 0) yield { ...s, size: Math.sqrt(s.left / s.whole) };
	}

	/** How many there are. */
	get count(): number {
		return this.lying.reduce((n, s) => n + +(s.left > 0), 0);
	}

	/** How much lies within `reach` of `to`. */
	about(to: Vector3, reach: number): number {
		return this.lying.reduce((sum, s) => sum + (s.at.distanceTo(to) < reach ? s.left : 0), 0);
	}

	/** How much lies on the level. */
	get total(): number {
		return this.lying.reduce((sum, s) => sum + s.left, 0);
	}

	/** Takes away all that lies on or in a box, as when what stood there is gone. */
	clear(lo: Vector3, hi: Vector3): void {
		const slack = 0.01;
		for (const s of this.lying) {
			if (s.left <= 0 || [0, 1, 2].some((k) => s.at.getComponent(k) < lo.getComponent(k) - slack || s.at.getComponent(k) > hi.getComponent(k) + slack)) continue;
			this.erase(s);
		}
	}

	/** Draws a stain at what is left of it, quivering while it is pulled at. */
	private shrink(s: Stain): void {
		if (s.left <= 0) return this.erase(s);
		const size = Math.sqrt(s.left / s.whole);
		const quiver = 0.07 * Math.sin(scene.uNow.value * 31 + s.first);
		this.lay(s, size * (1 + quiver), size * (1 - quiver));
	}

	/** The nearest stain to `to` that `sees` allows, with those lying by it, less any already in `taken`; all drain together. */
	pool(to: Vector3, reach: number, taken: Set<object>, sees: (at: Vector3) => boolean): Source | null {
		const by = this.lying.filter((s) => s.left > 0 && !taken.has(s) && s.at.distanceTo(to) < reach).sort((a, b) => a.at.distanceToSquared(to) - b.at.distanceToSquared(to));
		const off = new Vector3();
		const first = by.find((s) => sees(off.copy(s.at).addScaledVector(s.normal, 0.04)));
		if (!first) return null;
		const all = by.filter((s) => s.at.distanceTo(first.at) < POOL && s.normal.dot(first.normal) > 0.5);
		for (const s of all) taken.add(s);
		const here = () => all.filter((s) => s.left > 0);
		return {
			at: () => (here().length ? first.at : null),
			out: () => first.normal,
			take: (v) => {
				const from = here();
				const sum = from.reduce((n, s) => n + s.left, 0);
				const got = Math.min(v, sum);
				for (const s of from) {
					s.left = sum - got < 1e-7 ? 0 : s.left * (1 - got / sum);
					this.shrink(s);
				}
				return got;
			},
		};
	}
}

/** Drops a cut throws, and how many can be in the air. */
const DROPS = 22;
const FLYING = 160;
/** A stain's half width for its drop's size. */
const SPREADS = 5;
/** The most a drop holds before it parts in two. */
const DROP = 2.5e-5;

/** Blood in the air. Every drop falls until it lands, and stains what it lands on. */
export class Spray {
	readonly mesh: Mesh;
	private readonly drops = Array.from({ length: FLYING }, () => ({ at: new Vector3(), speed: new Vector3(), size: 0, left: 0 }));
	private next = 0;

	constructor(
		private readonly struck: Struck,
		private readonly stains: Pick<Stains, 'add'>,
		/** Gives what share of a drop stays on something that lies where it lands. */
		private readonly caught: (at: Vector3, way: Vector3, size: number) => number = () => 0,
	) {
		const g = new BufferGeometry();
		g.setAttribute('position', new BufferAttribute(new Float32Array(FLYING * 9), 3));
		g.setAttribute('normal', new BufferAttribute(new Float32Array(FLYING * 9).map((_, i) => (i % 3 === 1 ? 1 : 0)), 3));
		g.setAttribute('uv', new BufferAttribute(new Float32Array(FLYING * 6), 2));
		const material = surface({ tint: 0x8c0808, glow: 0.2 });
		material.side = DoubleSide;
		this.mesh = new Mesh(g, material);
		this.mesh.frustumCulled = false;
		this.mesh.visible = false;
	}

	/** `way` is the way the blow travels. */
	start(at: Vector3, way: Vector3): void {
		const spread = () => (Math.random() - 0.5) * 2.4;
		for (let i = 0; i < DROPS; i++) this.drop(at, way.clone().multiplyScalar(0.5 + Math.random() * 2.5).add(new Vector3(spread(), spread() + 1, spread())), 0.01 + Math.random() ** 2 * 0.022);
	}

	private drop(at: Vector3, speed: Vector3, size: number): void {
		const d = this.drops[this.next++ % FLYING];
		d.at.copy(at);
		d.speed.copy(speed);
		d.size = size;
		d.left = 3;
	}

	/** Lets `v` go from `at`, in drops flying at `speed` and up to `wide` either way of it. */
	shed(at: Vector3, speed: Vector3, wide: number, v: number): void {
		if (v <= 0) return;
		const parts = Array.from({ length: Math.min(40, Math.ceil(v / DROP)) }, () => 0.3 + Math.random());
		const all = parts.reduce((a, b) => a + b);
		const spread = () => (Math.random() - 0.5) * 2 * wide;
		for (const p of parts) this.drop(at, speed.clone().add(new Vector3(spread(), spread(), spread())), halfOf((v * p) / all) / SPREADS);
	}

	update(dt: number): void {
		if (!this.drops.some((d) => d.left > 0)) return void (this.mesh.visible = false);
		this.mesh.visible = true;
		const p = this.mesh.geometry.getAttribute('position') as BufferAttribute;
		const to = new Vector3();
		this.drops.forEach((d, i) => {
			if (d.left > 0) {
				d.left -= dt;
				d.speed.y -= 9.8 * dt;
				to.copy(d.at).addScaledVector(d.speed, dt);
				const face = this.struck(d.at, to);
				if (face) {
					// Before it is laid, or one that cannot be would be tried again every frame.
					d.left = 0;
					const size = d.size * SPREADS;
					this.stains.add(face, d.speed, size, 1 - (face.normal.y > 0.5 ? this.caught(face.at, d.speed, size) : 0));
				}
				d.at.copy(to);
			}
			const s = d.left > 0 ? d.size : 0;
			const spin = d.left * 14 + i;
			for (let k = 0; k < 3; k++) {
				const a = spin + (k * Math.PI * 2) / 3;
				p.setXYZ(i * 3 + k, d.at.x + Math.cos(a) * s, d.at.y + Math.sin(a) * s, d.at.z + Math.sin(a + i) * s);
			}
		});
		p.needsUpdate = true;
	}

	dispose(): void {
		this.mesh.removeFromParent();
		this.mesh.geometry.dispose();
		(this.mesh.material as ShaderMaterial).dispose();
	}
}

/** A tip slower than this, in metres a second, keeps its blood, as does a blade that has had this many seconds to dry. */
const QUICK = 4;
const TACKY = 25;

/**
 * Throws blood off a blade as it goes from `a` to `b` in `dt`: more the faster it goes, along the way each part of it
 * was moving. `seen` says whether a point is on the holder's side of every wall.
 */
export function fling(renderer: WebGLRenderer, coat: Coat, a: { base: Vector3; tip: Vector3 }, b: { base: Vector3; tip: Vector3 }, dt: number, spray: Spray, seen: (at: Vector3) => boolean): void {
	const fast = dt > 0 ? a.tip.distanceTo(b.tip) / dt : 0;
	if (fast < QUICK || coat.load <= 0 || coat.age > TACKY) return;
	// A drop leaves whole, so a thin coat gives them up less often rather than smaller.
	const due = coat.load * (1 - Math.exp(-dt * fast * 0.35));
	const size = DROP * (0.06 + Math.random() * 0.26);
	for (let n = Math.floor(due / size + Math.random()); n > 0; n--) {
		const [k, t] = [0.35 + 0.65 * Math.sqrt(Math.random()), Math.random()];
		const [from, to] = [a, b].map((x) => x.base.clone().lerp(x.tip, k));
		const speed = to.clone().sub(from).multiplyScalar(0.6 / dt);
		const at = from.lerp(to, t);
		if (seen(at)) spray.shed(at, speed, 0.5, coat.take(renderer, size));
	}
}
