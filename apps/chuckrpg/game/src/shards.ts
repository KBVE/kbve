import { BufferAttribute, BufferGeometry, DoubleSide, Mesh, Vector3, type Texture } from 'three';
import { surface } from './psx';
import { TILES } from './room';

/** Chips that can be in the air or on the floor at once. Past it, the oldest go. */
const MOST = 72;
const LASTS = 2.5;

/** What flies off something struck: loose triangles in one draw. */
export class Shards {
	readonly mesh: Mesh;
	private readonly chips = Array.from({ length: MOST }, () => ({ at: new Vector3(), speed: new Vector3(), size: 0, left: 0, spin: 0 }));
	private next = 0;
	/** How high the ground they land on is. */
	floor = 0;

	/** `tiles` is how many the picture has side by side. */
	constructor(
		map: Texture,
		private readonly tiles = TILES,
	) {
		const g = new BufferGeometry();
		g.setAttribute('position', new BufferAttribute(new Float32Array(MOST * 9), 3));
		g.setAttribute('normal', new BufferAttribute(new Float32Array(MOST * 9).map((_, i) => (i % 3 === 1 ? 1 : 0)), 3));
		g.setAttribute('uv', new BufferAttribute(new Float32Array(MOST * 6), 2));
		const material = surface({ map });
		material.side = DoubleSide;
		this.mesh = new Mesh(g, material);
		this.mesh.frustumCulled = false;
		this.mesh.visible = false;
	}

	/** `way` is the way the blow travels, `tile` what they are chips of, and `size` how big they are next to most. */
	burst(at: Vector3, way: Vector3, many: number, tile: number, size = 1): void {
		const uv = this.mesh.geometry.getAttribute('uv') as BufferAttribute;
		uv.needsUpdate = true;
		const spread = () => (Math.random() - 0.5) * 3;
		for (let i = 0; i < many; i++) {
			const n = this.next++ % MOST;
			const c = this.chips[n];
			const [u, v] = [0.1 + Math.random() * 0.6, 0.1 + Math.random() * 0.5];
			for (let k = 0; k < 3; k++) uv.setXY(n * 3 + k, (tile + u + (k === 1 ? 0.06 : 0)) / this.tiles, v + (k === 2 ? 0.06 : 0));
			c.at.copy(at).add(new Vector3(spread(), spread(), spread()).multiplyScalar(0.15));
			c.at.y = Math.max(this.floor + 0.05, c.at.y);
			c.speed.copy(way).multiplyScalar(Math.random() * 2).add(new Vector3(spread(), 1 + Math.random() * 2, spread()));
			c.size = (0.03 + Math.random() * 0.07) * size;
			c.left = LASTS;
			c.spin = Math.random() * 6;
		}
	}

	/** `eye` is where they are seen from, which they are smaller near, as one would fill the view. */
	update(dt: number, eye?: Vector3): void {
		if (!this.chips.some((c) => c.left > 0)) return void (this.mesh.visible = false);
		this.mesh.visible = true;
		const p = this.mesh.geometry.getAttribute('position') as BufferAttribute;
		this.chips.forEach((c, i) => {
			c.left -= dt;
			const lying = c.at.y <= this.floor + 0.02;
			if (c.left > 0 && !lying) {
				c.speed.y -= 9.8 * dt;
				c.at.addScaledVector(c.speed, dt);
				c.at.y = Math.max(this.floor + 0.02, c.at.y);
				c.spin += dt * 12;
			}
			const s = c.left > 0 ? c.size * Math.min(1, c.left * 3) * (eye ? Math.min(1, c.at.distanceTo(eye) / 0.9) ** 2 : 1) : 0;
			for (let k = 0; k < 3; k++) {
				const a = c.spin + (k * Math.PI * 2) / 3;
				p.setXYZ(i * 3 + k, c.at.x + Math.cos(a) * s, c.at.y + (lying ? 0 : Math.sin(a + i) * s), c.at.z + Math.sin(a) * s);
			}
		});
		p.needsUpdate = true;
	}
}
