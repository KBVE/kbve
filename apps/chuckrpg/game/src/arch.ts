import type { Spot } from './dungeon';
import { BackSide, BoxGeometry, Mesh, type PlaneGeometry, ShaderMaterial, Vector3, type BufferGeometry } from 'three';
import { ashlar } from './ashlar';
import { DEEP, JAMB, LINTEL, OPEN, STANDS } from './doorway';
import { Portal } from './portal';
import { scene as shared } from './psx';
import { Builder, Tile } from './room';
import { mouths, stairs, top } from './stairs';
import { FRONT } from './valley';

/** How far the opening is from the wall, in metres: just further than the wall keeps whoever walks, so that they go through it and not up to it. */
export const OUT = 0.33;
/** How far behind it its picture hangs, in metres, or an eye that goes through would see past its edge. */
const BEHIND = 0.3;

/** A box without its front: from before it and from within it covers the opening, and no more. */
function hollow(): PlaneGeometry {
	const box = new BoxGeometry(OPEN.w - 0.004, OPEN.h - 0.004, BEHIND).translate(0, 0, -BEHIND / 2);
	const index = [...box.index!.array];
	// Its fifth side is the front.
	index.splice(24, 6);
	box.setIndex(index).clearGroups();
	return box as unknown as PlaneGeometry;
}
const UP = new Vector3(0, 1, 0);

/** A doorway that another place is seen through, or only its `air` from far off. */
export class Arch extends Portal {
	private readonly shown: { value: number };

	/** `at` is the foot of the wall behind it, and it looks out along `yaw`, as a body is turned. */
	constructor(at: Vector3, yaw: number, air: readonly [number, number, number], tint: Vector3, lit: number) {
		const shown = { value: 0 };
		const mesh = new Mesh(
			hollow(),
			new ShaderMaterial({
				side: BackSide,
				uniforms: { uBeyond: shared.uBeyond, uShown: shown, uAir: { value: new Vector3(...air) } },
				vertexShader: 'void main() { gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }',
				// What has no alpha is not darkened by `Shade`, which has been over it already.
				fragmentShader: /* glsl */ `
uniform sampler2D uBeyond;
uniform float uShown;
uniform vec3 uAir;
void main() {
	gl_FragColor = vec4(mix(uAir, texture2D(uBeyond, gl_FragCoord.xy / vec2(textureSize(uBeyond, 0))).rgb, uShown), 0.0);
}`,
			}),
		);
		super(false, mesh);
		this.shown = shown;
		mesh.position.set(at.x + Math.sin(yaw) * OUT, at.y + OPEN.h / 2, at.z + Math.cos(yaw) * OUT);
		mesh.rotation.y = yaw;
		mesh.frustumCulled = true;
		this.wanted = true;
		this.open = 1;
		Object.assign(this.glow, { tint, lit });
		this.glow.at.copy(mesh.position).add(new Vector3(Math.sin(yaw) * 0.5, 0.3, Math.cos(yaw) * 0.5));
	}

	/** What is seen of it from far off. */
	get air(): Vector3 {
		return (this.mesh.material as ShaderMaterial).uniforms.uAir.value;
	}

	/** Whether what is beyond it is drawn this frame. */
	set shows(yes: boolean) {
		this.shown.value = yes ? 1 : 0;
	}

	/** Whether someone at `from`, who walks `by` in a frame or would if nothing held them, goes through. */
	override takes(from: Spot, by: Spot): boolean {
		const { position, rotation } = this.mesh;
		const [sin, cos] = [Math.sin(rotation.y), Math.cos(rotation.y)];
		const [x, z] = [from.x - position.x, from.z - position.z];
		const nearer = -(by.x * sin + by.z * cos);
		const off = x * sin + z * cos;
		return nearer > 1e-4 && off > -0.5 && off - nearer < 0 && Math.abs(x * cos - z * sin) < OPEN.w / 2;
	}

	/** The same as of any portal, but it has one side. */
	override map(at: Vector3, to: Portal): { at: Vector3; turn: number } {
		const turn = to.mesh.rotation.y - this.mesh.rotation.y + Math.PI;
		return { at: at.clone().sub(this.mesh.position).applyAxisAngle(UP, turn).add(to.mesh.position), turn };
	}

	/** Just as far beyond the other as `at` is before this, or who goes through would see all jump. */
	override exit(at: Vector3, to: Portal): { at: Vector3; turn: number } {
		return this.map(at, to);
	}

	/** Where something that flies from one place to another goes into the opening, or null. */
	crosses(from: Vector3, to: Vector3): Vector3 | null {
		const { position, rotation } = this.mesh;
		const way = new Vector3(Math.sin(rotation.y), 0, Math.cos(rotation.y));
		const [a, b] = [from, to].map((p) => p.clone().sub(position).dot(way));
		if (a < 0 || b >= 0) return null;
		const at = from.clone().lerp(to, a / (a - b));
		const { x, y, z } = at.clone().sub(position);
		return Math.abs(x * way.z - z * way.x) < OPEN.w / 2 && Math.abs(y) < OPEN.h / 2 ? at : null;
	}

	/** Whether someone's eye is before it and within `range` metres. */
	faces(eye: Vector3, range: number): boolean {
		const { position, rotation } = this.mesh;
		const [x, z] = [eye.x - position.x, eye.z - position.z];
		return x * Math.sin(rotation.y) + z * Math.cos(rotation.y) > -BEHIND && Math.hypot(x, z) < range;
	}
}

/**
 * The stones round the opening, with the wall behind them at z = 0, their feet so far `down`, and so far out as they `stand`. Their
 * grain is laid from the opening, so that it goes on through it: it runs the other way, as `way` says, on the stones of the other side.
 */
function stones(b: Builder, way: 1 | -1, down = 0, stand = STANDS): Builder {
	const half = OPEN.w / 2;
	const out = way * (stand - OUT);
	for (const side of [-1, 1]) {
		const [inner, outer] = [side * half, side * (half + JAMB)];
		ashlar(b, new Vector3(Math.min(inner, outer), -down, -0.2), new Vector3(Math.max(inner, outer), OPEN.h, stand), Tile.rock, { at: out - way * half + side * way * 0.9, way: side * way }, { at: 1, way: 1 }, false);
	}
	ashlar(b, new Vector3(-half - JAMB, OPEN.h, -0.2), new Vector3(half + JAMB, OPEN.h + LINTEL, stand), Tile.rock, { at: 1.2, way }, { at: out - way * OPEN.h, way });
	return b;
}

export const within = (): BufferGeometry => stones(new Builder(), -1).build();

/** How many slabs lie along the top of a barrow's front, and the great stones beside it, from the nearest: how wide, how high, how far back and how deep. */
const SLABS = 4;
const BESIDE = [[0.8, 2.2, -0.05, 0.9], [0.85, 1.3, -0.4, 0.8], [0.7, 0.6, -0.75, 0.7]];

/** The front of a barrow, with the ground behind it. */
export function without(): BufferGeometry {
	const { w, h, d, cap } = FRONT;
	const b = stones(new Builder(), 1, 0.8, DEEP).box(0, -1, -d / 2, w, h + 1, d, Tile.brick);
	for (let k = 0; k < SLABS; k++) {
		const x = (k / SLABS - 0.5) * w;
		ashlar(b, new Vector3(x, h, -d - cap.behind), new Vector3(x + w / SLABS, h + cap.high, cap.ahead), Tile.rock, { at: k * 0.7, way: 1 }, { at: k * 1.1, way: 1 });
	}
	for (const side of [-1, 1]) {
		let x = w / 2;
		for (const [i, [wide, high, front, deep]] of BESIDE.entries()) {
			const [near, far] = [side * x, side * (x + wide)];
			ashlar(b, new Vector3(Math.min(near, far), -1, front - deep), new Vector3(Math.max(near, far), high, front), Tile.rock, { at: i * 0.9 + side, way: 1 }, { at: i * 0.5, way: 1 });
			x += wide;
		}
	}
	return b.build();
}

/** A way out: the foot of the wall it is in, and the way it looks out of that. */
interface Out {
	at: Vector3;
	yaw: number;
}

/** The ways out of a dungeon's first floor, at the top of the stairs from each: the first is by where the player starts. */
export const exits = (seed: number): Out[] =>
	mouths(seed).map(([bx, bz]) => ({ at: top(stairs(seed, bx, bz).find((s) => s.from < 0)!), yaw: Math.PI }));
