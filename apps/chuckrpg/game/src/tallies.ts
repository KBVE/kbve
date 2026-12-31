import { Color, DataTexture, Float32BufferAttribute, InstancedBufferAttribute, InstancedBufferGeometry, Mesh, NearestFilter, OrthographicCamera, RedFormat, Scene, ShaderMaterial, Vector2, Vector3, type PerspectiveCamera, type WebGLRenderer } from 'three';
import type { Hurt } from './hurts';
import { come, write } from './letters';

/** The most numbers and bars at once, and the most digits of a number. */
export const NUMBERS = 24;
export const BARS = 16;
const DIGITS = 3;
/** How long a number is seen, in seconds, how long more of the same hurt still goes into it, and how far it rises and strays, in pixels. */
const LASTS = 0.95;
const JOINS = 0.3;
const RISES = 30;
const STRAYS = 14;
/** From how much on a number is drawn twice as large, in points. */
const GREAT = 8;
/** How long what was lost still shows on a bar, in seconds, and how fast it goes then, each second. */
const HOLDS = 0.35;
const DRAINS = 0.9;
/** How wide a bar is on someone a metre off, the least and most of that, and how high it is, in pixels. */
const WIDE = 300;
const WIDTHS = [22, 46] as const;
const HIGH = 6;
/** From how near a bar is seen though its place is over the top of the picture, in metres. */
const CLOSE = 4;

/** Whose hurt it is: `foe` of the player, or `friend`. */
export type Whose = 'foe' | 'friend';
const NUMBER = { foe: ['#f6ead0', '#ffc648'], friend: ['#f0604a', '#ff3a24'] } as const;
const DULL = '#9a958a';
const BAR = '#c8281c';

/** One bar: over what point, how much is left, how much there was, and how much of it is seen, 0 to 1. */
export interface Bar {
	at: Vector3;
	left: number;
	was: number;
	/** Since anything was last lost, in seconds. */
	since: number;
	much: number;
}
export const bar = (left: number): Bar => ({ at: new Vector3(), left, was: left, since: Infinity, much: 1 });

/** Has a bar show what is left now, with what was just lost still on it for a while. */
export function drain(b: Bar, left: number, dt: number): void {
	b.since = left < b.left - 1e-4 ? 0 : b.since + dt;
	b.left = left;
	b.was = b.since < HOLDS ? Math.max(b.was, left) : Math.max(left, b.was - dt * DRAINS);
}

interface Number_ {
	of: object;
	at: Vector3;
	whose: Whose;
	vital: boolean;
	much: number;
	t: number;
	/** Since it began, though it was added to. */
	age: number;
	side: number;
}

const vertex = /* glsl */ `
uniform vec2 uSize;
attribute vec4 aPlace;
attribute vec4 aLook;
attribute vec3 aTint;
varying vec2 vAt;
flat varying vec2 vWide;
flat varying vec4 vLook;
flat varying vec3 vTint;
void main() {
	vAt = position.xy * aPlace.zw;
	vWide = aPlace.zw;
	vLook = aLook;
	vTint = aTint;
	vec2 at = (aPlace.xy + vAt) / uSize;
	gl_Position = vec4(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 0.0, 1.0);
}`;
const fragment = /* glsl */ `
uniform sampler2D uDigits;
varying vec2 vAt;
flat varying vec2 vWide;
flat varying vec4 vLook;
flat varying vec3 vTint;
const vec3 INK = vec3(0.05, 0.035, 0.03);
void main() {
	// Goes dot by dot, as nothing here is seen through.
	if (vLook.w < 1.0 && mod(floor(gl_FragCoord.x) + 2.0 * floor(gl_FragCoord.y), 4.0) / 4.0 >= vLook.w) discard;
	if (vLook.x < 0.0) {
		vec2 p = floor(vAt);
		if (p.x < 1.0 || p.y < 1.0 || p.x >= vWide.x - 1.0 || p.y >= vWide.y - 1.0) { gl_FragColor = vec4(INK, 1.0); return; }
		float along = p.x / (vWide.x - 2.0);
		vec3 c = along <= vLook.y ? vTint * (p.y < 2.0 ? 1.35 : 1.0) : along <= vLook.z ? vec3(0.93, 0.85, 0.66) : vTint * 0.2;
		gl_FragColor = vec4(c, 1.0);
		return;
	}
	float on = texelFetch(uDigits, ivec2(vLook.x + floor(vAt.x / vLook.y), floor(vAt.y / vLook.y)), 0).r;
	if (on < 0.25) discard;
	gl_FragColor = vec4(on > 0.75 ? vTint : INK, 1.0);
}`;

/** The ten digits in a row, each in a line of ink: where each begins and how wide it is, in dots. */
export function digits(made = write): { data: Uint8Array; width: number; height: number; at: number[]; wide: number[] } {
	const all = Array.from({ length: 10 }, (_, n) => {
		const { on, width, height } = made(String(n), 16);
		const [xs, ys]: number[][] = [[], []];
		on.forEach((v, i) => v && (xs.push(i % width), ys.push(Math.floor(i / width))));
		return { on, width, height, x: Math.min(...xs, width), y: Math.min(...ys, height), right: Math.max(...xs, 0), low: Math.max(...ys, 0) };
	});
	const [top, low] = [Math.min(...all.map((d) => d.y)), Math.max(...all.map((d) => d.low))];
	const height = Math.max(1, low - top + 3);
	const wide = all.map((d) => Math.max(1, d.right - d.x + 3));
	const at = wide.map((_, i) => wide.slice(0, i).reduce((n, w) => n + w, 0));
	const width = wide.reduce((n, w) => n + w, 0);
	const data = new Uint8Array(width * height);
	all.forEach((d, n) => {
		const has = (x: number, y: number) => x >= d.x && x <= d.right && y >= top && y <= low && d.on[y * d.width + x] === 1;
		for (let y = 0; y < height; y++)
			for (let x = 0; x < wide[n]; x++) {
				const [px, py] = [d.x + x - 1, top + y - 1];
				const near = [-1, 0, 1].some((i) => [-1, 0, 1].some((j) => has(px + i, py + j)));
				data[y * width + at[n] + x] = has(px, py) ? 255 : near ? 128 : 0;
			}
	});
	return { data, width, height, at, wide };
}

/** Draws what everyone loses and has left over the picture: all numbers and bars are one draw. */
export class Tallies {
	private readonly sheet = new Scene();
	private readonly flat = new OrthographicCamera();
	private readonly shape = new InstancedBufferGeometry();
	private readonly skin = new ShaderMaterial({ depthTest: false, depthWrite: false, vertexShader: vertex, fragmentShader: fragment, uniforms: { uSize: { value: new Vector2(1, 1) }, uDigits: { value: null } } });
	private readonly place = new InstancedBufferAttribute(new Float32Array((NUMBERS * DIGITS + BARS) * 4), 4);
	private readonly look = new InstancedBufferAttribute(new Float32Array((NUMBERS * DIGITS + BARS) * 4), 4);
	private readonly tint = new InstancedBufferAttribute(new Float32Array((NUMBERS * DIGITS + BARS) * 3), 3);
	private readonly colours = new Map<string, number[]>();
	private font: ReturnType<typeof digits> | null = null;
	private written = -1;
	/** Points too few to be shown yet, by who lost them. */
	private owed = new WeakMap<object, number>();
	private turn = 0;
	private count = 0;
	numbers: Number_[] = [];
	bars: Bar[] = [];
	private readonly on = new Vector3();

	constructor() {
		this.shape.setAttribute('position', new Float32BufferAttribute([0, 0, 0, 1, 0, 0, 1, 1, 0, 0, 1, 0], 3));
		// The picture is upside down to the pixels it is counted in.
		this.shape.setIndex([0, 2, 1, 0, 3, 2]);
		for (const [name, of] of Object.entries({ aPlace: this.place, aLook: this.look, aTint: this.tint })) this.shape.setAttribute(name, of);
		const mesh = new Mesh(this.shape, this.skin);
		mesh.frustumCulled = false;
		this.sheet.add(mesh);
	}

	/** Shows a hurt: with the last of the same body's if that was a moment ago. */
	add({ of, much, at, vital }: Hurt, whose: Whose): void {
		const all = (this.owed.get(of) ?? 0) + much;
		const whole = Math.floor(all + 0.05);
		this.owed.set(of, Math.max(0, all - whole));
		if (!whole) return;
		const last = this.numbers.filter((n) => n.of === of).at(-1);
		if (last && last.age < JOINS) {
			last.much += whole;
			last.vital ||= vital;
			return;
		}
		if (this.numbers.length === NUMBERS) this.numbers.shift();
		this.numbers.push({ of, at: at.clone(), whose, vital, much: whole, t: 0, age: 0, side: [-0.6, 0.7, 0, -1, 1][this.turn++ % 5] });
	}

	clear(): void {
		this.numbers = [];
		this.bars = [];
	}

	update(dt: number): void {
		let gone = false;
		for (const n of this.numbers) {
			n.t = Math.min(1, n.t + dt / LASTS);
			n.age += dt;
			gone ||= n.t === 1;
		}
		if (gone) this.numbers = this.numbers.filter((n) => n.t < 1);
	}

	private colour(hex: string): number[] {
		let c = this.colours.get(hex);
		// As it is written, since the picture is not turned from linear light either.
		if (!c) this.colours.set(hex, (c = new Color().setStyle(hex, '').toArray()));
		return c;
	}

	/** Where a point is in the picture, in pixels, and how far off, in metres; false if it is behind. */
	private find(at: Vector3, camera: PerspectiveCamera, width: number, height: number): number | false {
		const p = this.on.copy(at).applyMatrix4(camera.matrixWorldInverse);
		const far = -p.z;
		if (far < 0.1) return false;
		p.applyMatrix4(camera.projectionMatrix);
		p.set((p.x * 0.5 + 0.5) * width, (0.5 - p.y * 0.5) * height, 0);
		return far;
	}

	private lay(x: number, y: number, w: number, h: number, look: [number, number, number, number], tint: string): void {
		const i = this.count++;
		this.place.setXYZW(i, Math.round(x), Math.round(y), w, h);
		this.look.setXYZW(i, ...look);
		this.tint.set(this.colour(tint), i * 3);
	}

	/** Puts all of it where it is in a picture so large, with bars below `brow`. Returns how many pieces that is. */
	set(camera: PerspectiveCamera, width: number, height: number, font: ReturnType<typeof digits>, brow = 0): number {
		this.count = 0;
		const { on } = this;
		for (const b of this.bars.slice(0, BARS)) {
			const far = this.find(b.at, camera, width, height);
			if (far === false || (on.y < 0 && far >= CLOSE)) continue;
			const wide = Math.round(Math.min(WIDTHS[1], Math.max(WIDTHS[0], WIDE / far)) / 2) * 2;
			this.lay(on.x - wide / 2, Math.max(brow, on.y), wide, HIGH, [-1, b.left, b.was, b.much], BAR);
		}
		for (const n of this.numbers) {
			if (this.find(n.at, camera, width, height) === false) continue;
			const text = String(Math.min(999, n.much));
			const times = n.much >= GREAT ? 2 : 1;
			const ease = 1 - (1 - n.t) ** 2;
			const long = [...text].reduce((w, d) => w + font.wide[Number(d)] - 1, 1) * times;
			let x = Math.round(on.x + n.side * STRAYS * ease - long / 2);
			const y = on.y - RISES * ease - font.height * times;
			const tint = n.vital ? NUMBER[n.whose][times - 1] : DULL;
			for (const d of text) {
				const wide = font.wide[Number(d)];
				this.lay(x, y, wide * times, font.height * times, [font.at[Number(d)], times, 0, Math.min(1, (1 - n.t) / 0.3)], tint);
				x += (wide - 1) * times;
			}
		}
		return this.count;
	}

	/** The digits, written again once their face has come. */
	private letters(): ReturnType<typeof digits> {
		if (this.font && this.written === come) return this.font;
		this.font = digits();
		this.written = come;
		const { data, width, height } = this.font;
		const was = this.skin.uniforms.uDigits.value as DataTexture | null;
		was?.dispose();
		const page = new DataTexture(data, width, height, RedFormat);
		page.minFilter = page.magFilter = NearestFilter;
		page.unpackAlignment = 1;
		page.needsUpdate = true;
		this.skin.uniforms.uDigits.value = page;
		return this.font;
	}

	/** Has all it is drawn with made before it is wanted, or the first blow would stop the game. */
	ready(renderer: WebGLRenderer): void {
		this.letters();
		void renderer.compileAsync(this.sheet, this.flat);
	}

	draw(renderer: WebGLRenderer, camera: PerspectiveCamera, brow: number): void {
		if (!this.numbers.length && !this.bars.length) return;
		const font = this.letters();
		const { width, height } = renderer.domElement;
		(this.skin.uniforms.uSize.value as Vector2).set(width, height);
		if (!this.set(camera, width, height, font, brow)) return;
		for (const of of [this.place, this.look, this.tint]) {
			of.clearUpdateRanges();
			of.addUpdateRange(0, this.count * of.itemSize);
			of.needsUpdate = true;
		}
		this.shape.instanceCount = this.count;
		renderer.render(this.sheet, this.flat);
	}
}
