import { Bone, BufferAttribute, BufferGeometry, MeshBasicMaterial, Object3D, Scene, Skeleton, SkinnedMesh, Vector3 } from 'three';
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js';
import { describe, expect, it, vi } from 'vitest';
import { collide, ground, struck } from './room';
import { Coat, Spray, Stains } from './blood';
import type { Foe } from './foe';
import { Gore, MOST } from './gore';
import { Anatomy, CUTS, Piece, Remains, Seams, blow, cutAt, insideOf, lost, organ, short, without, type Flayed } from './sever';
import { Loose } from './verlet';

/** A closed eight-sided arm lying along +X from a shoulder, skinned to its bones. */
function arm(): { mesh: SkinnedMesh; bones: Bone[] } {
	const at = [0, 0.1, 0.4, 0.65, 0.75];
	const names = ['spine_04', 'upperarm_l', 'lowerarm_l', 'hand_l', 'middle_03_l'];
	const bones = names.map((name, i) => {
		const b = new Bone();
		b.name = name;
		b.position.x = i ? at[i] - at[i - 1] : 0;
		return b;
	});
	bones.forEach((b, i) => i && bones[i - 1].add(b));
	const [position, skin, weight, index]: number[][] = [[], [], [], []];
	const rings = 33;
	const put = (x: number, y: number, z: number) => {
		position.push(x, y, z);
		const k = Math.max(0, at.filter((a) => a <= x).length - 1);
		const t = k < 4 ? Math.max(0, ((x - at[k]) / (at[k + 1] - at[k]) - 0.8) / 0.4) : 0;
		skin.push(k, Math.min(4, k + 1), 0, 0);
		weight.push(1 - t, t, 0, 0);
	};
	for (let r = 0; r < rings; r++) for (let s = 0; s < 8; s++) put((r / (rings - 1)) * 0.8, Math.cos((s * Math.PI) / 4) * 0.05, Math.sin((s * Math.PI) / 4) * 0.05);
	put(0, 0, 0);
	put(0.8, 0, 0);
	for (let s = 0; s < 8; s++) {
		const n = (s + 1) % 8;
		for (let r = 0; r + 1 < rings; r++) {
			const [a, b, c, d] = [r * 8 + s, r * 8 + n, (r + 1) * 8 + n, (r + 1) * 8 + s];
			index.push(a, b, c, a, c, d);
		}
		index.push(rings * 8, n, s, rings * 8 + 1, (rings - 1) * 8 + s, (rings - 1) * 8 + n);
	}
	const g = new BufferGeometry();
	g.setAttribute('position', new BufferAttribute(Float32Array.from(position), 3));
	g.setAttribute('normal', new BufferAttribute(new Float32Array(position.length), 3));
	g.setAttribute('uv', new BufferAttribute(new Float32Array((position.length / 3) * 2), 2));
	g.setAttribute('skinIndex', new BufferAttribute(Uint16Array.from(skin), 4));
	g.setAttribute('skinWeight', new BufferAttribute(Float32Array.from(weight), 4));
	g.setIndex(index);
	const mesh = new SkinnedMesh(g, new MeshBasicMaterial());
	mesh.add(bones[0]);
	mesh.updateMatrixWorld(true);
	mesh.bind(new Skeleton(bones));
	return { mesh, bones };
}

const corners = ({ skin, flesh }: Flayed) =>
	[skin, flesh].flatMap((g) => {
		const p = g.getAttribute('position');
		return Array.from({ length: (g.index ?? p).count }, (_, i) => new Vector3().fromBufferAttribute(p, g.index ? g.index.getX(i) : i));
	});
/** Its volume, and how many edges have no triangle on their other side. */
function solid(f: Flayed): { volume: number; holes: number } {
	const c = corners(f);
	const edges = new Map<string, number>();
	const key = (v: Vector3) => v.toArray().map((x) => Math.round(x * 1e5)).join();
	let volume = 0;
	for (let i = 0; i < c.length; i += 3) {
		const t = c.slice(i, i + 3);
		volume += t[0].dot(t[1].clone().cross(t[2])) / 6;
		t.forEach((v, k) => {
			const [a, b] = [key(v), key(t[(k + 1) % 3])];
			if (a === b) return;
			if (edges.get(`${b}|${a}`)) edges.set(`${b}|${a}`, edges.get(`${b}|${a}`)! - 1);
			else edges.set(`${a}|${b}`, (edges.get(`${a}|${b}`) ?? 0) + 1);
		});
	}
	return { volume, holes: [...edges.values()].reduce((s, n) => s + n, 0) };
}

describe('a body taken apart', () => {
	it('takes what is whole off at the joint, with what lies back past it, and what hangs from either of two', () => {
		const { mesh } = arm();
		const at = { slant: 0, r: 0.05, to: 'hand_l' };
		const seams = new Seams([{ ...at, limb: 'head', bone: 'lowerarm_l', at: 0.9, whole: true }, { ...at, limb: 'a', bone: 'hand_l', to: 'middle_03_l', at: 0.5 }, { ...at, limb: 'b', bone: 'hand_l', to: 'middle_03_l', at: 0.7 }], [{ limbs: ['head', 'a'], end: 'hand_l' }, { limbs: ['head', 'b'], end: 'hand_l' }]);
		expect(seams.beyond).toEqual([0b111, 0b010, 0b100]);
		const { skin } = new Anatomy(mesh.geometry, mesh.skeleton, seams).piece(0, 0);
		const xs = [...skin.index!.array].map((k) => skin.getAttribute('position').getX(k));
		// Its plane is at 0.625, and its bone begins at 0.4.
		expect(Math.min(...xs)).toBeLessThan(0.45);
	});

	it('is closed at both ends of what came off whole', () => {
		const { mesh } = arm();
		const seams = new Seams([{ slant: 0, r: 0.05, to: 'hand_l', limb: 'head', bone: 'lowerarm_l', at: 0.9, whole: true }]);
		const taken = new Anatomy(mesh.geometry, mesh.skeleton, seams);
		const [left, off] = [solid(taken.body(1)), solid(taken.piece(0, 0))];
		expect([left.holes, off.holes]).toEqual([0, 0]);
		expect(left.volume + off.volume).toBeCloseTo(solid(taken.body(0)).volume, 6);
	});

	const { mesh } = arm();
	const anatomy = new Anatomy(mesh.geometry, mesh.skeleton);
	const whole = solid(anatomy.body(0));

	it('is whole until it loses something', () => {
		expect(whole.holes).toBe(0);
		expect(anatomy.body(0).flesh.getAttribute('position').count).toBe(0);
	});

	it('leaves two closed halves that make up the whole, at every cut', () => {
		for (const n of CUTS.flatMap((c, i) => (/arm_l|hand_l/.test(c.limb) ? [i] : []))) {
			const left = solid(anatomy.body(without(0, n)));
			const off = solid(anatomy.piece(n, 0));
			expect([left.holes, off.holes]).toEqual([0, 0]);
			expect(off.volume).toBeGreaterThan(0);
			expect(left.volume + off.volume).toBeCloseTo(whole.volume, 6);
		}
	});

	it('takes off only what is still there', () => {
		const [hand, upper] = [cutAt('hand_l', 0), cutAt('upperarm_l', 0)];
		const handless = without(0, hand);
		const armless = without(handless, upper);
		expect([lost(handless, 'hand_l'), lost(handless, 'forearm_l'), lost(armless, 'forearm_l')]).toEqual([true, false, true]);
		const parts = [anatomy.piece(hand, 0), anatomy.piece(upper, handless), anatomy.body(armless)].map(solid);
		expect(parts.map((p) => p.holes)).toEqual([0, 0, 0]);
		expect(parts.reduce((s, p) => s + p.volume, 0)).toBeCloseTo(whole.volume, 6);
	});

	it('is cut where it is struck, and what is left again nearer the body', () => {
		const at = (t: number, gone = 0) => CUTS[cutAt('forearm_l', t, gone)].at;
		expect([at(0), at(0.4), at(1)]).toEqual([0.1, 0.42, 0.75]);
		const n = cutAt('forearm_l', 0.4);
		const gone = without(0, n);
		expect([lost(gone, 'forearm_l'), short(gone, 'forearm_l'), lost(gone, 'hand_l'), short(gone, 'upperarm_l')]).toEqual([false, true, true, false]);
		expect(at(0.4, gone)).toBe(0.1);
		const again = cutAt('upperarm_l', 0.6, gone);
		const rest = without(gone, again);
		const parts = [anatomy.piece(n, 0), anatomy.piece(again, gone), anatomy.body(rest)].map(solid);
		expect(parts.map((p) => p.holes)).toEqual([0, 0, 0]);
		expect(parts.reduce((s, p) => s + p.volume, 0)).toBeCloseTo(whole.volume, 6);
		expect(cutAt('hand_l', 0.5, gone)).toBe(-1);
	});

	it('closes each of two bones side by side, and not the gap between them', () => {
		const pair = mergeGeometries([mesh.geometry.clone().translate(0, 0, 0.1), mesh.geometry.clone().translate(0, 0, -0.1)]);
		const both = new Anatomy(pair, mesh.skeleton);
		const n = cutAt('forearm_l', 0.4);
		for (const f of [both.body(without(0, n)), both.piece(n, 0)]) {
			expect(solid(f).holes).toBe(0);
			const z = f.flesh.getAttribute('position');
			expect(z.count).toBeGreaterThan(0);
			for (let i = 0; i < z.count; i++) expect(Math.abs(z.getZ(i))).toBeGreaterThan(0.04);
		}
	});

	it('comes off in the pose and place it was cut in', () => {
		const { mesh: posed, bones } = arm();
		const root = new Object3D();
		root.position.set(1, 1.4, 2);
		root.scale.setScalar(0.7);
		root.add(posed);
		bones[1].rotation.z = -0.8;
		bones[2].rotation.y = 0.5;
		root.updateMatrixWorld(true);
		const flayed = anatomy.piece(cutAt('upperarm_l', 0), 0);
		const p = new Piece(posed, cutAt('upperarm_l', 0), 0, flayed, new MeshBasicMaterial(), [new Vector3(), new Vector3()], { collide, ground, struck });
		p.figure.updateMatrixWorld(true);
		const before = new SkinnedMesh(flayed.skin, posed.material);
		root.add(before);
		before.updateMatrixWorld(true);
		before.bind(posed.skeleton, posed.bindMatrix);
		before.updateMatrixWorld(true);
		posed.skeleton.update();
		p.skin.skeleton.update();
		for (const i of [...new Set(flayed.skin.index!.array)]) {
			const [a, b] = [before, p.skin].map((m) => m.getVertexPosition(i, new Vector3()).applyMatrix4(m.matrixWorld));
			expect(a.distanceTo(b)).toBeLessThan(1e-5);
		}
	});
});

describe('a blow', () => {
	it('takes a limb off when it is a full one that ruins it, or falls on one already hanging', () => {
		expect(blow('upperarm_l', 3, 1)).toBe('holds');
		expect(blow('upperarm_l', 1, 1)).toBe('off');
		expect(blow('upperarm_l', 0.5, 0.5)).toBe('limp');
		expect(blow('upperarm_l', 0, 0.5)).toBe('off');
		expect(blow('chest', 0, 1)).toBe('limp');
	});
});

describe('a falling limb', () => {
	it('keeps its length, comes to rest lying on the floor, and inside the walls', () => {
		for (const [x, z, vx] of [[0, 0, 1], [6.6, 0, 4], [-6.5, -5.9, -1], [0, 0, 0]]) {
			const [a, b] = [new Vector3(x, 1.4, z), new Vector3(x + 0.1, 0.9, z)];
			const t = new Loose([a, b].map((at) => ({ at, r: 0.05 })), [{ a: 0, b: 1 }], [new Vector3(vx, 1, 0.3), new Vector3(vx * 1.5, 2, 0)], { collide, ground, struck });
			const far = a.distanceTo(b);
			for (let i = 0; i < 60 * 8; i++) {
				t.update(1 / 60);
				expect(Math.min(a.y, b.y)).toBeGreaterThan(0.049);
				expect(Math.max(Math.abs(a.x), Math.abs(b.x))).toBeLessThan(6.96);
			}
			expect(t.still).toBe(true);
			expect(a.distanceTo(b)).toBeCloseTo(far, 2);
			if (x >= 0) expect(Math.max(a.y, b.y)).toBeLessThan(0.12);
		}
	});
});

describe('a skeleton', () => {
	it('loses a limb without a drop of blood, where a bandit sheds some', () => {
		const shed = [true, false].map((bleeds) => {
			const { mesh } = arm();
			const world = new Scene().add(mesh);
			const spray = new Spray(struck, new Stains());
			const drops = vi.spyOn(spray, 'shed');
			const gore = new Gore(world, spray, { collide, ground, struck });
			const foe = { gone: 0, bleeds, blood: new Coat(8, 8), lose: (cut: number) => void (foe.gone = without(foe.gone, cut)) } as unknown as Foe;
			gore.sever(foe, new Remains(mesh, new Anatomy(mesh.geometry, mesh.skeleton), new MeshBasicMaterial()), cutAt('forearm_l', 0.4), new Vector3(1, 1, 0));
			for (let i = 0; i < 60; i++) gore.update(1 / 60, new Vector3());
			expect(gore.count).toBe(1);
			return drops.mock.calls.length;
		});
		expect(shed[0]).toBeGreaterThan(1);
		expect(shed[1]).toBe(0);
	});
});

describe('a foe that is let go', () => {
	it('takes its own pieces with it and leaves the others', () => {
		const world = new Scene();
		const gore = new Gore(world, new Spray(struck, new Stains()), { collide, ground, struck });
		const made = [0, 1].map(() => {
			const { mesh } = arm();
			const figure = new Object3D();
			figure.add(mesh);
			world.add(figure);
			const foe = { gone: 0, blood: new Coat(8, 8), lose: (cut: number) => void (foe.gone = without(foe.gone, cut)) } as unknown as Foe;
			return { foe, figure, remains: new Remains(mesh, new Anatomy(mesh.geometry, mesh.skeleton), new MeshBasicMaterial()) };
		});
		for (const { foe, remains } of made) {
			gore.sever(foe, remains, cutAt('hand_l', 0), new Vector3(1, 1, 0));
			gore.sever(foe, remains, cutAt('upperarm_l', 0), new Vector3(1, 1, 0));
		}
		expect(gore.count).toBe(4);
		expect(world.children.length).toBe(6);
		gore.forget(made[0].foe);
		made[0].remains.dispose();
		expect(gore.count).toBe(2);
		expect(world.children.length).toBe(4);
		expect(made[0].figure.children[0].parent!.children.length).toBe(1);
		for (let i = 0; i < 30; i++) gore.update(1 / 60, new Vector3());
		expect(gore.count).toBe(2);
	});
});

describe('what lies about', () => {
	it('stays until there is far too much, and then the furthest from the player goes, not the last nor one that is carried', () => {
		const world = new Scene();
		const gore = new Gore(world, new Spray(struck, new Stains()), { collide, ground, struck });
		const off = (x: number) => {
			const { mesh } = arm();
			const figure = new Object3D();
			figure.position.x = x;
			figure.add(mesh);
			world.add(figure);
			figure.updateMatrixWorld(true);
			const foe = { gone: 0, blood: new Coat(8, 8), lose: (cut: number) => void (foe.gone = without(foe.gone, cut)) } as unknown as Foe;
			gore.sever(foe, new Remains(mesh, new Anatomy(mesh.geometry, mesh.skeleton), new MeshBasicMaterial()), cutAt('hand_l', 0), new Vector3());
			return foe;
		};
		gore.update(0, { x: 0, y: 0, z: 0 });
		const at = { x: 0, z: 0 };
		const [first, far] = [off(1), off(40)];
		for (let i = 2; i < MOST; i++) off(2);
		expect(gore.count).toBe(MOST);
		const last = off(60);
		expect(gore.count).toBe(MOST);
		expect([first, far, last].map((f) => gore.near(f, at, 100))).toEqual([true, false, true]);
	});
});

describe('the inside of a limb', () => {
	it('is of its own kind', () => {
		expect(['head', 'tail', 'fore_l', 'hind_r', 'shin_l', 'forearm_r', 'thigh_l', 'upperarm_r'].map(insideOf)).toEqual(['neck', 'tail', 'pair', 'pair', 'pair', 'pair', 'bone', 'bone']);
	});

	it('has in a neck the cord behind, and the windpipe hollow before the backbone', () => {
		const [cord, spine, wind] = [-0.56, -0.28, 0.46].map((x) => organ('neck', x, 0)!);
		expect(Math.min(...cord)).toBeGreaterThan(100);
		expect(Math.min(...spine)).toBeGreaterThan(100);
		expect(Math.max(...wind)).toBeLessThan(40);
		expect(organ('neck', 0.85, 0.3)).toBeNull();
	});

	it('is on a part of the page of its own', () => {
		const { mesh } = arm();
		const cut = (limb: string) => {
			const seams = new Seams([{ slant: 0, r: 0.05, to: 'hand_l', limb, bone: 'lowerarm_l', at: 0.5 }]);
			const uv = new Anatomy(mesh.geometry, mesh.skeleton, seams).piece(0, 0).flesh.getAttribute('uv');
			return [Math.min, Math.max].map((of) => of(...Array.from({ length: uv.count }, (_, i) => uv.getX(i))));
		};
		['upperarm_l', 'forearm_l', 'head', 'tail'].forEach((limb, n) => {
			const [from, to] = cut(limb);
			expect(from).toBeGreaterThan(n / 4);
			expect(to).toBeLessThan((n + 1) / 4);
		});
	});
});
