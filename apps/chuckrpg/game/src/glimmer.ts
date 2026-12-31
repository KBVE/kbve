import { DataTexture, LinearFilter, RGFormat, Vector3, type Vector4 } from 'three';
import { CELL, type Cells, type Spot, type Torch } from './dungeon';

/** How many texels it has a side, and how wide each is, in metres: two to a cell, so that none lies across a wall's face. */
export const SIDE = 56;
export const WIDE = CELL / 2;
/** How far a fire's light is seen on the stone, and that of one that hangs in a hall, in metres. */
const REACH = 11;
const HUNG = 17;
/** How high over its floor a place is lit as, in metres. */
const CHEST = 1;
/** How bright a texel can be. */
const MOST = 2;
/** How many fires are worked out a frame at most. */
const EACH = 2;
/** From how far off a fire's light starts to fade and where it is gone, in metres: before what it lies on is first built. */
const FADES = [19, 25.5];

/** A shut door by a fire, or an open one. */
export interface Gate extends Spot {
	shut: () => boolean;
}

/** What one fire lights: texels of the world from `x`, `z`, so many `across`. */
interface Pool {
	x: number;
	z: number;
	across: number;
	lit: Float32Array;
	gates: Gate[];
	state: string;
}

/** One fire, how much of its light no lamp gives, and how bright it is. */
export interface Fire {
	torch: Torch;
	left: number;
	bright: number;
}

const told = (gates: Gate[]) => gates.map((g) => (g.shut() ? 1 : 0)).join('');

/** What a fire lights of the floor about it, as far as walls and shut doors let it. */
export function pool(torch: Torch, open: Cells, gates: Gate[]): Pool {
	const reach = torch.hangs ? HUNG : REACH;
	const half = Math.ceil(reach / WIDE);
	const across = half * 2 + 1;
	const [x, z] = [Math.floor(torch.x / WIDE) - half, Math.floor(torch.z / WIDE) - half];
	const shut = new Set(gates.filter((g) => g.shut()).map((g) => `${Math.floor(g.x / CELL)},${Math.floor(g.z / CELL)}`));
	const clear = (cx: number, cz: number) => open(cx, cz) && !shut.has(`${cx},${cz}`);
	const lit = new Float32Array(across * across);
	for (let j = 0; j < across; j++)
		for (let i = 0; i < across; i++) {
			const to = { x: (x + i + 0.5) * WIDE, z: (z + j + 0.5) * WIDE };
			const [dx, dz] = [to.x - torch.x, to.z - torch.z];
			const flat = Math.hypot(dx, dz);
			const near = 1 - Math.hypot(flat, torch.y - CHEST) / reach;
			if (near <= 0 || !open(Math.floor(to.x / CELL), Math.floor(to.z / CELL))) continue;
			const steps = Math.ceil(flat / 0.4);
			let free = true;
			// The last cell may be a door's own, whose near side is lit.
			for (let k = 1; free && k < steps; k++) {
				const [cx, cz] = [Math.floor((torch.x + (dx * k) / steps) / CELL), Math.floor((torch.z + (dz * k) / steps) / CELL)];
				free = clear(cx, cz);
			}
			if (free) lit[j * across + i] = near * near * 0.6;
		}
	// Into the rock by one, or light would fade toward every wall.
	const full = lit.slice();
	for (let j = 1; j < across - 1; j++)
		for (let i = 1; i < across - 1; i++) {
			if (open(Math.floor(((x + i + 0.5) * WIDE) / CELL), Math.floor(((z + j + 0.5) * WIDE) / CELL))) continue;
			let most = 0;
			for (let b = -1; b <= 1; b++) for (let a = -1; a <= 1; a++) most = Math.max(most, lit[(j + b) * across + i + a]);
			full[j * across + i] = most;
		}
	return { x, z, across, lit: full, gates, state: told(gates) };
}

/** The light of every fire about the player on the stone, from above: first what no lamp gives of it, then all of it. */
export class Glimmer {
	readonly map: DataTexture;
	private readonly pools = new WeakMap<Torch, Pool>();
	private readonly sums = [new Float32Array(SIDE * SIDE), new Float32Array(SIDE * SIDE)];

	constructor(
		private readonly open: Cells,
		private readonly gates: (by: Torch, reach: number) => Gate[],
	) {
		this.map = new DataTexture(new Uint8Array(SIDE * SIDE * 2), SIDE, SIDE, RGFormat);
		this.map.magFilter = this.map.minFilter = LinearFilter;
	}

	/** Works it out about somewhere. `over` is told where in the world it lies: its corner, one over its width, and how much its whitest is. */
	update(at: Spot, fires: Fire[], over: Vector4): void {
		const [x0, z0] = [Math.floor(at.x / WIDE) - SIDE / 2, Math.floor(at.z / WIDE) - SIDE / 2];
		over.set(x0 * WIDE, z0 * WIDE, 1 / (SIDE * WIDE), MOST);
		const [rest, all] = this.sums;
		rest.fill(0);
		all.fill(0);
		let made = 0;
		for (const { torch, left, bright } of fires) {
			const far = Math.hypot(torch.x - at.x, torch.z - at.z);
			const much = bright * Math.min(1, Math.max(0, (FADES[1] - far) / (FADES[1] - FADES[0])));
			if (much <= 0) continue;
			let own = this.pools.get(torch);
			if ((!own || own.state !== told(own.gates)) && made < EACH) {
				made++;
				own = pool(torch, this.open, own?.gates ?? this.gates(torch, torch.hangs ? HUNG : REACH));
				this.pools.set(torch, own);
			}
			if (!own) continue;
			for (let j = Math.max(0, z0 - own.z); j < own.across && own.z + j < z0 + SIDE; j++)
				for (let i = Math.max(0, x0 - own.x); i < own.across && own.x + i < x0 + SIDE; i++) {
					const lit = own.lit[j * own.across + i] * much;
					const to = (own.z + j - z0) * SIDE + own.x + i - x0;
					all[to] += lit;
					rest[to] += lit * left;
				}
		}
		const data = this.map.image.data as Uint8Array;
		for (let i = 0; i < rest.length; i++) {
			data[i * 2] = Math.min(255, (rest[i] / MOST) * 255);
			data[i * 2 + 1] = Math.min(255, (all[i] / MOST) * 255);
		}
		this.map.needsUpdate = true;
	}
}

/** For a vertex shader: the light of fires without lamps at a place whose face looks along `n`, and how much of the dark is left there. */
export const glimmer = (colour: Vector3) => /* glsl */ `
uniform sampler2D uGlimmer;
uniform vec4 uGlimmerAt;
vec3 glimmers(vec3 at, vec3 n, out float dark) {
	dark = 1.0;
	if (uGlimmerAt.w <= 0.0) return vec3(0.0);
	// A wall is lit as the floor before it is.
	vec2 lit = textureLod(uGlimmer, (at.xz + n.xz * ${(WIDE / 2).toFixed(2)} - uGlimmerAt.xy) * uGlimmerAt.z, 0.0).rg * uGlimmerAt.w;
	dark = 1.0 - 0.75 * smoothstep(0.02, 0.45, lit.g);
	return vec3(${colour.toArray().map((v) => v.toFixed(2)).join(', ')}) * lit.r;
}`;
