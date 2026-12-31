import { Bone, BoxGeometry, CylinderGeometry, Float32BufferAttribute, Mesh, MeshBasicMaterial, Object3D, Raycaster, Skeleton, SkinnedMesh, Uint16BufferAttribute, Vector3, type BufferAttribute, type WebGLRenderer } from 'three';
import { describe, expect, it } from 'vitest';
import { Coat, Spray, Stains, splats } from './blood';
import { HALF, HIGH, struck } from './room';
import { Chambers } from './chambers';
import { Warren } from './warren';

const v = (x: number, y: number, z: number) => new Vector3(x, y, z);
const corners = (s: Stains) => {
	const { geometry } = s.mesh;
	const p = geometry.getAttribute('position') as BufferAttribute;
	return Array.from({ length: geometry.drawRange.count }, (_, i) => new Vector3().fromBufferAttribute(p, i));
};

describe('what a drop lands on', () => {
	it('is the first face in its way, facing it', () => {
		expect(struck(v(0, 1, 0), v(0, -1, 0))).toMatchObject({ at: { x: 0, y: 0, z: 0 }, normal: { x: 0, y: 1, z: 0 } });
		expect(struck(v(0, 1, 0), v(20, 1, 0))).toMatchObject({ at: { x: HALF }, normal: { x: -1 } });
		expect(struck(v(0, 1, 3), v(20, 1, 3))).toMatchObject({ at: { x: 2.6 }, normal: { x: -1 }, lo: { x: 2.6, z: 2.6 }, hi: { x: 2.6, y: HIGH, z: 3.4 } });
		expect(struck(v(6, 1, 3), v(0, 1, 3))).toMatchObject({ at: { x: 3.4 }, normal: { x: 1 } });
		expect(struck(v(-6.5, 2, -6.5), v(-6.5, 0, -6.5))).toMatchObject({ at: { y: 1 }, normal: { y: 1 } });
		expect(struck(v(0, 1, 0), v(0, 0.5, 0))).toBeNull();
	});
});

describe('a stain', () => {
	it('goes with what it lay on, and those beside it stay', () => {
		const s = new Stains();
		for (const x of [0, 0.5, 2]) s.add(struck(v(x, 1, 0), v(x, -1, 0))!, v(0, -1, 0), 0.05);
		const each = s.total / 3;
		s.clear(v(-0.2, 0.005, -0.2), v(0.6, 1, 0.2));
		expect(s.total).toBeCloseTo(each, 12);
	});

	it('lies flat on its face, seen from the front, and never past its edge', () => {
		for (const [from, to] of [[v(0, 1, 2.62), v(4, 1, 2.62)], [v(0, 0.05, 3), v(4, 0.05, 3)], [v(-5.95, 2, -6.25), v(-5.95, 0.5, -6.25)], [v(-6.5, 3, 0), v(-8, 3.39, 0)]]) {
			const face = struck(from, to)!;
			for (let i = 0; i < 20; i++) {
				const s = new Stains();
				s.add(face, to.clone().sub(from), 0.1 + i * 0.05);
				const c = corners(s);
				for (const q of c)
					for (const k of ['x', 'y', 'z'] as const) {
						expect(q[k]).toBeGreaterThan(face.lo[k] - 1e-5);
						expect(q[k]).toBeLessThan(face.hi[k] + 1e-5);
					}
				expect(c.length).toBeGreaterThan(2);
				for (let k = 0; k < c.length; k += 3) {
					const turn = c[k + 1].clone().sub(c[k]).cross(c[k + 2].clone().sub(c[k]));
					if (turn.length() > 1e-7) expect(turn.normalize().dot(face.normal)).toBeCloseTo(1);
				}
			}
		}
	});

	it('takes the oldest one’s place when there are too many', () => {
		const s = new Stains();
		const face = struck(v(0, 1, 0), v(0, -1, 0))!;
		for (let i = 0; i < 2000; i++) s.add(face, v(0, -1, 0), 0.1);
		expect(s.count).toBe(512);
		expect(corners(s).length).toBeLessThanOrEqual(512 * 24);
	});

	it('has shapes that stay inside their own tile', () => {
		const t = splats();
		const border = Array.from(t.keys()).filter((i) => i < 128 || i >= 31 * 128 || i % 32 === 0 || i % 32 === 31);
		expect(border.every((i) => t[i] === 0)).toBe(true);
		expect(t.some((x) => x > 200)).toBe(true);
	});
});

describe('a spray', () => {
	it('leaves a stain for every drop, though a second cut follows the first', () => {
		const stains = new Stains();
		const spray = new Spray(struck, stains);
		spray.start(v(0, 1.2, -2.6), v(0.6, 0, -0.8));
		for (let i = 0; i < 12; i++) spray.update(1 / 60);
		spray.start(v(0, 1.2, -2.6), v(-0.6, 0, -0.8));
		for (let i = 0; i < 200; i++) spray.update(1 / 60);
		expect(stains.count).toBe(44);
		expect(spray.mesh.visible).toBe(false);
	});

	it('lets a drop go that cannot be laid, rather than try it again every frame', () => {
		let tried = 0;
		const spray = new Spray(struck, { add: () => { throw new Error(`${++tried}`); } });
		spray.shed(v(0, 0.01, 0), v(0, -2, 0), 0, 1e-9);
		let failed = 0;
		for (let i = 0; i < 60; i++) try { spray.update(1 / 60); } catch { failed++; }
		expect([tried, failed]).toEqual([1, 1]);
	});
});

describe('a stain on a broken level', () => {
	it('lies on the stone as it is drawn, wherever it lands', () => {
		const look = new MeshBasicMaterial();
		const warren = new Warren(3);
		const chambers = new Chambers(warren, look, look);
		const { start } = warren;
		chambers.update(start, 4);
		chambers.group.updateMatrixWorld(true);
		const ray = new Raycaster();
		let [bent, bare] = [0, 0];
		for (let i = 0; i < 120; i++) {
			const y = 1 - (2 * (i + 0.5)) / 120;
			const way = v(Math.cos(i * 2.4) * Math.sqrt(1 - y * y), y, Math.sin(i * 2.4) * Math.sqrt(1 - y * y));
			const eye = v(start.x, 1.6, start.z);
			const face = warren.footing.struck(eye, eye.clone().addScaledVector(way, 9));
			if (!face) continue;
			const s = new Stains(chambers.skin);
			s.add(face, way, 0.12);
			const c = corners(s);
			if (!c.length) bare++;
			for (let k = 0; k < c.length; k += 3) {
				const [a, b, d] = c.slice(k, k + 3);
				const n = b.clone().sub(a).cross(d.clone().sub(a));
				if (n.length() < 1e-5) continue;
				n.normalize();
				if (n.dot(face.normal) < 0.99) bent++;
				const middle = a.clone().add(b).add(d).divideScalar(3);
				ray.set(middle.clone().addScaledVector(n, 0.01), n.clone().negate());
				ray.far = 0.02;
				expect(ray.intersectObject(chambers.group).some((h) => Math.abs(h.distance - 0.01) < 1e-3)).toBe(true);
			}
		}
		expect(bent).toBeGreaterThan(5);
		expect(bare).toBeLessThan(3);
	});

	const wells = (does: (at: { x: number; z: number }, warren: Warren, chambers: Chambers) => void) => {
		const look = new MeshBasicMaterial();
		const warren = new Warren(3);
		const chambers = new Chambers(warren, look, look);
		const all = Array.from({ length: 169 }, (_, i) => warren.block((i % 13) - 6, Math.floor(i / 13) - 6).props.filter((p) => p.kind === 'well')).flat();
		expect(all.length).toBeGreaterThan(0);
		for (const at of all.slice(0, 3)) {
			chambers.update(at, 4);
			chambers.group.updateMatrixWorld(true);
			does(at, warren, chambers);
		}
	};

	it('lies about a well, and not on its water', () => {
		wells(({ x, z }, warren, chambers) => {
			const stains = new Stains(chambers.skin);
			const spray = new Spray(warren.footing.struck, stains);
			for (const [dx, dz] of [[1, 0], [0, 1], [-1, 0], [0, -1]]) spray.start(v(x + dx, 1.2, z + dz), v(-dx, 0, -dz));
			for (let i = 0; i < 200; i++) spray.update(1 / 60);
			expect(stains.count).toBeGreaterThan(20);
			expect(corners(stains).length).toBeGreaterThan(0);
			expect(spray.mesh.visible).toBe(false);
		});
	});

	it('is left about a well by fire too', () => {
		wells(({ x, z }, warren, chambers) => {
			const soot = new Stains(chambers.skin, undefined, true);
			for (let i = 0; i < 8; i++) {
				const at = v(x + Math.cos(i * 0.785) * 1.1, 1, z + Math.sin(i * 0.785) * 1.1);
				const face = warren.footing.struck(at, at.clone().setY(-1))!;
				soot.add(face, v(0.1, -1, 0), 0.3);
			}
			expect(soot.count).toBe(8);
			expect(corners(soot).length).toBeGreaterThan(0);
		});
	});
});

describe('a cut on a body', () => {
	const renderer = { autoClear: true, getRenderTarget: () => null, setRenderTarget() {}, render() {} } as unknown as WebGLRenderer;
	const cut = (coat: Coat, mesh: Mesh, on: Object3D, at: Vector3) => coat.paint(renderer, mesh, { at, along: v(0.08, 0, 0), size: 0.05, drip: 0.1, flecks: 0.15, from: v(0, 0, -1), on });

	it('goes where its bone goes, bleeds outward, and gives just what was in it', () => {
		const [coat, body, bone] = [new Coat(8, 8), new Mesh(new BoxGeometry()), new Object3D()];
		body.add(bone);
		cut(coat, body, bone, v(0, 1, 0.1));
		cut(coat, body, bone, v(0, 1.02, 0.1));
		cut(coat, body, bone, v(0, 0.2, 0.1));
		expect(coat.marks.length).toBe(2);
		const { load } = coat;
		bone.position.x = 3;
		bone.rotation.y = Math.PI / 2;
		const from = coat.source(renderer, coat.marks[0]);
		bone.updateWorldMatrix(true, false);
		expect(from.at()!.distanceTo(v(3.1, 1, 0))).toBeLessThan(1e-6);
		expect(from.out!().distanceTo(v(1, 0, 0))).toBeLessThan(1e-6);
		let got = 0;
		for (let i = 0; i < 200; i++) got += from.take(from.flow! / 60);
		expect([from.at(), from.take(1)]).toEqual([null, 0]);
		expect(got).toBeCloseTo((load * 2) / 3, 9);
		expect(coat.load).toBeCloseTo(load / 3, 9);
	});

	it('comes off a skin in beads too, all over where it lay, and none is made or lost', () => {
		const g = new CylinderGeometry(0.1, 0.1, 0.6, 24, 24);
		const { count } = g.attributes.position;
		g.setAttribute('skinIndex', new Uint16BufferAttribute(new Uint16Array(count * 4), 4));
		g.setAttribute('skinWeight', new Float32BufferAttribute(Array.from({ length: count }, () => [1, 0, 0, 0]).flat(), 4));
		const [body, bone, coat] = [new SkinnedMesh(g, new MeshBasicMaterial()), new Bone(), new Coat(8, 8)];
		body.add(bone);
		body.bind(new Skeleton([bone]));
		cut(coat, body, bone, v(0, 0, 0.1));
		const { load } = coat;
		bone.position.set(0, 1, 2);
		bone.updateMatrixWorld(true);
		const from = coat.source(renderer, coat.marks[0]);
		const beads: Vector3[] = [];
		let [got, frames] = [0, 0];
		while (from.at() && frames++ < 600) {
			got += from.take(from.flow! / 60);
			for (const b of from.beads!()) {
				got += b.volume;
				expect(b.volume).toBeGreaterThan(0);
				beads.push(b.at());
			}
		}
		expect(got).toBeCloseTo(load, 10);
		expect(frames / 60).toBeGreaterThan(0.8);
		expect(frames / 60).toBeLessThan(1.3);
		expect(beads.length).toBeGreaterThan(6);
		for (const b of beads) {
			expect(Math.hypot(b.x, b.z - 2)).toBeCloseTo(0.1, 5);
			expect(b.distanceTo(v(0, 1, 2.1))).toBeLessThan(0.16);
			expect(b.z).toBeGreaterThan(2);
		}
	});

	it('goes with a limb that comes off, and is out of reach once that is cleared away', () => {
		const [coat, body, bone, piece, room] = [new Coat(8, 8), new Mesh(new BoxGeometry()), new Object3D(), new Object3D(), new Object3D()];
		body.add(bone);
		room.add(piece);
		piece.position.set(0, 1, 0);
		cut(coat, body, bone, v(0, 1, 0.1));
		cut(coat, body, bone, v(0, 0.2, 0.1));
		coat.part((_, at) => at.sub(v(0, 0.5, 0)).y > 0, piece, new Mesh());
		piece.position.set(5, 0, 0);
		piece.updateWorldMatrix(true, false);
		const [a, b] = coat.marks.map((m) => coat.source(renderer, m));
		expect(a.at()!.distanceTo(v(5, 0, 0.1))).toBeLessThan(1e-6);
		expect(b.at()!.distanceTo(v(0, 0.2, 0.1))).toBeLessThan(1e-6);
		piece.removeFromParent();
		expect(a.at()).toBeNull();
	});
});
