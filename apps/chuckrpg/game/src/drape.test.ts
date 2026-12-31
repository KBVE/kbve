import { Bone, BufferGeometry, Float32BufferAttribute, Group, Line3, Skeleton, SkinnedMesh, Uint16BufferAttribute, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { COLS, Drape, ROWS, astride, hang } from './drape';
import { Anatomy } from './sever';

/** Hips a metre up, a leg under them, and a sheet behind from the back down to the calves, its lower half on the thigh. */
function cloaked() {
	const pelvis = Object.assign(new Bone(), { name: 'pelvis' });
	const thigh = Object.assign(new Bone(), { name: 'thigh_l' });
	const calf = Object.assign(new Bone(), { name: 'calf_l' });
	const foot = Object.assign(new Bone(), { name: 'foot_l' });
	const ball = Object.assign(new Bone(), { name: 'ball_l' });
	pelvis.position.set(0, 1, 0);
	thigh.position.set(0.1, -0.05, 0);
	calf.position.set(0, -0.45, 0);
	foot.position.set(0, -0.45, 0);
	ball.position.set(0, -0.05, 0.15);
	pelvis.add(thigh);
	thigh.add(calf);
	calf.add(foot);
	foot.add(ball);
	const bones = [pelvis, thigh, calf, foot, ball];
	const at: number[] = [];
	const joints: number[] = [];
	const weights: number[] = [];
	for (let r = 0; r <= 10; r++)
		for (let c = 0; c <= 4; c++) {
			const y = 1.4 - r * 0.1;
			at.push(-0.25 + c * 0.125, y, -0.15);
			joints.push(0, 1, 0, 0);
			weights.push(...(y < 1 ? [0.3, 0.7, 0, 0] : [1, 0, 0, 0]));
		}
	const geometry = new BufferGeometry();
	geometry.setAttribute('position', new Float32BufferAttribute(at, 3));
	geometry.setAttribute('normal', new Float32BufferAttribute(at.map((_, i) => (i % 3 === 2 ? -1 : 0)), 3));
	geometry.setAttribute('uv', new Float32BufferAttribute(new Array((at.length / 3) * 2).fill(0), 2));
	geometry.setAttribute('skinIndex', new Uint16BufferAttribute(joints, 4));
	geometry.setAttribute('skinWeight', new Float32BufferAttribute(weights, 4));
	const figure = new Group();
	const mesh = new SkinnedMesh(geometry);
	figure.add(mesh, pelvis);
	figure.updateMatrixWorld(true);
	const skeleton = new Skeleton(bones);
	mesh.bind(skeleton);
	hang(geometry, skeleton, mesh.bindMatrixInverse);
	return { figure, mesh, geometry, thigh, calf, foot, ball };
}

describe('a cloak', () => {
	it('hangs from the hips, not the legs, and knows where each corner is on its sheet', () => {
		const { geometry } = cloaked();
		const [joints, weights, drape] = ['skinIndex', 'skinWeight', 'aDrape'].map((n) => geometry.getAttribute(n));
		for (let i = 0; i < joints.count; i++) {
			const on = [0, 1, 2, 3].filter((k) => weights.getComponent(i, k) > 0).map((k) => joints.getComponent(i, k));
			expect(on).toEqual([0]);
			expect(weights.getComponent(i, 0)).toBeCloseTo(1);
		}
		const v = (i: number) => drape.getY(i);
		expect(v(0)).toBe(0);
		expect(v(5 * 4)).toBe(0);
		expect(v(5 * 10)).toBeCloseTo(1);
		expect(drape.getX(5 * 10)).toBe(0);
		expect(drape.getX(5 * 10 + 4)).toBe(1);
	});

	it('keeps its place on the sheet once it can come apart with whoever wears it', () => {
		const { geometry, mesh } = cloaked();
		const worn = new Anatomy(geometry, mesh.skeleton).body(0).skin;
		expect(Array.from(worn.getAttribute('aDrape').array)).toEqual(Array.from(geometry.getAttribute('aDrape').array));
	});

	it('hangs still on someone standing, trails behind someone going, and is pushed off a leg kicked back', () => {
		const { figure, mesh, thigh, calf, foot } = cloaked();
		const drape = new Drape(mesh);
		const hem = COLS * (ROWS - 1) + Math.floor(COLS / 2);
		let now = 0;
		const run = (seconds: number, each: () => void = () => {}) => {
			for (let t = 0; t < seconds; t += 1 / 60) {
				each();
				figure.updateMatrixWorld(true);
				drape.update((now += 1 / 60));
			}
		};
		run(1);
		for (const o of drape.offsets) expect(o.length()).toBeLessThan(0.02);

		run(0.5, () => (figure.position.z += 2 / 60));
		const trail = drape.offsets[hem].z;
		expect(trail).toBeLessThan(-0.03);
		run(3);
		expect(Math.abs(drape.offsets[hem].z)).toBeLessThan(Math.abs(trail));

		thigh.rotation.x = 0.9;
		run(1);
		expect(Math.max(...drape.offsets.map((o) => o.length()))).toBeGreaterThan(0.03);
		const [knee, ankle] = [calf, foot].map((b) => new Vector3().setFromMatrixPosition(b.matrixWorld));
		const hip = new Vector3().setFromMatrixPosition(thigh.matrixWorld);
		for (const p of (drape as unknown as { at: Vector3[] }).at.slice(COLS))
			for (const [a, b] of [[hip, knee], [knee, ankle]]) expect(new Line3(a, b).closestPointToPoint(p, true, new Vector3()).distanceTo(p)).toBeGreaterThan(0.07);
		expect(drape.offsets.every((o) => Number.isFinite(o.x + o.y + o.z))).toBe(true);
		expect(drape.offsets.slice(0, COLS).every((o) => o.length() < 1e-6)).toBe(true);
		expect(new Vector3().copy(drape.offsets[hem]).length()).toBeLessThan(0.6);
	});

	it('stays as it hangs on someone who lies on their back, rather than sinking into the ground', () => {
		const { figure, mesh, thigh } = cloaked();
		const drape = new Drape(mesh);
		thigh.rotation.x = -0.5;
		let now = 0;
		for (let t = 0; t < 3; t += 1 / 60) {
			figure.rotation.x = -Math.min(Math.PI / 2, t * 2);
			figure.updateMatrixWorld(true);
			drape.update((now += 1 / 60));
		}
		for (const o of drape.offsets) expect(o.length()).toBeLessThan(0.02);
	});

	it('is pushed back off a heel kicked up behind in a run, between its points as well as at them', () => {
		const { figure, mesh, thigh, calf, foot, ball } = cloaked();
		const drape = new Drape(mesh);
		let now = 0;
		for (let t = 0; t < 1; t += 1 / 60) {
			thigh.rotation.x = 0.4 * Math.min(1, t * 4);
			calf.rotation.x = 1.9 * Math.min(1, t * 4);
			figure.updateMatrixWorld(true);
			drape.update((now += 1 / 60));
		}
		const at = (drape as unknown as { at: Vector3[] }).at;
		const [knee, ankle, toe] = [calf, foot, ball].map((b) => new Vector3().setFromMatrixPosition(b.matrixWorld));
		expect(toe.y).toBeGreaterThan(0.45);
		const near = (p: Vector3) => Math.min(...[[knee, ankle], [ankle, toe]].map(([a, b]) => new Line3(a, b).closestPointToPoint(p, true, new Vector3()).distanceTo(p)));
		for (let r = 1; r < ROWS - 1; r++)
			for (let c = 0; c < COLS - 1; c++) {
				const k = r * COLS + c;
				const mid = new Vector3().add(at[k]).add(at[k + 1]).add(at[k + COLS]).add(at[k + COLS + 1]).divideScalar(4);
				expect(near(mid)).toBeGreaterThan(0.06);
				expect(near(at[k])).toBeGreaterThan(0.06);
			}
	});

	it('lies back over the horse of someone riding, still and at a canter, and hangs again once they are down', () => {
		const { figure, mesh, thigh } = cloaked();
		// Where `horse.glb` has them, under hips that are a metre up.
		const horse = new Group();
		const under = (name: string, x: number, y: number, z: number) => {
			const b = Object.assign(new Bone(), { name });
			b.position.set(x, y - 0.55, z + 0.02);
			horse.add(b);
		};
		under('spine_02_x', 0, 1.28, -0.02);
		under('spine_01_x', 0, 1.29, -0.36);
		under('root_x', 0, 1.39, -0.71);
		for (const [side, x] of [['l', 0.17], ['r', -0.17]] as const) {
			under(`c_thigh_b_${side}`, x, 1.26, -0.68);
			under(`thigh_stretch_${side}`, x, 0.97, -0.61);
		}
		thigh.rotation.x = -1.2;
		const drape = new Drape(mesh);
		const at = (drape as unknown as { at: Vector3[] }).at;
		const back = new Line3(new Vector3(0, 0.64, 0), new Vector3(0, 0.64, -0.34));
		const croup = new Line3(new Vector3(0, 0.64, -0.34), new Vector3(0, 0.6, -0.69));
		const off = (p: Vector3) => Math.min(...[back, croup].map((l) => l.closestPointToPoint(p.clone().sub(figure.position), true, new Vector3()).distanceTo(p.clone().sub(figure.position))));
		let now = 0;
		const run = (seconds: number, pace: number) => {
			for (let t = 0; t < seconds; t += 1 / 60) {
				figure.position.z += pace / 60;
				figure.position.y = pace ? Math.sin(t * 12) * 0.08 : 0;
				horse.position.copy(figure.position);
				figure.updateMatrixWorld(true);
				horse.updateMatrixWorld(true);
				drape.update((now += 1 / 60));
				for (const p of at.slice(COLS)) expect(off(p)).toBeGreaterThan(0.28);
			}
		};
		const pelvis = mesh.skeleton.bones[0];
		astride(pelvis, horse);
		run(1, 0);
		const hem = COLS * (ROWS - 1) + Math.floor(COLS / 2);
		expect(at[hem].z).toBeLessThan(-0.5);
		expect(at[hem].y).toBeGreaterThan(0.6);
		const still = at.map((p) => p.clone());
		run(0.5, 0);
		at.forEach((p, k) => expect(p.distanceTo(still[k])).toBeLessThan(0.02));
		run(2, 6);
		expect(drape.offsets.every((o) => o.length() < 1.2)).toBe(true);

		astride(pelvis, null);
		thigh.rotation.x = 0;
		for (let t = 0; t < 3; t += 1 / 60) {
			figure.updateMatrixWorld(true);
			drape.update((now += 1 / 60));
		}
		for (const o of drape.offsets) expect(o.length()).toBeLessThan(0.03);
	});
});
