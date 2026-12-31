import { DataArrayTexture, DataTexture, DoubleSide, FloatType, InstancedBufferAttribute, InstancedBufferGeometry, BufferAttribute, LinearFilter, LinearMipmapLinearFilter, Mesh, RepeatWrapping, RedFormat, RGBAFormat, ShaderMaterial, Vector2, Vector3, type Camera, type Texture, type WebGLRenderer, type WebGLRenderTarget } from 'three';
import { Sighted } from './sighted';
import { RINGS, apart, bands, blade, blades, meadow, roots, spare } from './blades';
import { burns, finish, heavens, murk, shaded, sky, SPARED, wind, type Sun } from './day';
import { dice } from './dungeon';
import { Flora, NEARBY, rooted } from './flora';
import { BARED, SPOT, bare, bared, bloomed, type Bed } from './flowers';
import { lush } from './lush';
import { PEBBLES, pebble, pebbles } from './pebbles';
import { LAMPS, scene as shared } from './psx';
import { Reeds } from './reeds';
import { bled, splashed } from './spatter';
import { CELL, COUNT, FINE, centre, type Piece } from './valley';
import { RISES, WAYS, drawn, views } from './views';

/** How far about whoever looks anything small grows, and how far apart, in metres. */
const REACH = 46;
const EACH = SPOT;
/** Up to where a plant is two pictures crossed, in metres; beyond it is one, a little wider. The second is gone before that. */
const CROSSED = 12;
const CROSSES = [8, 11] as const;
/** In how many slices those beyond lie about whoever looks. Only those they face are drawn. */
const SLICES = 16;
const SLICE = (Math.PI * 2) / SLICES;
/** Past the last blades a card that turns to whoever looks has a whole strip of tufts on it: from where to where it comes and goes, how far apart cards are, how wide, and over how much of the edge of the fine ground they thin out, in metres; and how long those on ground just laid take to come, in seconds. */
const CLUMPS = { from: [38, 50], to: [84, 104], each: 1, wide: 1.9, edge: 24, comes: 2.5 } as const;
/** The picture of that strip, in texels. It goes round, and a card has a quarter of it. */
const STRIP = [256, 48] as const;
/** What there are painted pictures of, side by side, and the side of one, in texels: tufts, and one in seed. */
const SEED = 4;
export const PLANTS = SEED + 1;
const SIDE = 96;

type Color = readonly [number, number, number];
const [BLADE, STRAW]: Color[] = [[92, 100, 44], [142, 126, 68]];

/** Tufts from the side, each standing on the middle of its picture's lower edge. */
export function painted(): Uint8Array {
	const wide = SIDE * PLANTS;
	const data = new Uint8Array(wide * SIDE * 4);
	// What is empty has a leaf's colour too, or edges would darken far off.
	for (let i = 0; i < data.length; i += 4) data.set([80, 88, 40, 0], i);
	const random = dice(733);
	const some = () => random(4096) / 4095;
	const put = (pick: number, x: number, y: number, color: Color, k: number) => {
		const [i, j] = [Math.round(x), Math.round(y)];
		if (i < 1 || j < 0 || i >= SIDE - 1 || j >= SIDE - 1) return;
		data.set([...color.map((c) => Math.min(255, c * k)), 255], (j * wide + pick * SIDE + i) * 4);
	};
	/** A stalk or a blade from the ground up, and what goes at each step of it, from 0 to 1. */
	const stalk = (from: number, to: number, high: number, each: (x: number, y: number, t: number) => void) => {
		const steps = Math.ceil(high * 1.6 + Math.abs(to - from));
		for (let i = 0; i <= steps; i++) {
			const t = i / steps;
			each(from + (to - from) * t ** 1.8, high * (t - 0.18 * t ** 3 * Math.min(1, Math.abs(to - from) / high)), t);
		}
	};
	const middle = SIDE / 2;
	const tuft = (pick: number, blades: number, most: number) => {
		for (let n = 0; n < blades; n++) {
			const from = middle + (some() + some() - 1) * SIDE * 0.3;
			const high = most * (0.4 + some() * 0.6) * (1 - (Math.abs(from - middle) / SIDE) * 0.9);
			const to = from + (from - middle) * 0.5 + (some() - 0.5) * high * 0.75;
			const [color, bright, thick] = [some() < 0.14 ? STRAW : BLADE, 0.75 + some() * 0.45, 1 + some() * 1.4];
			stalk(from, Math.min(SIDE - 3, Math.max(3, to)), high, (x, y, t) => {
				for (let w = 0; w < thick * (1 - t * 0.75); w++) put(pick, x + w, y, color, bright * (0.5 + t * 0.75) * (w ? 0.86 : 1));
			});
		}
	};
	for (let pick = 0; pick < SEED; pick++) tuft(pick, 46, SIDE * (0.62 + pick * 0.1));
	tuft(SEED, 30, SIDE * 0.55);
	for (let n = 0; n < 11; n++) {
		const from = middle + (some() - 0.5) * SIDE * 0.35;
		stalk(from, from + (some() - 0.5) * 34, SIDE * (0.7 + some() * 0.26), (x, y, t) => {
			put(SEED, x, y, STRAW, 0.65 + t * 0.4);
			if (t > 0.74) put(SEED, x + (Math.round(t * 60) % 2 ? 1 : -1), y, STRAW, 0.8 + some() * 0.25);
		});
	}
	return data;
}

/** The finest ground's corners, for a shader: how high each is, how far from the road, and its span of the sun's path; then which way it faces and the fires' light there. */
const corners = (): DataArrayTexture => new DataArrayTexture(new Float32Array(COUNT * COUNT * 4 * 2), COUNT, COUNT, 2);

const AHEAD = new Vector3();
/** Whether a camera may see anything of a slice, however high or low that lies, if what stands in it is seen `out` metres past it and is no nearer than `from`. */
export function faces(slice: number, { matrixWorld, projectionMatrix }: Camera, out = 1.5, from = CROSSED): boolean {
	const { x, y, z } = AHEAD.setFromMatrixColumn(matrixWorld, 2).negate().normalize();
	const [side, up] = [1 / projectionMatrix.elements[0], 1 / projectionMatrix.elements[5]];
	// How far ahead, over the ground, the corners of the view go that go the least far.
	const least = Math.hypot(x, z) - up * Math.abs(y);
	if (least <= 0) return true;
	const off = Math.abs((slice + 0.5) * SLICE - Math.PI - Math.atan2(z, x)) % (Math.PI * 2);
	return Math.min(off, Math.PI * 2 - off) < Math.atan(side / least) + SLICE / 2 + Math.atan(out / from);
}

/** The spots of a grid between two distances, by slice. The nearest come first, as they hide the others. */
export function spots(each: number, from: number, to: number): [number, number][][] {
	const parts: [number, number][][] = Array.from({ length: SLICES }, () => []);
	const half = Math.ceil(to / each);
	for (let z = -half; z < half; z++)
		for (let x = -half; x < half; x++) {
			const far = Math.hypot(x, z) * each;
			if (far >= from && far < to) parts[Math.floor((Math.atan2(z, x) + Math.PI) / SLICE) % SLICES].push([x, z]);
		}
	for (const p of parts) p.sort((a, b) => Math.hypot(...a) - Math.hypot(...b));
	return parts;
}

/** A strip of many tufts from the side, as a far card has it. */
export function strip(): Uint8Array {
	const [wide, high] = STRIP;
	const data = new Uint8Array(wide * high * 4);
	for (let i = 0; i < data.length; i += 4) data.set([80, 88, 40, 0], i);
	const random = dice(911);
	const some = () => random(4096) / 4095;
	// Tufts of their own height, with the ground between some of them.
	const tufts = Array.from({ length: 11 }, (_, i) => ({ at: ((i + some() * 0.7) / 11) * wide, high: 0.4 + some() * 0.54, broad: 9 + some() * 9 }));
	for (let n = 0; n < 11 * 34; n++) {
		const tuft = tufts[n % 11];
		const off = some() + some() - 1;
		const from = tuft.at + off * tuft.broad;
		const tall = high * tuft.high * (0.5 + some() * 0.5) * (1 - Math.abs(off) * 0.45);
		const [lean, color, bright] = [(off + (some() - 0.5) * 0.8) * tall * 0.5, some() < 0.16 ? STRAW : BLADE, 0.7 + some() * 0.45];
		for (let y = 0; y < tall; y++) {
			const t = y / tall;
			for (let w = 0; w < 2 - t; w++) data.set([...color.map((c) => Math.min(255, c * bright * (0.5 + t * 0.75))), 255], (y * wide + ((Math.round(from + lean * t ** 1.8 + w) + wide) % wide)) * 4);
		}
	}
	return data;
}

/** Grass, flowers and ferns about whoever looks. A shader says what grows on each spot of a grid that goes along with them, so none of it is worked out here. */
export class Brush extends Sighted {
	readonly lie = corners();
	/** What grows where, as last worked out. */
	private meadow: WebGLRenderTarget | null = null;
	private readonly materials: ShaderMaterial[];
	/** What the CPU needs to find the flowers drawn, once the ground they grow on has been read back. */
	bed: Bed | null = null;
	/** The flowers near by. */
	readonly flora: Flora;
	/** When the ground was last laid anew. */
	private since = -Infinity;
	private was: { x: number; z: number } | null = null;
	private readonly far: ShaderMaterial;

	constructor(sun: Sun, crowns: Texture) {
		super();
		const cards = (turns: number) => {
			const [corner, index]: number[][] = [[], []];
			for (let turn = 0; turn < turns; turn++) {
				for (const [u, v] of [[0, 0], [1, 0], [1, 1], [0, 1]]) corner.push(u, v, turn);
				index.push(...[0, 1, 2, 0, 2, 3].map((i) => i + turn * 4));
			}
			return { corner, index };
		};
		const [plants, clumps] = ([[painted(), SIDE * PLANTS, SIDE], [strip(), ...STRIP]] as const).map(([data, wide, high], n) => {
			const picture = new DataTexture(data, wide, high, RGBAFormat);
			picture.magFilter = LinearFilter;
			picture.minFilter = LinearMipmapLinearFilter;
			picture.generateMipmaps = true;
			if (n) picture.wrapS = RepeatWrapping;
			picture.needsUpdate = true;
			return material(sun, crowns, picture, n > 0);
		});
		this.far = clumps;
		const rings = RINGS.map((ring) => blades(sun, crowns, ring));
		const stones = pebbles(sun, crowns);
		this.flora = new Flora(sun, crowns, plants.uniforms.uNearby);
		const reeds = new Reeds(sun, crowns);
		this.add(this.flora, reeds);
		this.materials = [plants, clumps, stones, ...rings, this.flora.material, reeds.material];
		this.lie.type = FloatType;
		this.lie.needsUpdate = true;
		for (const m of this.materials) m.uniforms.uLie.value = this.lie;
		const add = (part: [number, number][], stuff: ShaderMaterial, { corner, index }: ReturnType<typeof cards>, seen?: (camera: Camera) => boolean) => {
			const geometry = new InstancedBufferGeometry();
			geometry.setAttribute('position', new BufferAttribute(new Float32Array(corner), 3));
			geometry.setAttribute('aSpot', new InstancedBufferAttribute(new Float32Array(part.flat()), 2));
			geometry.setIndex(index);
			geometry.instanceCount = part.length;
			const mesh = new Mesh(geometry, stuff);
			mesh.frustumCulled = false;
			if (seen) this.put(mesh, seen);
			else this.add(mesh);
		};
		add(spots(EACH, 0, CROSSED).flat(), plants, cards(2), () => (picks(), true));
		spots(PEBBLES.each, 0, PEBBLES.reach).forEach((part, n) => add(part, stones, pebble(), (camera) => faces(n, camera, 1, 2)));
		spots(EACH, CROSSED, REACH).forEach((part, n) => add(part, plants, cards(1), (camera) => faces(n, camera)));
		const { each, from, to, wide } = CLUMPS;
		const least = from[0] - each * 3;
		spots(each, least, to[1] + each).forEach((part, n) => add(part, clumps, cards(1), (camera) => {
			clumps.uniforms.uCame.value = Math.min(1, (performance.now() - this.since) / 1000 / CLUMPS.comes);
			return faces(n, camera, wide / 2 + each * 2, least);
		}));
		RINGS.forEach(({ from, to, every, bends }, i) => {
			const [each, past, shape] = [apart(every), spare(every), blade(bends)];
			const cuts = bands(from, to, past);
			if (!from) add(spots(each, 0, cuts[0]).flat(), rings[i], shape);
			// The further off a slice begins the less of it is drawn out of sight.
			cuts.slice(1).forEach((end, b) => spots(each, cuts[b], end).forEach((part, n) => add(part, rings[i], shape, (camera) => lush.value > 0 && faces(n, camera, past + 0.6, cuts[b]))));
		});
	}

	/** Takes what it needs of a piece of the ground, if that is of the finest. */
	lies({ n, position, normal, kind }: Piece, near = centre, data = this.lie.image.data as Float32Array): void {
		if (position[3] - position[0] !== CELL) return;
		for (let i = 0; i < (n + 1) ** 2; i++) {
			const at = (Math.round((position[i * 3 + 2] - near.z + FINE) / CELL) * COUNT + Math.round((position[i * 3] - near.x + FINE) / CELL)) * 4;
			data.set([position[i * 3 + 1], kind[i * 4], kind[i * 4 + 1], kind[i * 4 + 2]], at);
			data.set([...normal.subarray(i * 3, i * 3 + 3), kind[i * 4 + 3]], at + COUNT * COUNT * 4);
		}
	}

	/** Has it grow, once all the ground is there. */
	grow(renderer: WebGLRenderer): void {
		this.lie.needsUpdate = true;
		if (!this.was) {
			const { uViews, uDrawn } = this.materials[0].uniforms;
			void this.flora.page.then((page) => drawn(renderer, this.flora.kinds, page)).then((all) => ([uViews.value, uDrawn.value] = [all, 1]));
		} else {
			this.far.uniforms.uWas.value.set(this.was.x, this.was.z);
			this.since = performance.now();
		}
		this.was = { ...centre };
		const { uCrowns } = this.materials[0].uniforms;
		this.meadow?.dispose();
		const target = (this.meadow = meadow(renderer, this.lie, uCrowns.value));
		for (const m of this.materials) Object.assign(m.uniforms, { uMeadow: { value: target.texture }, uGrown: { value: 1 } });
		const { width: side } = target;
		const data = new Uint8Array(side * side * 4);
		const murk = heavens.uMurk.value?.image as { data: Uint8Array; width: number } | undefined;
		if (murk)
			void renderer
				.readRenderTargetPixelsAsync(target, 0, 0, side, side, data)
				.then(() => void (this.bed = { murk: { data: murk.data, side: murk.width }, meadow: { data, side }, each: EACH, fine: FINE, edge: FINE - CELL, near: { ...centre } }))
				.then(() => this.flora.sown(this.bed!))
				.catch(() => {});
	}
}

/** Which spots are bare of the plant that grew there. */
const picked = new DataTexture(new Uint8Array(BARED ** 2), BARED, BARED, RedFormat);
let changes = 0;
/** Has the picture be of what is bare. */
function picks(): void {
	if (changes === bare.changes) return;
	changes = bare.changes;
	bared(picked.image.data as Uint8Array);
	picked.needsUpdate = true;
}

/** What single plants are drawn with, or cards with strips of them. */
const material = (sun: Sun, crowns: Texture, picture: Texture, clumps: boolean): ShaderMaterial =>
	new ShaderMaterial({
		side: DoubleSide,
		alphaToCoverage: true,
		...SPARED,
		uniforms: { ...heavens, ...sun.uniforms, uLie: { value: null }, uMeadow: { value: null }, uGrown: { value: 0 }, uLush: lush, uNearby: { value: 0 }, uBare: { value: picked }, uWas: { value: new Vector2() }, uCame: { value: 1 }, uPlants: { value: picture }, uViews: { value: null }, uDrawn: { value: 0 }, uCrowns: { value: crowns }, uLamps: shared.uLamps, uLampColors: shared.uLampColors, uBurns: { value: burns }, ...splashed },
		vertexShader: /* glsl */ `
precision highp sampler2DArray;
attribute vec2 aSpot;
uniform float uGrown;
uniform float uLush;
// Whether flowers near by are there as shapes of their own.
uniform float uNearby;
// Whether the pictures of those further off have been drawn.
uniform float uDrawn;
uniform sampler2D uBare;
// Where the ground was finest before, and how long ago, from 0 to 1.
uniform vec2 uWas;
uniform float uCame;
varying vec3 vAt;
varying vec2 vLie;
varying vec3 vLight;
// Of a flower: the same corner in the next picture, how far it has gone over into that, less than none for all else, and how much of it there is.
varying vec4 vNext;
${sky}
${shaded}
${murk}
${wind}
${roots}
${rooted}
${bled}
${clumps ? '' : bloomed + views}
void main() {
	// Where nothing grows.
	gl_Position = vec4(0.0, 0.0, 2.0, 1.0);
	vAt = vLight = vec3(0.0);
	vLie = vec2(0.0);
	vNext = vec4(0.0, 0.0, -1.0, 1.0);
	ivec2 spot = ivec2(aSpot) + ivec2(floor(cameraPosition.xz / ${(clumps ? CLUMPS.each : EACH).toFixed(2)}));
	vec4 own = chances(spot, 1u);
	vec2 at = (vec2(spot) + own.xy) * ${(clumps ? CLUMPS.each : EACH).toFixed(2)};
	vec2 off = at - cameraPosition.xz;
	float far = length(off);
	float size = uGrown;
	// They come and go by getting narrower, each at a distance of its own, as the blades do: never shorter, or they would be seen to grow.
	float thin = ${clumps ? `smoothstep(${CLUMPS.from.map((v) => v.toFixed(1)).join()}, far) * (1.0 - smoothstep(${CLUMPS.to.map((v) => v.toFixed(1)).join()}, far + own.z * 5.0))` : `1.0 - smoothstep(${(REACH * 0.62).toFixed(1)}, ${(REACH - 1).toFixed(1)}, far + own.z * 5.0)`};
${clumps ? `	// Those by the edge of the fine ground are thin, and come up slowly where it has just been laid.
	vec2 rim = ${(FINE - CELL).toFixed(1)} - vec2(max(abs(at.x - uNear.x), abs(at.y - uNear.y)), max(abs(at.x - uWas.x), abs(at.y - uWas.y)));
	rim = smoothstep(0.0, ${CLUMPS.edge.toFixed(1)}, rim);
	thin *= mix(min(rim.x, rim.y), rim.x, uCame);
` : ''}	if (size * thin <= 0.0 || max(abs(at.x - uNear.x), abs(at.y - uNear.y)) > ${(FINE - CELL).toFixed(1)}) return;
	vec4 lie = lies(at, 0);
	vec4 seen = projectionMatrix * viewMatrix * vec4(at.x, lie.x + 0.3, at.y, 1.0);
	if (seen.w < -1.2 || abs(seen.x) > seen.w + 1.6 || abs(seen.y) > seen.w + 1.6) return;
	vec4 faces = lies(at, 1);
	vec3 n = normalize(faces.xyz);

	// Bad ground, rank ground, its tint, and the crowns over it.
	vec4 grows = texture(uMeadow, (at - uNear + ${FINE.toFixed(1)}) / ${(FINE * 2).toFixed(1)});
	float bad = grows.r, rank = grows.g, under = grows.a;
	vec4 more = chances(spot, 2u);
	if (more.x < bad * 1.1) return;
	size *= 1.0 - bad * 0.6;

${clumps ? /* glsl */ `	if (more.z < under * 1.2) return;
	float plant = 0.0;
	vec2 wide = vec2(${CLUMPS.wide.toFixed(1)}, 0.46 * mix(0.7, 1.3, rank) * (0.7 + more.y * 0.6));
	// Each a little askew, or their feet would be lines across a slope.
	float askew = (own.w - 0.5) * 1.3;
	vec2 along = mat2(cos(askew), sin(askew), -sin(askew), cos(askew)) * vec2(-off.y, off.x) / far * (position.x - 0.5) * wide.x * thin;` : /* glsl */ `	int kind = grown(spot, at, more, rank, under);
	float plant = floor(own.w * 3.99);
	vec2 wide = vec2(0.62, 0.36) * mix(0.75, 1.35, rank) * (0.8 + more.y * 0.45);
	if (kind >= 0) {
		// One picture, turned to whoever looks, where the flower itself is too far off to be drawn.
		if (position.z > 0.5 || uDrawn < 0.5 || texelFetch(uBare, spot & ${BARED - 1}, 0).r > 0.5) return;
		vNext.w = mix(1.0, smoothstep(${NEARBY.picture.map((v) => v.toFixed(1)).join()}, far), uNearby);
		if (vNext.w <= 0.0) return;
	} else if (under > 0.45 && more.w < under * 0.85) return;
	else if (rank > 0.5 && more.w < 0.3) {
		plant = ${SEED.toFixed(1)};
		wide *= 1.2;
	}

	// Where blades grow there are no tufts of them.
	if (kind < 0) size *= 1.0 - uLush;
	if (size <= 0.0) return;
	float crossed = 1.0 - smoothstep(${CROSSES.map((v) => v.toFixed(1)).join()}, far);
	wide.x *= position.z > 0.5 ? crossed : 1.25 - 0.25 * crossed;
	if (wide.x <= 0.0) return;
	float turn = own.w * 37.0 + position.z * 1.5708;
	vec2 along = vec2(cos(turn), sin(turn)) * (position.x - 0.5) * wide.x * size * thin;
`}
	float up = position.y * wide.y * size - 0.02;
	// How free it is to sway, how fast and how far on it is in that, how far before its foot it is taken to be, and how much of it lies as the ground does.
	float free = position.y * position.y * wide.y * size;
	vec2 beats = vec2(3.1, own.w * 6.28);
	float high = position.y;
	float before = 0.0;
	float slopes = 1.0;
${clumps ? '' : /* glsl */ `	if (kind >= 0) {
		vec3 view = viewed(own.w * 37.0, -off, cameraPosition.y - lie.x, own.z);
		int row = kind * ${RISES.length} + int(view.x);
		vec4 strip = STRIPS[row];
		size *= 0.8 + more.y * 0.4;
		wide = spans(strip);
		along = vec2(-off.y, off.x) / max(far, 0.01) * (position.x - 0.5) * wide.x * size * thin;
		up = (FEET[row].x + position.y * wide.y) / RISES[int(view.x)] * size;
		float tall = max(0.0, up);
		high = min(1.0, tall * 1.6);
		// Between its corners it leans evenly, where the shape bends: this much is least wrong over all of it.
		free = tall * tall;
		beats = vec2(2.6, own.w * 37.0);
		// What grows out toward whoever looks is before the ground there, and not in it.
		before = (1.0 - position.y) * wide.x * 0.5 * size;
		slopes = FEET[row].y;
		vLie = paged(strip, view.y, position.xy);
		vNext.xyz = vec3(paged(strip, mod(view.y + 1.0, ${WAYS.toFixed(1)}), position.xy), view.z);
	}
`}	vec2 ahead = off / max(far, 0.01);
	vec3 to = vec3(at.x + along.x, lie.x - dot(n.xz, along) * slopes / n.y + up, at.y + along.y);
	float gust = gusts(at, 2.0);
	to.xz += free * (leans(gust) * 0.4 + (0.3 + gust) * (uWind.xy * 0.1 * sin(uNow * 1.3 + at.x * 0.35 + at.y * 0.2) + vec2(0.06, -0.08) * sin(uNow * beats.x + beats.y)));
	// It gives way to whoever walks in it.
	float trod = 1.0 - smoothstep(0.25, 0.85, far);
	to.xz += ahead * trod * position.y * wide.y * 0.7;
	to.y -= up * trod * 0.6;
	vAt = to;
	float over_ = mix(position.x, 1.0 - position.x, step(0.5, more.y));
	${clumps ? '' : 'if (vNext.z < 0.0) '}vLie = vec2(${clumps ? 'own.w + over_ * 0.25' : `(plant + over_) / ${PLANTS.toFixed(1)}`}, position.y);
	gl_Position = projectionMatrix * viewMatrix * vec4(to, 1.0);
	vec4 nearer = projectionMatrix * viewMatrix * vec4(to - vec3(ahead.x, 0.0, ahead.y) * before, 1.0);
	gl_Position.z = nearer.z / nearer.w * gl_Position.w;

	// Lit as the ground it stands on, so that it goes over into that far off.
	vec3 light = rooted(at, lie, faces, n, under, high, to);
	vec3 tint = mix(vec3(0.82, 0.95, 0.8), vec3(1.1, 1.02, 0.86), grows.b);
	vLight = light * tint * (${clumps ? '0.92 + own.z * 0.4) * vec3(0.92, 1.12, 0.86' : '0.9 + own.z * 0.2'});
${clumps ? '' : `	if (kind >= 0) vLight = light *= faced(normalize(cameraPosition - vec3(at.x, lie.x, at.y)), uKey);
`}	vec3 gore = bled(at, far);
	vLight = mix(vLight, light * vec3(1.35, 0.14, 0.14), smoothstep(0.08, 0.4, gore.y) * (${clumps ? '' : 'kind >= 0 ? 0.8 : '}0.6 + 0.4 * own.x));
}`,
		fragmentShader: /* glsl */ `
uniform sampler2D uPlants;
uniform sampler2D uViews;
varying vec3 vAt;
varying vec2 vLie;
varying vec3 vLight;
varying vec4 vNext;
${sky}
${finish}
/** How much of a pixel a plant covers. */
float covers(float a) {
	return clamp((a - 0.5) / max(fwidth(a), 1e-4) + 0.5, 0.0, 1.0);
}
void main() {
${clumps ? /* glsl */ `	// No edge is drawn sharp: blades thinner than a pixel are a share of it.
	vec4 plant = texture(uPlants, vLie);
	float cover = min(1.0, plant.a * 1.15) * smoothstep(0.0, 0.35, vLie.y);` : /* glsl */ `	vec2 size = vec2(${(SIDE * PLANTS).toFixed(1)}, ${SIDE.toFixed(1)});
	vec2 at = vLie * size;
	vec2 wide = max(fwidth(at), vec2(1e-4));
	vec2 seam = floor(at + 0.5);
	vec4 plant = textureGrad(uPlants, (seam + clamp((at - seam) / min(wide, vec2(1.0)), -0.5, 0.5)) / size, dFdx(vLie), dFdy(vLie));
	// Far off a texel is as much gap as blade; it counts as more, or all would thin out.
	float level = clamp(log2(max(wide.x, wide.y)), 0.0, 4.0);
	float a = plant.a * (1.0 + level * 0.3);
	float cover = covers(a);
	// Of two pictures that go over into each other each covers its share, so that neither is seen to jump.
	vec4 one = texture(uViews, vLie), other = texture(uViews, vNext.xy);
	vec2 shares = vec2(covers(one.a * 1.5), covers(other.a * 1.5)) * vec2(1.0 - vNext.z, vNext.z);
	if (vNext.z >= 0.0) {
		cover = (shares.x + shares.y) * vNext.w;
		plant.rgb = (one.rgb / max(one.a, 0.01) * shares.x + other.rgb / max(other.a, 0.01) * shares.y) / max(shares.x + shares.y, 0.01);
	}`}
	if (cover < 0.05) discard;
	vec3 gaze = vAt - cameraPosition;
	float far = length(gaze);
	// Little light comes down among blades. Far off all of one is a texel or two.
	float among = ${clumps ? 'mix(0.6, 0.98, smoothstep(0.1, 0.8, vLie.y))' : 'mix(mix(0.42, 1.08, smoothstep(0.0, 0.75, vLie.y)), 0.88, smoothstep(14.0, 34.0, far))'};
	${clumps ? '' : 'if (vNext.z >= 0.0) among = 1.0;'}
	vec3 color = hazy(graded(plant.rgb * vLight * among), gaze / far, far);
	gl_FragColor = vec4(few(color), cover);
}`,
	});
