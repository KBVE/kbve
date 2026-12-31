// Ported from Small Magic 2.2.1 src/sigil.js (MIT, © 2026 Patch); see apps/chuckrpg/THIRD-PARTY.md.
import { BufferAttribute, BufferGeometry, Mesh, ShaderMaterial, Vector3, type Object3D } from 'three';
import { Cards } from './cards';
import type { Game } from './game';
import { runeSheet } from './runes';
import { ARCANE, BLOOD, COSTS, EARTH, FIRE, GATHERS, HOLY, ICE, SHADOW, STORM, VENOM, WIND, over, type Shades, type Spell } from './sorcery';

/** How far out it reaches, in metres: far enough that whoever stands in it sees its runes and does not have to look down. */
const REACH = 2.6;
/** How long a spell has to gather for its circle to be seen, in seconds. */
const SLOW = 0.6;
/** How long it is seen once the spell is let go, and once that is broken off, in seconds. */
const FLARES = 0.55;
const FADES = 0.25;
/** How fast it turns, in radians a second. */
const TURNS = 0.4;
/** How many runes come up out of it, in one second. */
const RISES = 9;
/** How much of that it fills until it flares out. */
const FILLS = 0.8;
/** How much of what stands on the ground it is drawn over, in metres: the grass, or only the unevenness of a floor. */
export const THROUGH = { grass: 0.5, floor: 0.06 };
/** How far it follows a slope up or down from whoever stands in it, in metres; indoors what is further is another floor. */
const STEP = { slope: 2.2, floor: 0.7 };

const [BANDS, SPOKES] = [4, 20];

/** The shades each spell's circle is drawn in, and how many corners its figure has. */
export const DRAWN: Record<Spell, { shades: Shades; corners: number }> = {
	'blood-spike': { shades: BLOOD, corners: 3 },
	fireball: { shades: FIRE, corners: 3 },
	ignite: { shades: FIRE, corners: 3 },
	'mending-light': { shades: HOLY, corners: 5 },
	heal: { shades: HOLY, corners: 5 },
	'holy-shield': { shades: HOLY, corners: 4 },
	'frost-nova': { shades: ICE, corners: 6 },
	'ice-shard': { shades: ICE, corners: 6 },
	'lightning-bolt': { shades: STORM, corners: 7 },
	'venom-bolt': { shades: VENOM, corners: 5 },
	'summon-minion': { shades: EARTH, corners: 8 },
	barrier: { shades: ARCANE, corners: 4 },
	whirlwind: { shades: WIND, corners: 9 },
	cleave: { shades: WIND, corners: 3 },
	rally: { shades: HOLY, corners: 6 },
	enrage: { shades: BLOOD, corners: 7 },
	'raise-dead': { shades: SHADOW, corners: 5 },
	'bone-spear': { shades: SHADOW, corners: 3 },
	'corpse-burst': { shades: SHADOW, corners: 8 },
	'dark-mending': { shades: SHADOW, corners: 4 },
	dismiss: { shades: SHADOW, corners: 3 },
};
/** Whether one takes long enough to gather for its circle to be seen. */
export const slow = (spell: Spell): boolean => GATHERS[spell] >= SLOW && COSTS[spell] > 0;

/** A clip-space depth as if the place were `through` metres nearer the eye, so that grass and bumps do not hide what lies on the ground. */
export const nearer = /* glsl */ `
float nearer(vec4 view, float through) {
	float far = -view.z;
	if (far < 0.1) return gl_Position.z;
	vec4 at = projectionMatrix * vec4(view.xyz * max(0.1 / far, 1.0 - through / length(view.xyz)), 1.0);
	return at.z / at.w * gl_Position.w;
}`;

/** Its corners as shares of how far it reaches, x and z each: a middle and rings about it. */
function disc(): { geometry: BufferGeometry; flat: Float32Array } {
	const count = 1 + BANDS * SPOKES;
	const flat = new Float32Array(count * 2);
	const index: number[] = [];
	for (let b = 1; b <= BANDS; b++)
		for (let s = 0; s < SPOKES; s++) {
			const a = (s / SPOKES) * Math.PI * 2;
			// Its last ring is a polygon that the round edge has to fit into.
			const r = (b / BANDS) * 1.013;
			flat.set([Math.sin(a) * r, Math.cos(a) * r], (1 + (b - 1) * SPOKES + s) * 2);
			const on = 1 + ((s + 1) % SPOKES);
			if (b === 1) index.push(0, 1 + s, on);
			else {
				const [inner, outer] = [(b - 2) * SPOKES, (b - 1) * SPOKES];
				index.push(inner + 1 + s, outer + 1 + s, inner + on, inner + on, outer + 1 + s, outer + on);
			}
		}
	const geometry = new BufferGeometry();
	geometry.setAttribute('position', new BufferAttribute(new Float32Array(count * 3), 3));
	geometry.setAttribute('uv', new BufferAttribute(flat, 2));
	geometry.setIndex(index);
	return { geometry, flat };
}

const vertexShader = /* glsl */ `
uniform float uThrough;
varying vec2 vAt;
${nearer}
void main() {
	vAt = uv;
	vec4 view = viewMatrix * vec4(position, 1.0);
	gl_Position = projectionMatrix * view;
	gl_Position.z = nearer(view, uThrough);
}`;
const fragmentShader = /* glsl */ `
uniform sampler2D uRunes;
uniform vec3 uCore;
uniform vec3 uMid;
uniform float uCorners;
uniform float uTurn;
uniform float uWritten;
uniform float uPower;
uniform float uWide;
varying vec2 vAt;
const float TAU = 6.2831853;
float px;
float line(float d, float w) {
	float ww = max(w, px * 0.75);
	return (1.0 - smoothstep(ww - px * 0.75, ww + px * 0.75, d)) * min(1.0, w / ww);
}
float glyph(float id, vec2 at) {
	vec2 in_ = step(vec2(0.0), at) * step(at, vec2(1.0));
	float g = mod(floor(id), 32.0);
	return textureLod(uRunes, (vec2(mod(g, 8.0), 3.0 - floor(g / 8.0)) + clamp(at, 0.0, 1.0)) / vec2(8.0, 4.0), 0.0).r * in_.x * in_.y;
}
float about(float a, float seg) { return a - floor(a / seg + 0.5) * seg; }
/** Rim, dial, two bands of runes, a figure with a star and a rosette in it, a roundel at each corner, and a heart. */
float circle(vec2 c) {
	float r = length(c), a = atan(c.y, c.x), seg = TAU / uCorners;
	float light = line(abs(r - 0.972), 0.02) + line(abs(r - 0.9), 0.008);
	float ta = (a + uTurn * 0.3) / TAU * 96.0;
	light += line(abs(fract(ta) - 0.5) / 96.0 * TAU * r, 0.006) * step(0.908, r) * step(r, step(mod(floor(ta), 8.0), 0.5) * 0.022 + 0.927);
	float k1 = (a + uTurn) / TAU * 22.0;
	light += glyph(floor(k1) * 5.0 + 3.0, vec2(fract(k1) * 1.16 - 0.08, (r - 0.757) / 0.13)) * 1.2;
	light += line(abs(r - 0.742), 0.008);
	light += line(abs(r - 0.705), 0.007) * step(0.36, fract((a - uTurn * 0.6) / TAU * 30.0));
	float a2 = a - uTurn * 0.7;
	float f = floor(a2 / seg + 0.5);
	float al = a2 - f * seg;
	vec2 corner = vec2(cos(al), sin(al)) * r;
	vec2 q = corner - vec2(0.66, 0.0);
	float dr = length(q);
	float clear = smoothstep(0.088, 0.1, dr) * step(r, 0.672);
	light += line(abs(r * cos(about(a2 + seg * 0.5, seg)) - cos(seg * 0.5) * 0.66), 0.009) * clear;
	float star = 9.0, rose = 9.0;
	for (float j = -1.0; j <= 1.0; j++) {
		float aj = al + seg * j;
		vec2 p = vec2(cos(aj), sin(aj)) * r;
		star = min(star, abs(p.x - cos(seg) * 0.66) + step(seg, abs(aj)) * 9.0);
		rose = min(rose, abs(length(p - vec2(0.33, 0.0)) - 0.33));
	}
	if (uCorners < 3.5) star = abs(r * cos(al) - cos(seg * 0.5) * 0.66);
	light += line(star, 0.008) * clear * 0.9 + line(rose, 0.006) * clear * step(0.37, r) * 0.55;
	light += line(abs(dr - 0.088), 0.008) + glyph(f * 7.0 + 11.0, vec2(q.y, q.x) / 0.125 + 0.5) * step(dr, 0.08);
	light += line(abs(r - 0.36), 0.01) + line(abs(r - 0.225), 0.007);
	float k2 = (a - uTurn * 1.3) / TAU * 12.0;
	light += glyph(floor(k2) * 3.0 + 17.0, vec2(fract(k2) * 1.2 - 0.1, (r - 0.238) / 0.1));
	light += line(abs(r * cos(about(a + uTurn * 1.1 + seg * 0.5, seg)) - cos(seg * 0.5) * 0.2), 0.007) * step(r, 0.205);
	light += (1.0 - smoothstep(0.035, 0.05, r)) * 1.5 + line(abs(r - 0.085), 0.006);
	// It is written from the rim inward, a pen's light going round each part.
	float zone = r > 0.89 ? 0.0 : r > 0.69 ? 1.0 : r > 0.345 ? 2.0 : 3.0;
	float done = clamp(uWritten * 4.0 - zone, 0.0, 1.0);
	float round_ = fract(a / TAU + zone * 0.27 + 0.5);
	float pen = done > 0.001 && done < 1.0 ? exp(-1600.0 * (round_ - done) * (round_ - done)) * 2.5 : 0.0;
	return light * (step(round_, done) + pen) * step(r, 1.0);
}
void main() {
	// Drawn in texels as wide as a wall's, but where they are smaller than the picture's own.
	float fine = max(fwidth(vAt.x), fwidth(vAt.y));
	float texel = 0.01875 / ${REACH.toFixed(2)};
	vec2 c = fine < texel ? (floor(vAt / texel) + 0.5) * texel : vAt;
	c /= uWide;
	px = max(max(fine, texel) / uWide, 0.004);
	float light = uWritten > 0.0 ? circle(c) : 0.0;
	light = floor(min(light, 1.5) * 4.0 + 0.5) / 4.0;
	// What it lights of the ground, brightest under its rim.
	float r = length(c);
	float floor_ = 0.16 * uWritten * smoothstep(1.0, 0.86, r) * (0.35 + r * r * 0.65);
	vec3 tint = mix(uMid, uCore, clamp(light - 0.45, 0.0, 0.85));
	gl_FragColor = vec4((tint * light + uMid * floor_) * uPower, min(1.0, light * 0.55 * uPower));
}`;

const AT = new Vector3();
const WAY = new Vector3();

/** The circle of runes on the ground about whoever gathers a spell that takes its time. It writes itself as the spell gathers, and flares out as that is let go. */
export class Circle {
	readonly meshes: Object3D[];
	readonly mesh: Mesh<BufferGeometry, ShaderMaterial>;
	private readonly cards = new Cards(40);
	private readonly flat: Float32Array;
	/** Where it was last laid. */
	private readonly laid = new Vector3(Infinity, 0, 0);
	/** How far it is written, and for how much longer it is seen once it no longer gathers, of how long, in seconds. */
	private written = 0;
	private left = 0;
	private long = FADES;
	private loosed = false;
	private spell: Spell = 'fireball';

	constructor(private readonly game: Game) {
		const { geometry, flat } = disc();
		this.flat = flat;
		this.mesh = new Mesh(
			geometry,
			new ShaderMaterial({
				...over,
				uniforms: { uRunes: { value: runeSheet() }, uCore: { value: new Vector3() }, uMid: { value: new Vector3() }, uCorners: { value: 3 }, uTurn: { value: 0 }, uWritten: { value: 0 }, uPower: { value: 0 }, uWide: { value: 1 }, uThrough: { value: 0 } },
				vertexShader,
				fragmentShader,
			}),
		);
		this.mesh.frustumCulled = false;
		this.mesh.visible = false;
		this.mesh.renderOrder = 1;
		this.meshes = [this.mesh, this.cards.mesh];
	}

	/** The spell is let go, or is whole. */
	looses(): void {
		if (this.written) [this.loosed, this.left, this.long] = [true, FLARES, FLARES];
	}

	/** Lays it over the ground as that lies about `foot`. */
	private lay({ x, y, z }: { x: number; y: number; z: number }): void {
		if (this.laid.distanceToSquared(AT.set(x, y, z)) < 1e-4) return;
		this.laid.copy(AT);
		const p = this.mesh.geometry.getAttribute('position') as BufferAttribute;
		for (let i = 0; i < p.count; i++) {
			const [px, pz] = [x + this.flat[i * 2] * REACH, z + this.flat[i * 2 + 1] * REACH];
			const high = this.game.ground.ground({ x: px, z: pz }, 0.05, y);
			const off = high - y;
			const step = this.game.outside ? Math.max(-STEP.slope, Math.min(STEP.slope, off)) : Math.abs(off) < STEP.floor ? off : 0;
			p.setXYZ(i, px, y + step + 0.03, pz);
		}
		p.needsUpdate = true;
	}

	/** `much` is how far `spell` has gathered, 0 when it has not, and `foot` where whoever gathers it stands. */
	show(dt: number, spell: Spell, much: number, foot: { x: number; y: number; z: number }): void {
		const { cards, mesh } = this;
		const { uCore, uCorners, uMid, uPower, uThrough, uTurn, uWide, uWritten } = mesh.material.uniforms;
		const gathers = much > 0 && slow(spell);
		if (gathers) {
			if (!this.written || spell !== this.spell || this.left) {
				const { corners, shades } = DRAWN[spell];
				uCore.value.set(...shades[0]);
				uMid.value.set(...shades[1]);
				uCorners.value = corners;
			}
			[this.spell, this.written, this.left, this.loosed] = [spell, Math.min(1, much * 1.1 + 0.03), 0, false];
			this.lay(foot);
			if (Math.random() < dt * RISES * (0.3 + much)) {
				const a = Math.random() * Math.PI * 2;
				const { x, y, z } = this.laid;
				cards.add('rune', AT.set(x + Math.sin(a) * REACH * FILLS * 0.82, y + 0.15, z + Math.cos(a) * REACH * FILLS * 0.82), WAY.set(0, 0.45 + 0.4 * Math.random(), 0), 1.1, 0.2, DRAWN[spell].shades[Math.random() < 0.4 ? 0 : 1]);
			}
		} else if (this.written && !this.left) [this.left, this.long] = [FADES, FADES];
		if (this.left) {
			this.left = Math.max(0, this.left - dt);
			if (!this.left) this.written = 0;
		}
		mesh.visible = this.written > 0;
		cards.update(dt);
		if (!mesh.visible) return;
		const gone = gathers ? 0 : 1 - this.left / this.long;
		uTurn.value += dt * TURNS * (1 + 5 * gone);
		uWritten.value = this.loosed ? 1 : this.written;
		uWide.value = this.loosed ? FILLS + (1 - FILLS) * (1 - (1 - gone) ** 3) : FILLS;
		uPower.value = this.loosed ? 1.7 * (1 - gone) ** 1.4 : (0.65 + 0.45 * this.written) * (1 - gone);
		uThrough.value = this.game.outside ? THROUGH.grass : THROUGH.floor;
	}

	dispose(): void {
		for (const m of this.meshes) m.removeFromParent();
		this.mesh.geometry.dispose();
		this.mesh.material.dispose();
		this.cards.dispose();
	}
}
