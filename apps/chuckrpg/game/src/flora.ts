import { BufferAttribute, BufferGeometry, DataTexture, DoubleSide, DynamicDrawUsage, InstancedBufferAttribute, InstancedBufferGeometry, LinearFilter, LinearMipmapLinearFilter, Mesh, RGBAFormat, ShaderMaterial, Vector3, type Camera, type Texture } from 'three';
import { Sighted } from './sighted';
import { roots } from './blades';
import { BASE, burns, EDGE, finish, heavens, murk, shaded, sky, SPARED, STILL, wind, type Sun } from './day';
import { KINDS, bare, bloom, type Bed, type Bloom } from './flowers';
import { missed } from './missing';
import { file } from './files';
import { named, whole } from './forage';
import { LAMPS, scene as shared } from './psx';
import { bled as gore, splashed } from './spatter';
import { CROWNS, FINE } from './valley';

/** The page all their shapes share, in texels. */
const PAGE = [1280, 256] as const;
/** Between which distances a flower's picture comes, and then its shape goes, in metres: one is always whole. */
export const NEARBY = { picture: [8.5, 10], shape: [10, 11.5] } as const;
/** The most flowers of a kind that are drawn near by, and the most spots that are looked at in one frame. */
const MOST = 950;
const SPOTS = 500;

/** Whether flowers give way to whoever walks in them, 0 to 1: not to one who has got down to pick them. */
export const treads = { value: 1 };

/** A picture's texels, its lowest row first. */
function read(url: string, use: (data: Uint8Array, wide: number, high: number) => void): void {
	if (typeof Image === 'undefined') return;
	const picture = new Image();
	picture.onload = () => {
		const canvas = document.createElement('canvas');
		const { width, height } = Object.assign(canvas, { width: picture.width, height: picture.height });
		const g = canvas.getContext('2d', { willReadFrequently: true })!;
		g.drawImage(picture, 0, 0);
		const from = g.getImageData(0, 0, width, height).data;
		const data = new Uint8Array(from.length);
		for (let y = 0; y < height; y++) data.set(from.subarray(y * width * 4, (y + 1) * width * 4), (height - 1 - y) * width * 4);
		use(data, width, height);
	};
	picture.onerror = () => void missed(url);
	picture.src = url;
}

/** What is cut away takes the colour of what is by it, or edges would darken far off. */
function bled(data: Uint8Array, wide: number, high: number): void {
	for (let turn = 0; turn < 6; turn++) {
		const was = data.slice();
		for (let i = 0; i < wide * high; i++) {
			if (was[i * 4 + 3] || was[i * 4] + was[i * 4 + 1] + was[i * 4 + 2]) continue;
			const by = [i - 1, i + 1, i - wide, i + wide].find((j) => j >= 0 && j < wide * high && was[j * 4] + was[j * 4 + 1] + was[j * 4 + 2]);
			if (by !== undefined) data.set(was.subarray(by * 4, by * 4 + 3), i * 4);
		}
	}
}

/** What light comes to a plant that stands on the ground: as much as comes to its root, so that it goes over into the ground far off, and lamps' as they are near it. */
export const rooted = /* glsl */ `
uniform sampler2D uCrowns;
uniform float uAngle;
uniform vec3 uSunlight;
uniform vec3 uSkylight;
uniform vec3 uBurns;
uniform vec4 uLamps[${LAMPS}];
uniform vec3 uLampColors[${LAMPS}];
vec3 rooted(vec2 at, vec4 lie, vec4 faces, vec3 n, float under, float up, vec3 to) {
	vec3 root = vec3(at.x, lie.x + 0.06, at.y);
	float over = smoothstep(lie.z - ${EDGE}, lie.z + ${EDGE}, uAngle) * (1.0 - smoothstep(lie.w - ${EDGE}, lie.w + ${EDGE}, uAngle));
	float sunny = 0.0;
	if (over > 0.0) {
		float crowned = texture(uCrowns, (at - uNear + uKey.xz / max(uKey.y, 0.12) * ${CROWNS.high.toFixed(1)}) / ${(CROWNS.out * 2).toFixed(1)} + 0.5).r;
		sunny = min(over, shaded(root, 1.0 - 0.8 * crowned, 1.6)) * mix(max(0.0, dot(n, uKey)), 0.8, up * 0.3);
		sunny *= 1.0 - 0.72 * heap(at / ${BASE.toFixed(1)} + uKey.xz / max(uKey.y, 0.14) * 1.2);
	}
	vec3 light = uSkylight * (0.62 + 0.38 * n.y) * (1.0 - 0.15 * under) + uSunlight * 1.12 * sunny + uBurns * faces.w;
	for (int i = ${STILL}; i < ${LAMPS}; i++) {
		vec3 by = uLamps[i].xyz - to;
		float near = max(0.0, 1.0 - length(by) / max(uLamps[i].w, 0.001));
		light += uLampColors[i] * near * near * (0.6 + 0.4 * max(0.0, dot(n, normalize(by))));
	}
	return light;
}`;

const material = (sun: Sun, crowns: Texture, page: Texture): ShaderMaterial =>
	new ShaderMaterial({
		side: DoubleSide,
		alphaToCoverage: true,
		...SPARED,
		uniforms: { ...heavens, ...sun.uniforms, uLie: { value: null }, uMeadow: { value: null }, uGrown: { value: 0 }, uTreads: treads, uPage: { value: page }, uCrowns: { value: crowns }, uLamps: shared.uLamps, uLampColors: shared.uLampColors, uBurns: { value: burns }, ...splashed },
		vertexShader: /* glsl */ `
precision highp sampler2DArray;
// Where it stands, its turn and its size, less than none for one picked bare.
attribute vec4 aBloom;
attribute float aOut;
attribute float aFruit;
varying float vOut;
varying float vThere;
uniform float uGrown;
uniform float uTreads;
varying vec3 vAt;
varying vec3 vFace;
centroid varying vec2 vLie;
varying vec3 vLight;
varying float vUp;
${sky}
${shaded}
${murk}
${wind}
${roots}
${rooted}
${gore}
void main() {
	vec2 at = aBloom.xy;
	vec2 off = at - cameraPosition.xz;
	float far = length(off);
	vThere = uGrown * (1.0 - smoothstep(${NEARBY.shape.map((v) => v.toFixed(1)).join()}, far));
	gl_Position = vec4(0.0, 0.0, 2.0, 1.0);
	vAt = vFace = vLight = vec3(0.0);
	vLie = vec2(0.0);
	vUp = 0.0;
	vOut = 1.0;
	if (vThere <= 0.0 || (aBloom.w < 0.0 && aFruit > 0.5)) return;
	float size = abs(aBloom.w);
	vec4 lie = lies(at, 0);
	vec4 seen = projectionMatrix * viewMatrix * vec4(at.x, lie.x + 0.3, at.y, 1.0);
	if (seen.w < -1.2 || abs(seen.x) > seen.w + 1.6 || abs(seen.y) > seen.w + 1.6) return;
	vec4 faces = lies(at, 1);
	vec3 n = normalize(faces.xyz);
	float under = texture(uMeadow, (at - uNear + ${FINE.toFixed(1)}) / ${(FINE * 2).toFixed(1)}).a;
	float c = cos(aBloom.z), s = sin(aBloom.z);
	mat2 turn = mat2(c, s, -s, c);
	vec3 to = vec3(turn * position.xz, position.y).xzy * size;
	to += vec3(at.x, lie.x - dot(n.xz, to.xz) / n.y * (1.0 - min(1.0, position.y * 3.0)), at.y);
	float high = position.y * size;
	float gust = gusts(at, 2.0);
	to.xz += high * high * 1.5 * (leans(gust) * 0.4 + (0.3 + gust) * (uWind.xy * 0.1 * sin(uNow * 1.3 + at.x * 0.35 + at.y * 0.2) + vec2(0.06, -0.08) * sin(uNow * 2.6 + aBloom.z + position.x * 9.0)));
	// It gives way to whoever walks in it.
	float trod = uTreads * (1.0 - smoothstep(0.25, 0.85, far));
	to.xz += off / max(far, 0.01) * trod * high * 0.7;
	to.y -= high * trod * 0.6;
	vAt = to;
	vFace = vec3(turn * normal.xz, normal.y).xzy;
	vLie = uv;
	vUp = high;
	vOut = aOut;
	vLight = rooted(at, lie, faces, n, under, min(1.0, high * 1.6), to);
	vLight = mix(vLight, vLight * vec3(1.35, 0.14, 0.14), smoothstep(0.08, 0.4, bled(at, far).y) * 0.8);
	gl_Position = projectionMatrix * viewMatrix * vec4(to, 1.0);
}`,
		fragmentShader: /* glsl */ `
uniform sampler2D uPage;
varying vec3 vAt;
varying vec3 vFace;
centroid varying vec2 vLie;
varying vec3 vLight;
varying float vUp;
varying float vOut;
varying float vThere;
${sky}
${finish}
void main() {
	const vec2 SIZE = vec2(${PAGE.map((v) => v.toFixed(1)).join()});
	vec3 gaze = vAt - cameraPosition;
	float far = length(gaze);
	// Some way off stems and petals are thinner than a pixel: they are read as finely as their pictures were drawn, and count for more, or they would be lost.
	float off = smoothstep(4.0, 9.0, far);
	float fine = mix(1.0, 0.5, off);
	vec2 at = vLie * SIZE;
	vec2 wide = max(fwidth(at), vec2(1e-4));
	vec2 seam = floor(at + 0.5);
	vec4 page = textureGrad(uPage, (seam + clamp((at - seam) / min(wide, vec2(1.0)), -0.5, 0.5)) / SIZE, dFdx(vLie) * fine, dFdy(vLie) * fine);
	float a = page.a * mix(1.0, 1.5, off);
	float cover = clamp((a - 0.5) / max(fwidth(a), 1e-4) + 0.5, 0.0, 1.0) * vThere;
	if (cover < 0.05) discard;
	vec3 n = normalize(vFace) * (gl_FrontFacing ? 1.0 : -1.0);
	// Petals are thin: the side away from the sun is lit through.
	float facing = 0.86 + 0.26 * max(dot(n, uKey), -0.45 * dot(n, uKey)) + 0.08 * n.y;
	float among = mix(0.45, 1.08, smoothstep(0.0, 0.4, vUp));
	gl_FragColor = vec4(few(hazy(graded(page.rgb * vLight * facing * among * mix(0.35, 1.0, vOut * vOut)), gaze / far, far)), cover);
}`,
	});

/** A kind's shape, for as many of it as there are. */
function shape({ dense, fruit = [], at, uv, index }: (typeof KINDS)[number]): InstancedBufferGeometry {
	const one = new BufferGeometry();
	one.setAttribute('position', new BufferAttribute(Float32Array.from(at, (v) => v / 1000), 3));
	one.setIndex(index);
	one.computeVertexNormals();
	const place = one.getAttribute('position');
	one.computeBoundingBox();
	const { min, max } = one.boundingBox!;
	const [middle, half] = [min.clone().add(max).setY(max.y * 0.7).multiply(new Vector3(0.5, 1, 0.5)), max.clone().sub(min).multiply(new Vector3(0.5, 0.5, 0.5))];
	// How far out in it a corner is.
	const out = Float32Array.from({ length: place.count }, (_, i) => (dense ? Math.min(1, new Vector3().fromBufferAttribute(place, i).sub(middle).divide(half).length()) : 1));
	const g = new InstancedBufferGeometry();
	for (const name of ['position', 'normal']) g.setAttribute(name, one.getAttribute(name));
	g.setAttribute('aOut', new BufferAttribute(out, 1));
	const ripe = new Float32Array(place.count);
	for (const i of fruit) ripe[i] = 1;
	g.setAttribute('aFruit', new BufferAttribute(ripe, 1));
	g.setAttribute('uv', new BufferAttribute(Float32Array.from(uv, (v, i) => (i % 2 ? 1 - v / 4096 : v / 4096)), 2));
	g.setAttribute('aBloom', new InstancedBufferAttribute(new Float32Array(MOST * 4), 4).setUsage(DynamicDrawUsage));
	g.setIndex(one.getIndex());
	g.instanceCount = 0;
	return g;
}

/** A page of pictures as plants wear it, once it has come. */
export const paged = (url: string, use: (page: DataTexture) => void): void =>
	read(url, (data, wide, high) => {
		bled(data, wide, high);
		const full = new DataTexture(data, wide, high, RGBAFormat);
		full.magFilter = LinearFilter;
		full.minFilter = LinearMipmapLinearFilter;
		full.generateMipmaps = true;
		full.needsUpdate = true;
		use(full);
	});

/** The spots of the grid about one, the nearest first. */
export function about(reach: number): [number, number][] {
	const all: [number, number][] = [];
	for (let z = -reach; z <= reach; z++) for (let x = -reach; x <= reach; x++) if (Math.hypot(x, z) <= reach) all.push([x, z]);
	return all.sort((a, b) => Math.hypot(...a) - Math.hypot(...b));
}

/** The flowers near whoever looks, as shapes of their own where the brush would draw their pictures. */
export class Flora extends Sighted {
	readonly material: ShaderMaterial;
	readonly kinds: InstancedBufferGeometry[];
	/** The page they all wear, once it has come. */
	readonly page: Promise<Texture>;
	private bed: Bed | null = null;
	/** What grows on each spot that was looked at, and in which bed. */
	private readonly found = new Map<number, { bed: Bed; bloom: Bloom | null }>();
	private spots: [number, number][] = [];
	private next = 0;
	private cell = [Infinity, Infinity];
	private changes = 0;
	private picked: ReadonlyMap<string, unknown> = new Map();

	/** `there` becomes 1 once these are drawn. */
	constructor(sun: Sun, crowns: Texture, private readonly there: { value: number }) {
		super();
		const page = new DataTexture(new Uint8Array(4), 1, 1, RGBAFormat);
		page.needsUpdate = true;
		this.material = material(sun, crowns, page);
		this.page = new Promise((come) => paged(file('textures/flowers.png'), (page) => come((this.material.uniforms.uPage.value = page))));
		this.kinds = KINDS.map((kind) => {
			const g = shape(kind);
			const mesh = new Mesh(g, this.material);
			mesh.frustumCulled = false;
			this.put(mesh, () => g.instanceCount > 0);
			return g;
		});
	}

	override update(camera: Camera): void {
		const { elements } = camera.matrixWorld;
		this.tend(elements[12], elements[14]);
		super.update(camera);
	}

	sown(bed: Bed): void {
		this.bed = bed;
		this.spots = about(Math.ceil(NEARBY.shape[1] / bed.each) + 2);
		this.next = 0;
	}

	/** Which spots were picked bare, whenever there are others. */
	bare(picked: ReadonlyMap<string, unknown>): void {
		this.picked = picked;
		this.next = 0;
	}

	/** Has those about a place be there, a few spots each frame. */
	private tend(x: number, z: number): void {
		const { bed, found, spots } = this;
		if (!bed) return;
		if (this.changes !== bare.changes) {
			this.changes = bare.changes;
			found.clear();
			this.next = 0;
		}
		const cell = [Math.floor(x / bed.each), Math.floor(z / bed.each)];
		if (cell[0] !== this.cell[0] || cell[1] !== this.cell[1]) [this.cell, this.next] = [cell, 0];
		if (this.next >= spots.length) return;
		const key = ([a, b]: [number, number]) => (cell[0] + a + 32768) * 65536 + cell[1] + b + 32768;
		for (let looked = 0; this.next < spots.length && looked < SPOTS; this.next++) {
			const spot = spots[this.next];
			if (found.get(key(spot))?.bed === bed) continue;
			found.set(key(spot), { bed, bloom: bloom(bed, cell[0] + spot[0], cell[1] + spot[1]) });
			looked++;
		}
		if (this.next < spots.length) return;
		const counts = this.kinds.map(() => 0);
		const kept = new Set<number>();
		for (const spot of spots) {
			const id = key(spot);
			kept.add(id);
			const f = found.get(id)?.bloom;
			if (!f || counts[f.kind] >= MOST) continue;
			const gone = this.picked.has(named(cell[0] + spot[0], cell[1] + spot[1]));
			if (gone && whole(f.kind)) continue;
			(this.kinds[f.kind].getAttribute('aBloom') as InstancedBufferAttribute).setXYZW(counts[f.kind]++, f.x, f.z, f.turn, gone ? -f.size : f.size);
		}
		if (found.size > spots.length * 2) for (const id of found.keys()) if (!kept.has(id)) found.delete(id);
		for (const g of this.kinds) g.getAttribute('aBloom').needsUpdate = true;
		counts.forEach((n, k) => (this.kinds[k].instanceCount = n));
		this.there.value = 1;
	}
}
