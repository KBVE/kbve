import { BufferAttribute, BufferGeometry, Matrix4, Vector3, type Mesh } from 'three';
import type { Skin } from './decal';

/** The side of a cell, in metres. */
const CELL = 0.5;
/** How many triangles are put in their cells at a time. */
const STEP = 3000;
/** How far under or over a stain what it lies on may be, in metres: the beams of a wall stand out of it. */
const DEEP = 0.12;

/** Where something in the valley stands. */
export interface Stood {
	x: number;
	y: number;
	z: number;
	yaw: number;
	size?: number;
}

/** What something is made of as it is drawn, for blood to land on: its triangles, by the cells they are in. */
export class Shell {
	/** Each corner of each triangle, and how much of the open air it sees. */
	private corners = new Float32Array(0);
	private open = new Float32Array(0);
	private starts = new Uint32Array(0);
	private ids = new Uint32Array(0);
	private readonly lo = new Vector3(Infinity, Infinity, Infinity);
	private readonly n = [0, 0, 0];
	/** How far from its middle it reaches along the ground, in metres. */
	reach = 0;
	/** Whether all of it is there. */
	whole = false;

	/** Takes in `meshes` bit by bit, as there may be a hundred thousand triangles in a house. Those above `top` are left out. */
	*take(meshes: readonly Mesh[], top = Infinity): Generator<void> {
		const parts = meshes.map(({ geometry: g, matrixWorld }) => ({ g, matrixWorld, count: (g.index?.count ?? g.getAttribute('position').count) / 3 }));
		const most = parts.reduce((sum, p) => sum + p.count, 0);
		const [corners, open] = [new Float32Array(most * 9), new Float32Array(most * 3)];
		const [at, hi] = [new Vector3(), new Vector3(-Infinity, -Infinity, -Infinity)];
		let n = 0;
		for (const { g, matrixWorld, count } of parts) {
			const [p, sky] = [g.getAttribute('position'), g.getAttribute('aOpen')];
			for (let t = 0; t < count; t++) {
				let low = Infinity;
				for (let k = 0; k < 3; k++) {
					const i = g.index ? g.index.getX(t * 3 + k) : t * 3 + k;
					at.fromBufferAttribute(p, i).applyMatrix4(matrixWorld).toArray(corners, n * 9 + k * 3);
					open[n * 3 + k] = sky ? sky.getX(i) : 1;
					low = Math.min(low, at.y);
				}
				if (low > top) continue;
				for (let k = 0; k < 3; k++) {
					at.fromArray(corners, n * 9 + k * 3);
					this.lo.min(at);
					hi.max(at);
				}
				if (++n % STEP === 0) yield;
			}
		}
		this.corners = corners.slice(0, n * 9);
		this.open = open.slice(0, n * 3);
		this.reach = Math.hypot(Math.max(-this.lo.x, hi.x), Math.max(-this.lo.z, hi.z));
		for (let k = 0; k < 3; k++) this.n[k] = n ? Math.floor((hi.getComponent(k) - this.lo.getComponent(k)) / CELL) + 1 : 0;
		const starts = new Uint32Array(this.n[0] * this.n[1] * this.n[2] + 1);
		for (let t = 0; t < n; t++) {
			this.over(t, (c) => starts[c + 1]++);
			if (t % STEP === STEP - 1) yield;
		}
		for (let c = 1; c < starts.length; c++) starts[c] += starts[c - 1];
		const next = starts.slice();
		this.ids = new Uint32Array(starts[starts.length - 1]);
		for (let t = 0; t < n; t++) {
			this.over(t, (c) => (this.ids[next[c]++] = t));
			if (t % STEP === STEP - 1) yield;
		}
		this.starts = starts;
		this.whole = true;
	}

	private over(t: number, each: (cell: number) => void): void {
		const { corners: p } = this;
		const box = [Infinity, Infinity, Infinity, -Infinity, -Infinity, -Infinity];
		for (let k = 0; k < 9; k++) {
			box[k % 3] = Math.min(box[k % 3], p[t * 9 + k]);
			box[3 + (k % 3)] = Math.max(box[3 + (k % 3)], p[t * 9 + k]);
		}
		this.cells(box, each);
	}

	/** Each cell a box reaches into. */
	private cells(box: readonly number[], each: (cell: number) => void): void {
		const from = [0, 1, 2].map((k) => Math.max(0, Math.floor((box[k] - this.lo.getComponent(k)) / CELL)));
		const to = [0, 1, 2].map((k) => Math.min(this.n[k] - 1, Math.floor((box[3 + k] - this.lo.getComponent(k)) / CELL)));
		for (let y = from[1]; y <= to[1]; y++) for (let z = from[2]; z <= to[2]; z++) for (let x = from[0]; x <= to[0]; x++) each((y * this.n[2] + z) * this.n[0] + x);
	}

	/** The share of the way from `a` to `b`, as it has them, at which that first goes through it, with the way its face looks; or null. */
	private crossed(a: Vector3, b: Vector3): { t: number; normal: Vector3 } | null {
		const { corners: p, ids, starts } = this;
		const way = b.clone().sub(a);
		// A cell's length at a time, so that what is far along is only looked at if nothing is nearer.
		const steps = Math.max(1, Math.ceil(way.length() / CELL));
		let [least, best] = [1, -1];
		for (let s = 0; s < steps && best < 0; s++) {
			const [u, v] = [s / steps, (s + 1) / steps];
			const ends = [a.x + way.x * u, a.y + way.y * u, a.z + way.z * u, a.x + way.x * v, a.y + way.y * v, a.z + way.z * v];
			this.cells([0, 1, 2].map((k) => Math.min(ends[k], ends[k + 3])).concat([0, 1, 2].map((k) => Math.max(ends[k], ends[k + 3]))), (c) => {
				for (let i = starts[c]; i < starts[c + 1]; i++) {
					const o = ids[i] * 9;
					const [e1x, e1y, e1z] = [p[o + 3] - p[o], p[o + 4] - p[o + 1], p[o + 5] - p[o + 2]];
					const [e2x, e2y, e2z] = [p[o + 6] - p[o], p[o + 7] - p[o + 1], p[o + 8] - p[o + 2]];
					const [hx, hy, hz] = [way.y * e2z - way.z * e2y, way.z * e2x - way.x * e2z, way.x * e2y - way.y * e2x];
					const det = e1x * hx + e1y * hy + e1z * hz;
					if (Math.abs(det) < 1e-12) continue;
					const [sx, sy, sz] = [a.x - p[o], a.y - p[o + 1], a.z - p[o + 2]];
					const f = (sx * hx + sy * hy + sz * hz) / det;
					if (f < 0 || f > 1) continue;
					const [qx, qy, qz] = [sy * e1z - sz * e1y, sz * e1x - sx * e1z, sx * e1y - sy * e1x];
					const g = (way.x * qx + way.y * qy + way.z * qz) / det;
					if (g < 0 || f + g > 1) continue;
					const t = (e2x * qx + e2y * qy + e2z * qz) / det;
					if (t >= 0 && t < least) [least, best] = [t, ids[i]];
				}
			});
		}
		if (best < 0) return null;
		const normal = this.facing(best, new Vector3());
		return { t: least, normal: normal.dot(way) > 0 ? normal.negate() : normal };
	}

	private facing(t: number, to: Vector3): Vector3 {
		const { corners: p } = this;
		const o = t * 9;
		return to.set(p[o + 3] - p[o], p[o + 4] - p[o + 1], p[o + 5] - p[o + 2]).cross(EDGE.set(p[o + 6] - p[o], p[o + 7] - p[o + 1], p[o + 8] - p[o + 2])).normalize();
	}

	/** Where a line first meets it as it stands at `on`, and what a stain there lies on. */
	struck(from: Vector3, to: Vector3, on: Stood): { at: Vector3; normal: Vector3; skin: Skin } | null {
		if (!this.whole) return null;
		const place = placed(on);
		const back = place.clone().invert();
		const met = this.crossed(from.clone().applyMatrix4(back), to.clone().applyMatrix4(back));
		if (!met) return null;
		const normal = met.normal.transformDirection(place);
		return { at: from.clone().lerp(to, met.t), normal, skin: this.skin(on, normal) };
	}

	/** What a stain on a face of it that looks along `normal` is cut out of. Its picture coordinate says how much of the open air each corner sees. */
	skin(on: Stood, normal: Vector3, deep = DEEP): Skin {
		return (lo, hi, each) => {
			if (!this.whole) return;
			const place = placed(on);
			const middle = lo.clone().add(hi).multiplyScalar(0.5).applyMatrix4(place.clone().invert());
			const half = lo.distanceTo(hi) / 2 / (on.size ?? 1);
			const some = new Set<number>();
			this.cells([middle.x - half, middle.y - half, middle.z - half, middle.x + half, middle.y + half, middle.z + half], (c) => {
				for (let i = this.starts[c]; i < this.starts[c + 1]; i++) some.add(this.ids[i]);
			});
			const [position, facing, uv, index]: number[][] = [[], [], [], []];
			const [p, n] = [new Vector3(), new Vector3()];
			for (const t of some) {
				this.facing(t, n).transformDirection(place);
				// A roof is one sheet, and is stained on whichever side was hit.
				const turned = n.dot(normal) < 0;
				if (turned) n.negate();
				const first = position.length / 3;
				for (let k = 0; k < 3; k++) {
					p.fromArray(this.corners, t * 9 + k * 3).applyMatrix4(place);
					position.push(p.x, p.y, p.z);
					facing.push(n.x, n.y, n.z);
					uv.push(this.open[t * 3 + k], 0);
				}
				index.push(first, first + (turned ? 2 : 1), first + (turned ? 1 : 2));
			}
			if (!index.length) return;
			const g = new BufferGeometry().setAttribute('position', new BufferAttribute(new Float32Array(position), 3)).setAttribute('normal', new BufferAttribute(new Float32Array(facing), 3)).setAttribute('uv', new BufferAttribute(new Float32Array(uv), 2)).setIndex(index);
			each(g, null, Array.from({ length: index.length / 3 }, (_, i) => i * 3), deep, deep);
		};
	}
}

const EDGE = new Vector3();
const placed = ({ x, y, z, yaw, size = 1 }: Stood): Matrix4 => new Matrix4().makeRotationY(yaw).scale(new Vector3(size, size, size)).setPosition(x, y, z);
