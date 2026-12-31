import { BufferGeometry, DataArrayTexture, DataTexture, DoubleSide, Frustum, InstancedBufferAttribute, InstancedMesh, LinearFilter, LinearMipmapLinearFilter, LOD, Matrix4, NormalBlending, RepeatWrapping, RGBAFormat, ShaderMaterial, Sphere, Vector3, type Camera } from 'three';
import { ABOUT, BASE, CUTS, EDGE, finish, heavens, murk, shaded, sky, SPARED, wind, type Sun } from './day';
import { dice } from './dungeon';
import { AUTUMN, SUMMER, TURNS, ramp } from './leafage';
import { LAMPS, hearths, scene as shared } from './psx';
import { BRANCHES, LOGS } from './logs';
import { BARK, DETAILS, KINDS, PICKS, PICTURES, TWIGS, solid, shape, type Shape } from './tree';
import { roots } from './blades';
import { CELL, FINE, REACHES, TALL, type Tree } from './valley';
import { named } from './felling';
import { file } from './files';
import { missed } from './missing';

/** How far off each detail ends, in metres. */
const ENDS = [120, Infinity];
/** How wide a crown may be from its middle, and how high that is, in metres. */
const CROWN = { wide: 10 * TALL, high: 7 * TALL };
/** How far someone goes before it is looked at again which tree is near, in metres. */
const STRIDE = 1.5;
/** How far short of its reach a tree starts to go over into the colour of the ground, in metres. */
const GONE = 60;
/** Over how far off, square about the player, a tree goes down to the ground at its coarsest: inside it the ground is always at its finest. */
const SINKS = [80, 120];
const reach = (t: Tree): number => {
	if (t.kind >= KINDS.length + LOGS.length) return REACHES.branches;
	return t.kind >= KINDS.length || KINDS[t.kind].build === 'bush' ? REACHES.bushes : REACHES.trees;
};
/** The side of one spray's picture, in texels. */
const SPRAY = 160;


/** How many leaves a spray has, and how long one is, in texels. */
const LEAVES = 120;
const LEAF = [11, 17];
/** The same for a bush's twig, whose leaves are smaller: from its foot to its tip, how many pairs it has, and on each of its shoots. */
const TWIG = { leaf: [20, 29], pairs: 10, shoots: 6, each: 3 } as const;

/** Sprays of leaves on their twigs, then a bush's twigs from foot to tip: how light each texel is, which way it faces as two numbers, and whether anything is there. */
export function painted(): DataTexture {
	const wide = SPRAY * PICTURES;
	const data = new Uint8Array(wide * SPRAY * 4);
	const random = dice(417);
	const some = () => random(4096) / 4095;
	const middle = SPRAY / 2;
	/** One leaf, its middle at a place: which way it points, how long and broad it is, how it hangs and how light it is. */
	const leaf = (pick: number, x: number, y: number, lean: number, long: number, broad: number, tilt: number[], tone: number) => {
		const [c, s] = [Math.cos(lean), Math.sin(lean)];
		const each = (by: number, put: (i: number, a: number, b: number) => void) => {
			for (let a = -0.5 * long - by; a <= 0.5 * long + by; a += 0.5)
				for (let b = -broad - by; b <= broad + by; b += 0.5) {
					const along = a / (long + by * 2) + 0.5;
					// Widest a third of the way along, and drawn out to a point.
					const half = (broad + by) * Math.sin(Math.PI * Math.max(0, along) ** 0.7) ** 0.85;
					if (!(Math.abs(b) <= half)) continue;
					const i = at(pick, x + a * c - b * s, y + a * s + b * c);
					if (i >= 0) put(i, along, b / Math.max(half, 0.001));
				}
		};
		// What it lies over is in its shade.
		const shaded = new Set<number>();
		each(1.6, (i) => {
			if (data[i + 3] && !shaded.has(i)) data[i] *= 0.6;
			shaded.add(i);
		});
		each(0, (i, along, b) => {
			const rib = Math.abs(b) < 0.14 ? 0.12 : 0;
			const vein = Math.abs(((along * 5 + Math.abs(b) * 0.9) % 1) - 0.5) < 0.12 ? -0.05 : 0;
			const fold = (b > 0 ? 1 : -1) * 0.34;
			const faces = [tilt[0] - s * fold, tilt[1] + c * fold];
			data.set([Math.max(0.02, Math.min(1, tone + rib + vein + (0.5 - along) * 0.1)) * 255, ...faces.map((v) => Math.max(0, Math.min(1, 0.5 + v * 0.5)) * 255), 255], i);
		});
	};
	const at = (pick: number, x: number, y: number) => {
		const [i, j] = [Math.round(x), Math.round(y)];
		return i < 1 || j < 1 || i >= SPRAY - 1 || j >= SPRAY - 1 ? -1 : (j * wide + pick * SPRAY + i) * 4;
	};
	for (let pick = 0; pick < PICKS; pick++) {
		const lobes = [some() * 6, some() * 6];
		// From the rim inward, so that those within lie on top.
		for (let n = 0; n < LEAVES; n++) {
			const out = Math.sqrt(1 - n / LEAVES);
			const turn = n * 2.399963 + some() * 0.7;
			const rim = SPRAY * 0.38 * (1 + 0.2 * Math.sin(turn * 3 + lobes[0]) + 0.13 * Math.sin(turn * 5 + lobes[1]));
			const [x, y] = [middle + Math.cos(turn) * out * rim, middle + Math.sin(turn) * out * rim];
			const lean = turn + (some() - 0.5) * 2.2;
			const long = LEAF[0] + some() * (LEAF[1] - LEAF[0]);
			const broad = long * (0.3 + some() * 0.12);
			// Each hangs its own way, those on the rim away from the middle.
			const tilt = [Math.cos(lean) * out * 0.45 + (some() - 0.5) * 0.9, Math.sin(lean) * out * 0.45 + (some() - 0.5) * 0.9];
			leaf(pick, x, y, lean, long, broad, tilt, 0.42 + some() * 0.4 + (1 - out) * 0.1);
		}
	}
	for (let pick = PICKS; pick < PICKS + TWIGS; pick++) {
		const bend = (some() - 0.5) * 26;
		const [least, most] = TWIG.leaf;
		const spine = (t: number) => [middle + bend * Math.sin(t * 2.6), 2 + t * (SPRAY - 22)];
		const wood = (from: number[], to: number[], thick: number) => {
			const steps = Math.ceil(Math.hypot(to[0] - from[0], to[1] - from[1]) * 2);
			for (let k = 0; k <= steps; k++)
				for (let w = -thick / 2; w <= thick / 2; w += 0.5) {
					const i = at(pick, from[0] + ((to[0] - from[0]) * k) / steps + w, from[1] + ((to[1] - from[1]) * k) / steps);
					if (i >= 0) data.set([(0.16 + (w > 0 ? 0.08 : 0)) * 255, 128 + w * 30, 128, 255], i);
				}
		};
		/** A leaf that comes out at a place to one side of what grows `up` there. */
		const sprout = (x: number, y: number, up: number, side: number, size: number, tone: number) => {
			const lean = up - side * (0.75 + some() * 0.45);
			const long = (least + some() * (most - least)) * size;
			const tilt = [Math.cos(lean) * 0.35 + (some() - 0.5) * 0.7, Math.sin(lean) * 0.35 + (some() - 0.5) * 0.7];
			leaf(pick, x + Math.cos(lean) * long * 0.5, y + Math.sin(lean) * long * 0.5, lean, long, long * (0.29 + some() * 0.09), tilt, tone + some() * 0.3);
		};
		// Its shoots first, so that they lie under its own leaves.
		for (let n = 0; n < TWIG.shoots; n++) {
			const side = n % 2 ? 1 : -1;
			const t = 0.1 + (n / TWIG.shoots) * 0.62;
			const [x, y] = spine(t);
			const up = Math.PI / 2 - side * (0.75 + some() * 0.3);
			const long = SPRAY * (0.44 - t * 0.22) * (0.85 + some() * 0.3);
			wood([x, y], [x + Math.cos(up) * long, y + Math.sin(up) * long], 1);
			for (let k = 0; k < TWIG.each * 2; k++) {
				const a = 0.25 + (Math.floor(k / 2) / TWIG.each) * 0.75;
				sprout(x + Math.cos(up) * long * a, y + Math.sin(up) * long * a, up, k % 2 ? 1 : -1, 0.95 - a * 0.25, 0.36 + a * 0.16);
			}
			leaf(pick, x + Math.cos(up) * long * 1.08, y + Math.sin(up) * long * 1.08, up, most * 0.75, most * 0.24, [Math.cos(up) * 0.4, 0.3], 0.62);
		}
		for (let k = 0; k < 30; k++) wood(spine(k / 30), spine((k + 1) / 30), 2.4 - k * 0.05);
		for (let n = 0; n < TWIG.pairs * 2; n++) {
			const t = 0.12 + (Math.floor(n / 2) / TWIG.pairs) * 0.84;
			const [x, y] = spine(t);
			sprout(x, y, Math.PI / 2, n % 2 ? 1 : -1, 1.05 - t * 0.35, 0.44 + t * 0.2);
		}
		const [x, y] = spine(1);
		leaf(pick, x, y + 6, Math.PI / 2, most * 0.8, most * 0.25, [0, 0.4], 0.75);
	}
	// A pine's frond: shoots off either side of its stem, shorter toward its tip, all of them thick with needles.
	for (let pick = PICKS + TWIGS; pick < PICTURES; pick++) {
		const stroke = (x: number, y: number, turn: number, long: number, tone: number, tilt: number) => {
			for (let a = 0; a <= long; a += 0.5) {
				const i = at(pick, x + Math.cos(turn) * a, y + Math.sin(turn) * a);
				if (i >= 0) data.set([Math.min(1, tone + (a / long) * 0.26) * 255, (0.5 + Math.cos(turn) * 0.3) * 255, (0.5 + tilt * 0.4) * 255, 255], i);
			}
		};
		const needled = (x: number, y: number, turn: number, long: number, tone: number) => {
			for (let a = 0; a < long; a += 1.1)
				for (const side of [-1, 1]) stroke(x + Math.cos(turn) * a, y + Math.sin(turn) * a, turn + side * (0.65 + some() * 0.5), (6 + some() * 5) * (1 - (a / long) * 0.4), tone + some() * 0.26, some() - 0.5);
			for (let k = -1; k <= 1; k++) stroke(x + Math.cos(turn) * long, y + Math.sin(turn) * long, turn + k * 0.35, 7, tone + 0.25, 0);
			stroke(x, y, turn, long, 0.12, 0);
		};
		const shoots = 15;
		for (let n = 0; n < shoots * 2; n++) {
			const t = 0.03 + (Math.floor(n / 2) / shoots) * 0.86;
			const side = n % 2 ? 1 : -1;
			needled(middle, 2 + t * (SPRAY - 16), Math.PI / 2 - side * (0.95 + some() * 0.25), SPRAY * 0.45 * (1 - t) ** 0.7 * (0.75 + some() * 0.35) + 5, 0.3 + some() * 0.14);
		}
		needled(middle, 2, Math.PI / 2, SPRAY - 16, 0.4);
	}
	const texture = new DataTexture(data, wide, SPRAY, RGBAFormat);
	texture.magFilter = LinearFilter;
	texture.minFilter = LinearMipmapLinearFilter;
	texture.generateMipmaps = true;
	texture.needsUpdate = true;
	return texture;
}

/** The side of a picture of bark, in texels, how many there are, and how deep its furrows are, in metres. */
const SIDE = 256;
const BARKS = 2;
const DEEP = 0.035;

/** Bark as it is in textures/bark.png: each kind's colours and height, then which way it faces. It is plain until that has come. */
function barks(): DataArrayTexture {
	const data = new Uint8Array(SIDE * SIDE * 4 * BARKS * 2).fill(128);
	const texture = new DataArrayTexture(data, SIDE, SIDE, BARKS * 2);
	texture.wrapS = texture.wrapT = RepeatWrapping;
	texture.magFilter = LinearFilter;
	texture.minFilter = LinearMipmapLinearFilter;
	texture.generateMipmaps = true;
	texture.anisotropy = 4;
	texture.needsUpdate = true;
	if (typeof Image === 'undefined') return texture;
	const picture = new Image();
	picture.onload = () => {
		const canvas = document.createElement('canvas');
		[canvas.width, canvas.height] = [SIDE * BARKS, SIDE * 2];
		const g = canvas.getContext('2d', { willReadFrequently: true })!;
		g.drawImage(picture, 0, 0);
		for (let n = 0; n < BARKS; n++) {
			const [color, high] = [0, SIDE].map((y) => g.getImageData(n * SIDE, y, SIDE, SIDE).data);
			const height = (x: number, y: number) => high[((y & (SIDE - 1)) * SIDE + (x & (SIDE - 1))) * 4] / 255;
			const [own, faces] = [n, BARKS + n].map((layer) => layer * SIDE * SIDE * 4);
			const steep = (DEEP * SIDE) / BARK / 2;
			for (let i = 0; i < SIDE * SIDE; i++) {
				const [x, y] = [i % SIDE, Math.floor(i / SIDE)];
				data.set([color[i * 4], color[i * 4 + 1], color[i * 4 + 2], high[i * 4]], own + i * 4);
				const [dx, dy] = [(height(x - 1, y) - height(x + 1, y)) * steep, (height(x, y - 1) - height(x, y + 1)) * steep];
				const long = Math.hypot(dx, dy, 1);
				data.set([127.5 + (dx / long) * 127.5, 127.5 + (dy / long) * 127.5, high[i * 4], 255], faces + i * 4);
			}
		}
		texture.needsUpdate = true;
	};
	picture.onerror = () => void missed(picture.src);
	picture.src = file('textures/bark.png');
	return texture;
}

/** What throws the shadow of a tree: its leaves let the sun by between them. */
const cut = (sprays: DataTexture): ShaderMaterial =>
	new ShaderMaterial({
		side: DoubleSide,
		colorWrite: false,
		uniforms: { uSprays: { value: sprays } },
		vertexShader: 'varying vec2 vLie;\nvoid main() { vLie = uv; gl_Position = projectionMatrix * viewMatrix * instanceMatrix * vec4(position, 1.0); }',
		fragmentShader: 'uniform sampler2D uSprays;\nvarying vec2 vLie;\nvoid main() { if (vLie.x > -50.0 && texture(uSprays, vLie).a < 0.5) discard; gl_FragColor = vec4(1.0); }',
	});

function material(sprays: DataTexture, sun: Sun): ShaderMaterial {
	return new ShaderMaterial({
		side: DoubleSide,
		alphaToCoverage: true,
		...SPARED,
		uniforms: { ...heavens, ...sun.uniforms, uLie: { value: null }, uRooted: { value: 0 }, uSprays: { value: sprays }, uBarks: { value: barks() }, uLamps: shared.uLamps, uLampColors: shared.uLampColors, uHearths: shared.uHearths, uHearthCount: shared.uHearthCount, uHearthLight: shared.uHearthLight },
		vertexShader: /* glsl */ `
attribute vec3 aGrain;
// Where on its path the sun comes to it and leaves it, how far its leaves have turned, and a number of its own.
attribute vec4 aTree;
// From and to how far off it is drawn at this detail, how far its reach is, and how far it goes down where the ground is coarse.
attribute vec4 aShows;
uniform float uNow;
uniform float uRooted;
precision highp sampler2DArray;
${murk}
${wind}
${roots}
varying vec2 vShows;
varying float vGone;
varying float vLow;
varying vec3 vAt;
varying vec3 vFace;
varying vec2 vLie;
varying vec2 vGrain;
varying vec4 vTree;
varying vec3 vFoot;
varying vec4 vBurning;
${hearths}
void main() {
	vFoot = vec3(instanceMatrix[3].xz, length(instanceMatrix[0].xyz));
	vec2 off = abs(instanceMatrix[3].xz - cameraPosition.xz);
	// Far off it goes down to the ground at its coarsest, a little at a time as the player goes, so it never floats nor jumps.
	float base = instanceMatrix[3].y - aShows.w * smoothstep(${SINKS.map((v) => v.toFixed(1)).join()}, max(off.x, off.y));
	vec4 at = instanceMatrix * vec4(position, 1.0);
	at.y += base - instanceMatrix[3].y;
	// It stands as high as the ground is under its middle; its foot and roots go up and down with the ground about it, and all of what lies on it.
	vLow = aGrain.x < 0.0 ? 1.0 : 1.0 - smoothstep(0.3, 1.6, at.y - base);
	float low = uRooted * vLow;
	if (low > 0.0 && max(abs(at.x - uNear.x), abs(at.z - uNear.y)) < ${(FINE - CELL).toFixed(1)}) at.y += (lies(at.xz, 0).x - base) * low;
	float own = aTree.w * 6.28;
	float gust = gusts(instanceMatrix[3].xz, 3.0);
	at.xz += max(aGrain.x, 0.0) * (leans(gust) * 0.3 + (0.3 + gust) * (uWind.xy * 0.1 * sin(uNow * 0.95 + own + at.x * 0.08) + vec2(0.03, -0.04) * sin(uNow * 2.7 + own + (at.x + at.y + at.z) * 0.9)));
	vAt = at.xyz;
	vBurning = hearths(vAt);
	vFace = normalize(mat3(instanceMatrix) * normal);
	vLie = uv;
	vGrain = aGrain.yz;
	vTree = aTree;
	float far = distance(instanceMatrix[3].xz, cameraPosition.xz);
	vShows = vec2(step(aShows.x, far), step(aShows.y, far));
	// It comes up out of the colour of the woods as it comes within reach, never all at once.
	vGone = smoothstep(aShows.z - ${GONE.toFixed(1)}, aShows.z, max(off.x, off.y));
	gl_Position = projectionMatrix * viewMatrix * at;
}`,
		fragmentShader: /* glsl */ `
precision highp sampler2DArray;
uniform sampler2D uSprays;
uniform sampler2DArray uBarks;
uniform float uAngle;
uniform vec3 uSunlight;
uniform vec3 uSkylight;
uniform vec4 uLamps[${LAMPS}];
uniform vec3 uLampColors[${LAMPS}];
uniform vec3 uHearthLight;
varying vec4 vBurning;
varying vec3 vAt;
varying vec3 vFace;
varying vec2 vLie;
varying vec2 vGrain;
varying vec4 vTree;
varying vec2 vShows;
varying float vGone;
varying float vLow;
varying vec3 vFoot;
${sky}
${finish}
${shaded}
/** The ways a picture goes on a surface, from how it changes over the screen. */
void lies(vec2 uv, out vec3 right, out vec3 up) {
	vec3 px = dFdx(vAt), py = dFdy(vAt);
	vec2 ux = dFdx(uv), uy = dFdy(uv);
	float turns = ux.x * uy.y - uy.x * ux.y;
	right = normalize((px * uy.y - py * ux.y) * sign(turns) + 1e-6);
	up = normalize((py * ux.x - px * uy.x) * sign(turns) + 1e-6);
}
const vec3 SUMMER[6] = ${ramp(SUMMER)};
const vec3 AUTUMN[6] = ${ramp(AUTUMN)};
void main() {
	// A tree goes over to its next detail all at once, as the old machines did, rather than through a dither.
	if (vShows.x < 0.5 || vShows.y > 0.5 || vGone >= 1.0) discard;
	vec3 gaze = vAt - cameraPosition;
	float far = length(gaze);
	vec3 way = gaze / far;
	vec3 n = normalize(vFace);
	bool leaf = vLie.x > -50.0;
	float cover = 1.0;
	float nook = 0.0;
	vec3 color;
	if (leaf) {
		vec2 size = vec2(${(SPRAY * PICTURES).toFixed(1)}, ${SPRAY.toFixed(1)});
		vec2 at = vLie * size;
		vec2 wide = max(fwidth(at), vec2(1e-4));
		vec2 seam = floor(at + 0.5);
		vec2 uv = (seam + clamp((at - seam) / min(wide, vec2(1.0)), -0.5, 0.5)) / size;
		vec4 spray = textureGrad(uSprays, uv, dFdx(vLie), dFdy(vLie));
		// Far off a texel is as much gap as leaf; it counts as more, or crowns would thin out.
		float level = clamp(log2(max(wide.x, wide.y)), 0.0, 4.0);
		// One seen nearly edge on would be a streak.
		float a = spray.a * (1.0 + level * 0.22) * smoothstep(0.05, 0.16, abs(dot(normalize(cross(dFdx(vAt), dFdy(vAt))), way)));
		// A share of a pixel's samples is drawn as a pattern of whole pixels on some screens, so only the edge is shared.
		// No leaf hangs right before the eye: a spray that near gives way, each at its own distance.
		a *= smoothstep(0.0, 0.3, far - 0.9 - 0.6 * fract(vGrain.y * 17.0));
		cover = clamp((a - 0.5) / max(fwidth(a), 1e-4) + 0.5, 0.0, 1.0);
		if (cover < 0.05) discard;
		vec3 own = spray.rgb / max(spray.a, 0.3);
		vec3 right, up;
		lies(vLie * vec2(${PICTURES.toFixed(1)}, 1.0), right, up);
		vec2 hangs = (own.gb * 2.0 - 1.0) * (1.0 - smoothstep(30.0, 90.0, far));
		n = normalize(n * 0.75 + right * hangs.x + up * hangs.y);
		float tone = clamp(own.r * 0.72 + vGrain.x * 0.3 - 0.16 + (vGrain.y - 0.5) * 0.16, 0.0, 1.0);
		float step_ = 0.7 + (1.0 - tone) * 3.9;
		int low = int(min(step_, 4.0));
		float turned = smoothstep(${TURNS[0].toFixed(2)}, ${TURNS[1].toFixed(2)}, vTree.z + (vGrain.y - 0.5) * 0.16);
		bool pine = vLie.x > ${((PICKS + TWIGS) / PICTURES).toFixed(4)};
		if (pine) turned = 0.0;
		color = mix(mix(SUMMER[low], SUMMER[low + 1], step_ - float(low)), mix(AUTUMN[low], AUTUMN[low + 1], step_ - float(low)), turned);
		// The sky's light and the haze would make far crowns of another green than the grass is.
		color *= mix(vec3(0.97, 0.97, 0.86), vec3(0.72, 0.72, 0.4), smoothstep(15.0, 130.0, far));
		if (pine) color *= mix(vec3(0.5, 0.6, 0.56), vec3(0.68, 0.72, 0.58), fract(vTree.w * 5.0));
		// Bushes are of a warmer green than trees, each a little of its own.
		else if (vLie.x > ${(PICKS / PICTURES).toFixed(4)}) color *= mix(vec3(0.76, 0.8, 0.58), vec3(0.92, 0.86, 0.6), fract(vTree.w * 5.0));
	} else {
		vec2 at = (vLie + vec2(100.0, 0.0)) / ${BARK.toFixed(2)};
		vec3 right, up;
		lies(at, right, up);
		float kind = step(0.5, fract(vTree.w * 7.0));
		vec2 dx = dFdx(at), dy = dFdy(at);
		float edgeOn = smoothstep(0.15, 0.5, -dot(way, n));
		// Where a root goes into the trunk it is coloured and lit as the trunk is there, so the two are one wood.
		vec2 out_ = vAt.xz - vFoot.xy;
		if (vGrain.y > 0.0) {
			nook = 1.0 - smoothstep(0.0, 0.5, length(out_) - vGrain.y * vFoot.z);
			n = normalize(mix(n, vec3(normalize(out_), 0.0).xzy, nook));
		}
		vec4 skin = textureGrad(uBarks, vec3(at, kind), dx, dy);
		vec3 faces = textureGrad(uBarks, vec3(at, kind + ${BARKS.toFixed(1)}), dx, dy).rgb;
		float furrow = skin.a;
		color = skin.rgb * mix(0.5, 1.12, smoothstep(0.1, 0.75, furrow));
		vec2 leans = (faces.rg * 2.0 - 1.0) * (1.0 - smoothstep(25.0, 60.0, far)) * mix(0.35, 1.0, edgeOn) * 0.0;
		n = normalize(n + (right * leans.x + up * leans.y) * 1.05);
		// What is dead has lost its bark.
		if (vGrain.x > 1.5) color = mix(vec3(0.27, 0.18, 0.1), vec3(0.5, 0.37, 0.22), 0.5 + 0.5 * sin((vLie.x + 100.0) * 130.0 + furrow * 4.0)) * (0.6 + 0.6 * furrow);
		else if (vGrain.x > 0.99) color = mix(vec3(dot(color, vec3(0.333))), color, 0.35) * 1.1;
		// Moss where the sun does not come.
		float bark = 1.0 - 0.85 * step(1.5, vGrain.x);
		float moss = smoothstep(0.35, 0.75, vFace.x * 0.8 + vFace.y * 0.5 + (furrow - 0.5) * 0.9) * smoothstep(0.35, 0.95, vGrain.x) * bark;
		color = mix(color, vec3(0.2, 0.25, 0.1) * (0.6 + furrow), moss * 0.5);
		// Moss on the tops of roots and up the foot of the trunk, in patches.
		float footed = vLow * bark * (1.0 - nook) * smoothstep(0.1, 0.5, n.y * 0.9 + (furrow - 0.5) * 0.7 + (texture(uNoise, vAt * 1.3).r - 0.5) * 1.2);
		color = mix(color, vec3(0.2, 0.26, 0.09) * (0.45 + furrow * 0.7), footed * 0.7);
	}
	float over = smoothstep(vTree.x - ${EDGE}, vTree.x + ${EDGE}, uAngle) * (1.0 - smoothstep(vTree.y - ${EDGE}, vTree.y + ${EDGE}, uAngle));
	if (over > 0.0) over *= 1.0 - 0.72 * heap(vAt.xz / ${BASE.toFixed(1)} + uKey.xz / max(uKey.y, 0.14) * 1.2);
	float deep = leaf ? mix(0.3, 1.0, vGrain.x * vGrain.x) : min(vGrain.x, 1.0) * 0.95;
	// Near by it is seen what is in whose shade. A little toward the sun, or all would be in its own.
	float within = over > 0.0 ? shaded(vAt + uKey * (leaf ? 0.3 : 0.12) + vFace * (leaf ? 0.0 : 0.05), deep, 1.2) : deep;
	float faces = max(0.0, (dot(n, uKey) + 0.3) / 1.3);
	// Leaves with the sun behind them are lit through.
	if (leaf) {
		float through = pow(max(0.0, dot(way, uKey)), 2.0) * 0.55 + max(0.0, -dot(n, uKey)) * 0.3;
		faces += through;
		color = mix(color, color * vec3(1.25, 1.2, 0.6), min(1.0, through * 1.4));
	}
	vec3 light = (uSkylight * (0.66 + 0.34 * n.y) * (leaf ? mix(1.0, 1.25, vGrain.x) : 1.45) + uSunlight * (leaf ? 1.15 : 0.95) * over * faces * within) ;
	for (int i = 1; i < ${LAMPS}; i++) {
		vec3 to = uLamps[i].xyz - vAt;
		float near = max(0.0, 1.0 - length(to) / max(uLamps[i].w, 0.001));
		light += uLampColors[i] * near * near * (0.45 + 0.55 * max(0.0, dot(n, normalize(to))));
	}
	light += uHearthLight * (0.45 * vBurning.w + 0.55 * max(0.0, dot(n, vBurning.xyz)));
	color = hazy(graded(color * light), way, far);
	gl_FragColor = vec4(few(color), cover * (1.0 - vGone));
}`,
	});
}

/** A tree's shape in two parts, its wood and then its leaves, which are drawn one way each. */
function parted(grown: Shape): BufferGeometry {
	const g = solid(grown);
	const { index, lie } = grown;
	const first = index.findIndex((i) => lie[i * 2] >= 0);
	const wood = first < 0 ? index.length : first;
	g.addGroup(0, wood, 0);
	if (wood < index.length) g.addGroup(wood, index.length - wood, 1);
	return g;
}

/** One kind as it is taken apart to be felled: what stands on its foot, its roots, and its foot, whose rings are in its own metres. */
export interface Apart {
	crown: BufferGeometry;
	roots: BufferGeometry;
	rings: { at: Vector3; normal: Vector3; lie: [number, number]; grain: [number, number, number] }[][];
}
/** How many rings a trunk's foot has. */
const FOOT = 4;

/** How far a tree's foot may go up or down with the ground about it, in metres. */
const ROOTS = 1.5;
/** How far wood and leaves go in the strongest gust, for each metre that is free to. */
const SWAYS = 0.6;
const spans = new WeakMap<BufferGeometry, { high: number; wide: number }>();
/** How high the middle of a shape is, and how far all of it is from there however it is turned and blown. */
export function span(g: BufferGeometry): { high: number; wide: number } {
	const had = spans.get(g);
	if (had) return had;
	const [at, grain] = [g.getAttribute('position'), g.getAttribute('aGrain')];
	let [low, top, wide] = [Infinity, -Infinity, 0];
	for (let i = 0; i < at.count; i++) [low, top] = [Math.min(low, at.getY(i)), Math.max(top, at.getY(i))];
	const high = (low + top) / 2;
	for (let i = 0; i < at.count; i++) wide = Math.max(wide, Math.hypot(Math.hypot(at.getX(i), at.getZ(i)) + Math.max(0, grain.getX(i)) * SWAYS, at.getY(i) - high));
	spans.set(g, { high, wide });
	return { high, wide };
}

/** All the trees there are: one mesh for each kind at each detail, and which tree is in which goes by how far off it is. */
export class Forest extends LOD {
	private readonly near: InstancedMesh[][];
	/** Round each tree of a mesh as it may sway and sink: its middle and how far it reaches, four numbers each. */
	private readonly rounds = new Map<InstancedMesh, number[]>();
	private readonly view = new Frustum();
	private readonly by = new Matrix4();
	private readonly about = new Sphere();
	/** Those not drawn yet as they are now. */
	private readonly fresh = new Set<InstancedMesh>();
	private readonly shades: InstancedMesh[];
	private trees: readonly Tree[] = [];
	private readonly from = new Vector3(Infinity, 0, 0);
	/** The trees that are drawn some other way or not at all, by what they go by, and whether their shadow is there still. */
	private readonly gone = new Map<string, boolean>();
	private readonly halves = new Map<number, Apart>();
	private readonly known = new Set<number>();
	/** Which bough each corner of a kind is on, as it is drawn near by and as it throws shadows. */
	private readonly boughs = new Map<number, { near?: Uint8Array; shade?: Uint8Array }>();
	/** Of what its shadow is. */
	readonly cuts: ShaderMaterial;
	/** Of what a tree is drawn that stands, and one that need not follow the ground. */
	readonly stands: ShaderMaterial[];
	readonly loose: ShaderMaterial[];

	constructor(sun: Sun) {
		super();
		const sprays = painted();
		const leaves = material(sprays, sun);
		// Wood has its corners darkened as walls have.
		const wood = new ShaderMaterial().copy(leaves);
		wood.uniforms = leaves.uniforms;
		wood.blending = NormalBlending;
		const stuff = [wood, leaves];
		this.stands = stuff;
		this.loose = stuff.map((of) => {
			const free = new ShaderMaterial().copy(of);
			free.uniforms = { ...of.uniforms, uRooted: { value: 0 } };
			return free;
		});
		const cuts = (this.cuts = cut(sprays));
		// Stands in until the worker has grown them, so that all is compiled.
		const stand = parted(shape(KINDS[0], DETAILS[1]));
		const one = () => {
			const mesh: InstancedMesh = new InstancedMesh(new BufferGeometry().copy(stand), stuff, 1);
			mesh.frustumCulled = false;
			mesh.geometry.setAttribute('aTree', new InstancedBufferAttribute(new Float32Array(4), 4));
			mesh.geometry.setAttribute('aShows', new InstancedBufferAttribute(new Float32Array([-1e4, 1e5, 1e5, 0]), 4));
			mesh.setMatrixAt(0, new Matrix4().makeTranslation(0, -999, 0));
			this.add(mesh);
			return mesh;
		};
		const kinds = [...KINDS, ...LOGS, ...BRANCHES];
		this.near = kinds.map(() => DETAILS.map(one));
		for (const mesh of this.near.flat()) this.fresh.add(mesh);
		this.shades = kinds.map(() => {
			const mesh = one();
			mesh.material = cuts;
			mesh.layers.set(CUTS);
			return mesh;
		});
	}

	/** Has one kind be as it was grown, at a detail, or past the last of them as it throws shadows. */
	grown(kind: number, detail: number, grown: Shape): void {
		const mesh = this.near[kind][detail] ?? this.shades[kind];
		const count = this.trees.filter((t) => t.kind === kind).length;
		mesh.geometry.dispose();
		mesh.geometry = parted(grown);
		mesh.geometry.setAttribute('aTree', new InstancedBufferAttribute(new Float32Array(Math.max(1, count) * 4), 4));
		mesh.geometry.setAttribute('aShows', new InstancedBufferAttribute(new Float32Array(Math.max(1, count) * 4), 4));
		mesh.instanceMatrix = new InstancedBufferAttribute(new Float32Array(Math.max(1, count) * 16), 16);
		mesh.count = 0;
		if (this.near[kind][detail]) this.fresh.add(mesh);
		this.from.setX(Infinity);
		if (!detail) this.known.add(kind);
		if (grown.bough && (!detail || detail >= DETAILS.length)) this.boughs.set(kind, { ...this.boughs.get(kind), [detail ? 'shade' : 'near']: grown.bough });
	}

	/** Leaves a tree out, and its shadow as well unless that `shades` still. */
	leave(name: string, shades = false): void {
		this.gone.set(name, shades);
		this.from.setX(Infinity);
	}

	/** Has one be there again. */
	stand(name: string): void {
		if (this.gone.delete(name)) this.from.setX(Infinity);
	}

	/** A kind whole, as it is drawn near by and as it throws shadows, with the bough each corner is on; null before it is grown. */
	whole(kind: number): { near: BufferGeometry; shade: BufferGeometry; on: { near: Uint8Array; shade: Uint8Array } } | null {
		const { near, shade } = this.boughs.get(kind) ?? {};
		return near && shade ? { near: this.near[kind][0].geometry, shade: this.shades[kind].geometry, on: { near, shade } } : null;
	}

	/** A kind taken apart, or null before it is grown. */
	apart(kind: number): Apart | null {
		const had = this.halves.get(kind);
		if (had) return had;
		const { geometry: g } = this.near[kind][0];
		const [position, normal, lie, grain] = ['position', 'normal', 'uv', 'aGrain'].map((name) => g.getAttribute(name));
		if (!g.index || !this.known.has(kind)) return null;
		const [sides] = DETAILS[0].sides;
		const row = sides + 1;
		const all = g.index.array;
		const wood = g.groups[0].count;
		// Its trunk comes first, row over row, and only its roots know how wide that is.
		const crown = all.slice((FOOT - 1) * sides * 6);
		const roots: number[] = [];
		const kept: number[] = [];
		for (let i = 0; i < crown.length; i++) {
			const at = Math.floor(i / 3) * 3 + (FOOT - 1) * sides * 6;
			(at < wood && grain.getZ(all[at]) > 0 ? roots : kept).push(crown[i]);
		}
		const of = (index: number[]) => {
			const part = new BufferGeometry();
			for (const [name, a] of [['position', position], ['normal', normal], ['uv', lie], ['aGrain', grain]] as const) part.setAttribute(name, a);
			part.setIndex(index);
			return part;
		};
		const top = of(kept);
		const boughs = wood - (FOOT - 1) * sides * 6 - roots.length;
		top.addGroup(0, boughs, 0);
		if (kept.length > boughs) top.addGroup(boughs, kept.length - boughs, 1);
		const rings = Array.from({ length: FOOT }, (_, n) =>
			Array.from({ length: row }, (_, k) => {
				const i = n * row + k;
				return { at: new Vector3().fromBufferAttribute(position, i), normal: new Vector3().fromBufferAttribute(normal, i), lie: [lie.getX(i), lie.getY(i)] as [number, number], grain: [grain.getX(i), grain.getY(i), grain.getZ(i)] as [number, number, number] };
			}),
		);
		const made = { crown: top, roots: of(roots), rings };
		this.halves.set(kind, made);
		return made;
	}

	/** Has their feet follow the ground, once it has come. */
	rooted(lie: DataArrayTexture): void {
		const { uniforms } = (this.near[0][0].material as ShaderMaterial[])[0];
		uniforms.uLie.value = lie;
		uniforms.uRooted.value = 1;
	}

	plant(trees: readonly Tree[]): void {
		this.trees = trees;
	}

	/** Called as it comes to be drawn, for every camera: a kind of which no tree is in view is not. Each is drawn once as soon as it is there, or it would hold up the frame it is first seen in. */
	override update(camera: Camera): void {
		this.view.setFromProjectionMatrix(this.by.multiplyMatrices(camera.projectionMatrix, camera.matrixWorldInverse));
		for (const [mesh, rounds] of this.rounds) mesh.visible = mesh.count > 0 && (this.fresh.delete(mesh) || this.holds(rounds));
	}

	private holds(rounds: readonly number[]): boolean {
		for (let i = 0; i < rounds.length; i += 4) {
			this.about.center.set(rounds[i], rounds[i + 1], rounds[i + 2]);
			this.about.radius = rounds[i + 3];
			if (this.view.intersectsSphere(this.about)) return true;
		}
		return false;
	}

	/** Sorts them anew by how far they are from `at`, once it has moved far enough or the sun has, and by whether they stand between the sun and what is near. */
	look(at: Vector3, moved = false): void {
		if (!this.trees.length || (!moved && Math.hypot(at.x - this.from.x, at.z - this.from.z) < STRIDE)) return;
		this.from.copy(at);
		const all = [...this.near.flat(), ...this.shades];
		for (const m of all) m.count = 0;
		const wides = new Map(this.near.flat().map((m) => [m, span(m.geometry)]));
		for (const m of wides.keys()) this.rounds.set(m, []);
		const [place, up, size] = [new Matrix4(), new Vector3(0, 1, 0), new Vector3()];
		const key = heavens.uKey.value;
		const right = new Vector3().crossVectors(up, key).normalize();
		const top = new Vector3().crossVectors(key, right);
		const off = new Vector3();
		const most = ABOUT + CROWN.wide + STRIDE;
		const put = (mesh: InstancedMesh, t: Tree, from = -1e4, to = 1e5) => {
			const i = mesh.count;
			if (i >= mesh.instanceMatrix.count) return;
			mesh.setMatrixAt(i, place.makeRotationAxis(up, t.yaw).scale(size.setScalar(t.size)).setPosition(t.x, t.y, t.z));
			mesh.geometry.getAttribute('aTree').setXYZW(i, t.from, t.to, t.turned, t.own);
			mesh.geometry.getAttribute('aShows').setXYZW(i, from, to, reach(t), t.sunk);
			mesh.count = i + 1;
			const { high, wide } = wides.get(mesh) ?? {};
			if (high !== undefined && wide !== undefined) this.rounds.get(mesh)!.push(t.x, t.y + high * t.size - t.sunk / 2, t.z, wide * t.size + t.sunk / 2 + ROOTS);
		};
		for (const t of this.trees) {
			const far = Math.hypot(t.x - at.x, t.z - at.z);
			if (Math.max(Math.abs(t.x - at.x), Math.abs(t.z - at.z)) > reach(t) + STRIDE) continue;
			const gone = this.gone.size ? this.gone.get(named(t)) : undefined;
			if (gone === false) continue;
			ENDS.forEach((end, d) => {
				const start = d ? ENDS[d - 1] : -1e4;
				if (!gone && far > start - STRIDE && far < end + STRIDE) put(this.near[t.kind][d], t, start, Math.min(end, 1e5));
			});
			off.set(t.x - at.x, t.y + CROWN.high - at.y, t.z - at.z);
			if (Math.abs(off.dot(right)) < most && Math.abs(off.dot(top)) < most && Math.abs(off.dot(key)) < 60) put(this.shades[t.kind], t);
		}
		for (const m of all) {
			m.visible = m.count > 0;
			m.instanceMatrix.needsUpdate = true;
			m.geometry.getAttribute('aTree').needsUpdate = true;
			const shows = m.geometry.getAttribute('aShows');
			if (shows) shows.needsUpdate = true;
		}
	}
}

/** One tree drawn by itself, of some of a kind's shape. */
export function alone(g: BufferGeometry, stuff: ShaderMaterial | ShaderMaterial[], t: Tree): InstancedMesh {
	const shape = new BufferGeometry();
	for (const [name, a] of Object.entries(g.attributes)) shape.setAttribute(name, a);
	shape.setIndex(g.index);
	for (const { start, count, materialIndex } of g.groups) shape.addGroup(start, count, materialIndex);
	shape.setAttribute('aTree', new InstancedBufferAttribute(new Float32Array([t.from, t.to, t.turned, t.own]), 4));
	shape.setAttribute('aShows', new InstancedBufferAttribute(new Float32Array([-1e4, 1e5, 1e4, 0]), 4));
	const mesh = new InstancedMesh(shape, stuff, 1);
	mesh.setMatrixAt(0, stood(t));
	mesh.frustumCulled = false;
	return mesh;
}
/** Where a tree stands. */
export const stood = (t: Tree) => new Matrix4().makeRotationY(t.yaw).scale(new Vector3().setScalar(t.size)).setPosition(t.x, t.y, t.z);
