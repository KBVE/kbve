import { BufferGeometry, DataTexture, Float32BufferAttribute, FloatType, LinearFilter, Mesh, OrthographicCamera, RedFormat, RGBAFormat, Scene, ShaderMaterial, Vector2, Vector4, type WebGLRenderer } from 'three';
import type { Spot } from './dungeon';
import { HEIGHTS } from './relief';
import { SIGNS, WIDE, atlas, type Sign } from './signs';
import { CORNER, LAND } from './trod';
import { astray } from './valley';

/** How many signs and houses there can be on it. */
const MOST = { signs: 96, boxes: 32 };
/** How large a texel of a sign is, in the picture's pixels. */
const DOT = 2;

/** What the map is held over: `x` and `z` in its middle, how many pixels a metre is, and how far the compass is turned there. */
export interface Lens extends Spot {
	zoom: number;
	north: number;
}
/** Where the player has put a pin in it, out in the valley and below. */
export interface Pins {
	valley?: Spot;
	dungeon?: Spot;
}
/** Where a sign is in the picture, in pixels from its top left, and what it stands for if it had to go aside. */
export interface Mark {
	sign: Sign;
	x: number;
	y: number;
	fromX: number;
	fromY: number;
}
/** The least and the most a metre is, in pixels. */
export const ZOOMS = { least: 0.32, most: 9 };

/** Where a place is in a picture so large, from its top left. */
export function spot({ x, z, zoom, north }: Lens, at: Spot, width: number, height: number): { x: number; y: number } {
	const [dx, dz, c, s] = [at.x - x, at.z - z, Math.cos(north), Math.sin(north)];
	return { x: width / 2 + (dx * c + dz * s) * zoom, y: height / 2 + (dz * c - dx * s) * zoom };
}

/** Moves the lens so many pixels right and down. */
export function pan(lens: Lens, right: number, down: number): void {
	const [c, s] = [Math.cos(lens.north), Math.sin(lens.north)];
	lens.x += (right * c - down * s) / lens.zoom;
	lens.z += (right * s + down * c) / lens.zoom;
}

export const nearer = (lens: Lens, by: number): void => void (lens.zoom = Math.min(ZOOMS.most, Math.max(ZOOMS.least, lens.zoom * by)));

/** A block of building, as the valley has it. */
export interface Box extends Spot {
	yaw: number;
	w: number;
	d: number;
}

/** What is drawn: a sheet of ground or of cells, `from` its low corner on, and what stands on it. */
export interface Drawing {
	lens: Lens;
	sheet: DataTexture | null;
	from: Spot;
	cell: number;
	/** A sheet of more of the ground, coarser, for where the first has none. */
	wide: { sheet: DataTexture; from: Spot; cell: number } | null;
	/** Whether it is of the dungeon's cells rather than the valley's ground. */
	below: boolean;
	boxes: readonly Box[];
	marks: readonly Mark[];
	/** How much of the land has been seen, as `Trod` has it. */
	trod: { data: Uint8Array; version: number };
	/** How far on the night is, and how low the sun, 0 to 1. */
	night: number;
	low: number;
	you: Spot & { yaw: number };
}

/** A sheet of `n` by `n`, four numbers to each. */
export function leaf(data: Float32Array, n: number): DataTexture {
	const made = new DataTexture(data, n, n, RGBAFormat, FloatType);
	made.needsUpdate = true;
	return made;
}

const fragment = /* glsl */ `
uniform highp sampler2D uSheet, uWide;
uniform sampler2D uArt;
uniform vec2 uSize, uAt, uFrom, uYou, uWideFrom;
uniform float uZoom, uNorth, uCell, uYaw, uWideCell;
uniform bool uDrawn, uBelow, uSpread;
uniform sampler2D uTrod;
uniform float uNight, uLow, uNow;
uniform int uBoxCount, uSignCount;
uniform vec4 uBoxes[${MOST.boxes}];
uniform float uTurns[${MOST.boxes}];
uniform vec4 uSigns[${MOST.signs}];
uniform vec2 uTies[${MOST.signs}];

const vec3 PAPER = vec3(0.78, 0.68, 0.48);
const vec3 INK = vec3(0.17, 0.11, 0.07);

float hash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
float noise(vec2 p) {
	vec2 i = floor(p), f = p - i;
	f = f * f * (3.0 - 2.0 * f);
	return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), f.x), f.y);
}
/** A threshold of its own for each pixel of four by four. */
float bayer(ivec2 p) {
	int x = p.x & 3, y = p.y & 3, a = x ^ y;
	return (float(((a & 1) << 3) | ((y & 1) << 2) | (a & 2) | ((y & 2) >> 1)) + 0.5) / 16.0;
}
vec4 texel(highp sampler2D of, ivec2 i) { return texelFetch(of, clamp(i, ivec2(0), textureSize(of, 0) - 1), 0); }
/** How far within a sheet a place is, in metres. */
float within(highp sampler2D of, vec2 from, float cell, vec2 w) {
	vec2 to = min(w - from, from + vec2(textureSize(of, 0) - 1) * cell - w);
	return min(to.x, to.y);
}
/** Floats are not filtered on every card. */
vec4 laid(highp sampler2D of, vec2 from, float cell, vec2 w) {
	vec2 p = (w - from) / cell, f = fract(p);
	ivec2 i = ivec2(floor(p));
	return mix(mix(texel(of, i), texel(of, i + ivec2(1, 0)), f.x), mix(texel(of, i + ivec2(0, 1)), texel(of, i + ivec2(1, 1)), f.x), f.y);
}
/** One goes over into the other a little way in. */
vec4 land(vec2 w) {
	float inside = uDrawn ? within(uSheet, uFrom, uCell, w) : -1.0;
	float fine = uSpread ? smoothstep(4.0, 40.0, inside) : 1.0;
	if (fine >= 1.0) return laid(uSheet, uFrom, uCell, w);
	vec4 far = laid(uWide, uWideFrom, uWideCell, w);
	return fine <= 0.0 ? far : mix(far, laid(uSheet, uFrom, uCell, w), fine);
}
${astray}

vec3 valley(vec3 paper, vec2 w, ivec2 px) {
	float near = uDrawn ? within(uSheet, uFrom, uCell, w) : -1.0;
	float inside = uSpread ? max(near, within(uWide, uWideFrom, uWideCell, w)) : near;
	if (inside < 0.0) return paper;
	// Nothing is known of where nobody has been: the ink stops at a ragged edge.
	float been = texture(uTrod, (w - ${CORNER.toFixed(1)}) / ${(LAND.n * LAND.cell).toFixed(1)}).r + (noise(w / 31.0) - 0.5) * 0.4 + (noise(w / 9.0) - 0.5) * 0.12;
	float shown = smoothstep(0.0, 30.0, inside) * smoothstep(0.42, 0.62, been);
	if (shown <= 0.0) return paper * (1.0 - 0.12 * smoothstep(0.25, 0.42, been));
	vec4 here = land(w);
	// No closer than a pixel or a corner, or what is far would be all specks.
	float by = max(near > 22.0 ? 2.0 : 6.0, 1.0 / uZoom);
	vec2 lean = vec2(land(w + vec2(by, 0)).x - land(w - vec2(by, 0)).x, land(w + vec2(0, by)).x - land(w - vec2(0, by)).x) / (by * 2.0);
	vec3 c = paper;
	// Bare rock over the trees, and snow over that.
	float high = here.x + (bayer(px) - 0.5) * 14.0;
	c = mix(c, vec3(0.62, 0.56, 0.47), 0.8 * shown * smoothstep(${HEIGHTS.rock.map((v) => v.toFixed(1)).join()}, high));
	c = mix(c, vec3(0.93, 0.92, 0.88), shown * smoothstep(${HEIGHTS.snow.map((v) => v.toFixed(1)).join()}, high + 12.0));
	// Lit from the upper left, in a few steps.
	vec2 light = vec2(cos(uNorth), sin(uNorth)) + vec2(-sin(uNorth), cos(uNorth));
	float shade = clamp(dot(lean, light) * 0.35, -0.5, 0.5);
	shade = floor(shade * 6.0 + bayer(px)) / 6.0;
	c *= 1.0 + shade * 0.42 * shown;
	// Lines of height.
	float steep = max(length(lean), 1e-3);
	for (int i = 0; i < 2; i++) {
		float each = i == 0 ? 4.0 : 40.0;
		float off = abs(fract(here.x / each - 0.5) - 0.5) * each / steep * uZoom;
		float room = smoothstep(4.0, 8.0, each / steep * uZoom);
		c = mix(c, INK, (1.0 - step(0.6, off)) * room * 0.35 * shown);
	}
	// Strokes down what is steep, thicker the steeper.
	float gap = 11.0 / uZoom;
	for (int j = -1; j <= 1; j++) for (int i = -1; i <= 1; i++) {
		vec2 at = floor(w / gap) + vec2(i, j);
		vec2 foot = (at + 0.5 + (vec2(hash(at + 3.3), hash(at + 17.9)) - 0.5) * 0.6) * gap;
		vec2 falls = vec2(land(foot + vec2(by, 0)).x - land(foot - vec2(by, 0)).x, land(foot + vec2(0, by)).x - land(foot - vec2(0, by)).x) / (by * 2.0);
		float sheer = length(falls);
		if (sheer < 0.75 + 0.35 * hash(at + 5.1)) continue;
		vec2 q = (w - foot) * uZoom, down = falls / sheer;
		float along = dot(q, down), across = abs(dot(q, vec2(-down.y, down.x)));
		float broad = (0.5 + 0.5 * min(1.0, sheer - 0.75)) * (1.0 - abs(along) / 7.0);
		if (abs(along) < 6.0 && across < broad) c = mix(c, INK, 0.42 * shown);
	}
	// Woods, a tree to a plot.
	float plot = max(7.0, 9.0 / uZoom);
	vec2 up = vec2(sin(uNorth), -cos(uNorth)), right = vec2(cos(uNorth), sin(uNorth));
	for (int j = -1; j <= 1; j++) for (int i = -1; i <= 1; i++) {
		vec2 at = floor(w / plot) + vec2(i, j);
		vec2 foot = (at + 0.5 + (vec2(hash(at), hash(at + 31.7)) - 0.5) * 0.7) * plot;
		if (land(foot).z < 0.25 + 0.3 * hash(at + 9.1)) continue;
		vec2 q = vec2(dot(w - foot, right), dot(w - foot, up)) * uZoom;
		float r = clamp(plot * uZoom * 0.3, 2.0, 7.0), far = length(q) - r;
		if (far < 0.0) c = mix(c, far > -1.0 ? INK : q.x + q.y < 0.0 ? vec3(0.42, 0.46, 0.27) : vec3(0.31, 0.35, 0.2), shown * 0.85);
	}
	// The road, and the ground trodden about houses.
	float edge = (min(near > 40.0 ? here.y : 1e3, abs(astray(w))) - max(2.0, 0.8 / uZoom)) * uZoom;
	if (edge < 0.0) c = mix(c, vec3(0.88, 0.79, 0.59), shown);
	else if (edge < 1.0) c = mix(c, INK, 0.7 * shown);
	// Water, dark at its edge, with a few strokes on it.
	if (here.w > 0.03) {
		vec2 q = vec2(dot(w, right), dot(w, up)) * uZoom;
		float stroke = step(fract(q.y / 9.0 + 0.1 * sin(q.x * 0.3 + uNow)), 0.12) * step(0.55, noise(floor(vec2(q.x / 14.0, q.y / 9.0))));
		vec3 wet = mix(vec3(0.5, 0.63, 0.66), vec3(0.36, 0.5, 0.57), clamp(here.w, 0.0, 1.0));
		c = mix(c, here.w < 0.14 ? INK : mix(wet, vec3(0.25, 0.36, 0.43), stroke * 0.7), shown);
	}
	// Clouds go over, a few steps of shade.
	vec2 blown = w / 150.0 + vec2(uNow * 0.021, uNow * 0.008);
	float cloud = smoothstep(0.46, 0.8, noise(blown) * 0.62 + noise(blown * 2.7 + 4.0) * 0.38);
	c *= 1.0 - 0.2 * floor(cloud * 4.0 + bayer(px)) / 4.0 * shown;
	for (int i = 0; i < uBoxCount; i++) {
		vec2 d = w - uBoxes[i].xy;
		float co = cos(uTurns[i]), si = sin(uTurns[i]);
		vec2 q = abs(vec2(d.x * co - d.y * si, d.x * si + d.y * co)) - uBoxes[i].zw * 0.5;
		float far = max(q.x, q.y) * uZoom;
		if (far < 1.0 && shown > 0.5) c = far > 0.0 ? INK : vec3(0.6, 0.31, 0.2);
	}
	return c;
}

int kind(ivec2 i) {
	if (any(lessThan(i, ivec2(0))) || any(greaterThanEqual(i, textureSize(uSheet, 0)))) return 0;
	return int(texelFetch(uSheet, i, 0).x + 0.5);
}

vec3 dungeon(vec3 paper, vec2 w, ivec2 px) {
	vec2 p = (w - uFrom) / uCell, f = fract(p);
	ivec2 i = ivec2(floor(p));
	int here = kind(i);
	float dot2 = 1.0 / (uCell * uZoom);
	if (here == 0) {
		// The rock is hatched where it meets what is known.
		bool by = false;
		for (int z = -1; z <= 1; z++) for (int x = -1; x <= 1; x++) { int k = kind(i + ivec2(x, z)); by = by || (k > 0 && k != 6); }
		return by && ((px.x + px.y) & 3) == 0 ? mix(paper, INK, 0.45) : paper * 0.93;
	}
	vec3 floored = vec3(0.9, 0.82, 0.63);
	if (here == 6) return bayer(px) < 0.45 ? floored : paper * 0.93;
	vec3 c = floored;
	if (here == 5) c = vec3(0.86, 0.66, 0.5);
	if (here == 4) c = fract(p.y * 3.0 + 0.12 * sin(p.x * 12.0)) < 0.3 ? vec3(0.32, 0.45, 0.52) : vec3(0.55, 0.66, 0.67);
	if (here == 3) c = fract(p.y * 3.0) < 0.35 ? vec3(0.45, 0.36, 0.25) : floored;
	if (here == 2 && max(abs(f.x - 0.5), abs(f.y - 0.5)) < 0.27) c = vec3(0.45, 0.25, 0.12);
	float line = 1.5 * dot2;
	bool wall = (f.x < line && kind(i - ivec2(1, 0)) == 0) || (f.x > 1.0 - line && kind(i + ivec2(1, 0)) == 0) || (f.y < line && kind(i - ivec2(0, 1)) == 0) || (f.y > 1.0 - line && kind(i + ivec2(0, 1)) == 0);
	return wall ? INK : c;
}

void main() {
	// From the top left, as the names over it are laid.
	vec2 at = vec2(gl_FragCoord.x, uSize.y - gl_FragCoord.y);
	ivec2 px = ivec2(at);
	vec2 d = (at - uSize * 0.5) / uZoom;
	float co = cos(uNorth), si = sin(uNorth);
	vec2 w = uAt + vec2(d.x * co - d.y * si, d.x * si + d.y * co);
	vec3 paper = PAPER * (0.9 + 0.1 * noise(at / 37.0) + 0.06 * noise(at / 5.0));
	vec3 c = uDrawn && uBelow ? dungeon(paper, w, px) : uDrawn || uSpread ? valley(paper, w, px) : paper;
	// The paper is seen by what light there is.
	c *= mix(mix(vec3(1.0), vec3(1.06, 0.9, 0.74), uLow), vec3(0.56, 0.63, 0.86), uNight);
	for (int i = 0; i < uSignCount; i++) {
		vec2 to = uTies[i] - uSigns[i].xy, q = at - uSigns[i].xy;
		if (dot(to, to) < 4.0) continue;
		float along = clamp(dot(q, to) / dot(to, to), 0.0, 1.0);
		if (distance(q, to * along) < 0.8 || distance(at, uTies[i]) < 2.0) c = INK;
	}
	for (int i = 0; i < uSignCount; i++) {
		ivec2 q = ivec2(floor((at - uSigns[i].xy) / ${DOT}.0 + ${WIDE}.0 * 0.5));
		if (any(lessThan(q, ivec2(0))) || any(greaterThanEqual(q, ivec2(${WIDE})))) continue;
		vec4 art = texelFetch(uArt, ivec2(q.x + int(uSigns[i].z) * ${WIDE}, q.y), 0);
		if (art.a > 0.5) c = art.rgb;
	}
	vec2 y = at - uYou;
	// Ahead is up at no turn.
	y = vec2(y.x * cos(uYaw) - y.y * sin(uYaw), y.x * sin(uYaw) + y.y * cos(uYaw));
	float arrow = max(abs(y.x) * 0.9 - y.y * 0.42 - 3.8, y.y - 3.0 - 0.5 * abs(y.x));
	if (arrow < 1.5) c = arrow < 0.0 ? vec3(0.85, 0.2, 0.13) : INK;
	vec2 rim = min(at, uSize - at);
	float edge = min(rim.x, rim.y);
	c *= mix(0.62, 1.0, smoothstep(0.0, 70.0, edge + 12.0 * noise(at / 19.0)));
	if (edge < 6.0) c = vec3(0.07, 0.05, 0.04);
	else if (edge < 8.0) c = vec3(0.6, 0.48, 0.26);
	else if (edge > 11.0 && edge < 12.0) c = INK;
	gl_FragColor = vec4(c, 1.0);
}`;

/** The map, drawn by one shader over the whole picture out of what the game knows of a place. */
export class Chart {
	private readonly sheet = new Scene();
	private readonly flat = new OrthographicCamera();
	private readonly blank = leaf(new Float32Array(4), 1);
	private readonly land = new DataTexture(new Uint8Array(LAND.n ** 2), LAND.n, LAND.n, RedFormat);
	private version = -1;
	private readonly look = new ShaderMaterial({
		depthTest: false,
		depthWrite: false,
		uniforms: {
			uSheet: { value: this.blank },
			uTrod: { value: this.land },
			uNight: { value: 0 },
			uLow: { value: 0 },
			uNow: { value: 0 },
			uWide: { value: this.blank },
			uWideFrom: { value: new Vector2() },
			uWideCell: { value: 1 },
			uSpread: { value: false },
			uArt: { value: atlas() },
			uSize: { value: new Vector2(1, 1) },
			uAt: { value: new Vector2() },
			uFrom: { value: new Vector2() },
			uYou: { value: new Vector2() },
			uZoom: { value: 1 },
			uNorth: { value: 0 },
			uCell: { value: 1 },
			uYaw: { value: 0 },
			uDrawn: { value: false },
			uBelow: { value: false },
			uBoxCount: { value: 0 },
			uSignCount: { value: 0 },
			uBoxes: { value: Array.from({ length: MOST.boxes }, () => new Vector4()) },
			uTurns: { value: new Array<number>(MOST.boxes).fill(0) },
			uSigns: { value: Array.from({ length: MOST.signs }, () => new Vector4()) },
			uTies: { value: Array.from({ length: MOST.signs }, () => new Vector2()) },
		},
		vertexShader: 'void main() { gl_Position = vec4(position.xy, 0.0, 1.0); }',
		fragmentShader: fragment,
	});

	constructor(private readonly renderer: WebGLRenderer) {
		this.land.magFilter = this.land.minFilter = LinearFilter;
		const whole = new Mesh(new BufferGeometry().setAttribute('position', new Float32BufferAttribute([-1, -1, 0, 3, -1, 0, -1, 3, 0], 3)), this.look);
		whole.frustumCulled = false;
		this.sheet.add(whole);
		// Or the first look at it would wait for that.
		void renderer.compileAsync(this.sheet, this.flat);
	}

	draw({ lens, sheet, from, cell, wide, below, boxes, marks, trod, night, low, you }: Drawing): void {
		const { look: { uniforms: u }, renderer } = this;
		const { x: width, y: height } = renderer.getDrawingBufferSize(u.uSize.value);
		u.uSheet.value = sheet ?? this.blank;
		if (trod.version !== this.version) {
			this.version = trod.version;
			(this.land.image.data as Uint8Array).set(trod.data);
			this.land.needsUpdate = true;
		}
		u.uNight.value = night;
		u.uLow.value = low;
		u.uNow.value = performance.now() / 1000;
		u.uDrawn.value = !!sheet;
		u.uSpread.value = !!wide;
		u.uWide.value = wide?.sheet ?? this.blank;
		u.uWideFrom.value.set(wide?.from.x ?? 0, wide?.from.z ?? 0);
		u.uWideCell.value = wide?.cell ?? 1;
		u.uBelow.value = below;
		u.uAt.value.set(lens.x, lens.z);
		u.uZoom.value = lens.zoom;
		u.uNorth.value = lens.north;
		u.uFrom.value.set(from.x, from.z);
		u.uCell.value = cell;
		const mine = spot(lens, you, width, height);
		u.uYou.value.set(mine.x, mine.y);
		u.uYaw.value = you.yaw + lens.north;
		u.uBoxCount.value = Math.min(MOST.boxes, boxes.length);
		boxes.slice(0, MOST.boxes).forEach((b, i) => {
			u.uBoxes.value[i].set(b.x, b.z, b.w, b.d);
			u.uTurns.value[i] = b.yaw;
		});
		u.uSignCount.value = Math.min(MOST.signs, marks.length);
		marks.slice(0, MOST.signs).forEach((m, i) => {
			u.uSigns.value[i].set(Math.round(m.x), Math.round(m.y), SIGNS.indexOf(m.sign), 0);
			u.uTies.value[i].set(Math.round(m.fromX), Math.round(m.fromY));
		});
		renderer.info.reset();
		renderer.setRenderTarget(null);
		renderer.clear();
		renderer.render(this.sheet, this.flat);
	}
}
