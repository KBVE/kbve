import { Mesh, Object3D, Scene, Vector3, type Camera, type Layers, type WebGLRenderer } from 'three';
import { describe, expect, it } from 'vitest';
import { STEP, Sun } from './day';

const sun = () => new Sun({ initRenderTarget: () => {} } as unknown as WebGLRenderer);
/** The ways its two maps are drawn from, as they are now. */
const keys = (s: Sun) => (s as unknown as { keys: { toArray: () => number[] }[] }).keys.map((k) => k.toArray().join());

describe('the sun', () => {
	it('keeps the way each shadow map is drawn from, but for a map of which nothing is seen', () => {
		const s = sun();
		s.goes(9);
		let was = keys(s);
		let turned = 0;
		for (let h = 9; h < 10; h += STEP / 40) {
			const moved = s.goes(h);
			const now = keys(s);
			const past = s.uniforms.uSunPast.value;
			now.forEach((k, i) => {
				if (k === was[i]) return;
				turned++;
				expect(moved).toBe(true);
				expect(i ? past : 1 - past).toBeLessThan(0.03);
			});
			was = now;
		}
		expect(turned).toBeGreaterThan(25);
	});

	it('goes from one map to the other without a jump', () => {
		const s = sun();
		s.goes(9);
		let was = s.uniforms.uSunPast.value;
		for (let h = 9; h < 9 + STEP * 6; h += STEP / 50) {
			s.goes(h);
			expect(Math.abs(s.uniforms.uSunPast.value - was)).toBeLessThan(0.03);
			was = s.uniforms.uSunPast.value;
		}
	});
});

it('works out where everything is once for all of its shadows', () => {
	const scene = new Scene();
	const [body, seen] = [new Object3D(), [] as number[]];
	scene.add(body);
	const was = body.updateMatrixWorld.bind(body);
	let times = 0;
	body.updateMatrixWorld = (force) => (times++, was(force));
	const renderer = {
		initRenderTarget() {}, setRenderTarget() {}, clear() {}, autoClear: true,
		render(of: Scene) {
			if (of.matrixWorldAutoUpdate) of.updateMatrixWorld();
			seen.push(body.matrixWorld.elements[12]);
		},
	} as unknown as WebGLRenderer;
	const sun = new Sun(renderer);
	sun.goes(12);
	for (const x of [3, 5]) {
		body.position.x = x;
		times = 0;
		sun.draw(scene, new Vector3());
		expect(times).toBe(1);
		expect(seen.splice(0)).toEqual([x, x, x, x]);
	}
	expect(scene.matrixWorldAutoUpdate).toBe(true);
});

it('has all that throws a shadow in its pictures, once each, and nothing that is put away', () => {
	const scene = new Scene();
	const mesh = (name: string, on: Object3D, ...layers: number[]) => {
		const m = Object.assign(new Mesh(), { name });
		for (const l of layers) m.layers.enable(l);
		on.add(m);
		return m;
	};
	const bones = new Object3D();
	bones.layers.enable(1);
	scene.add(bones);
	mesh('on a bone', bones.add(new Object3D()).children[0], 1);
	mesh('hung on one that throws', mesh('throws', scene, 1), 1);
	mesh('hung on one that does not', mesh('does not', scene), 2);
	mesh('put away', scene, 1).visible = false;
	const gone = new Object3D();
	gone.visible = false;
	mesh('in what is put away', scene.add(gone).children.at(-1)!, 1);
	// As three finds what a camera is to draw.
	const drawn = (of: Object3D, layers: Layers): string[] => (of.visible ? [...((of as Mesh).isMesh && of.layers.test(layers) ? [of.name] : []), ...of.children.flatMap((c) => drawn(c, layers))] : []);
	const [was, is] = [[] as string[][], [] as string[][]];
	const renderer = {
		initRenderTarget() {}, setRenderTarget() {}, clear() {}, autoClear: true,
		render(of: Scene, eye: Camera) {
			is.push(drawn(of, eye.layers).sort());
			was.push(drawn(scene, eye.layers).sort());
		},
	} as unknown as WebGLRenderer;
	const sun = new Sun(renderer);
	sun.goes(12);
	sun.draw(scene, new Vector3());
	expect(is).toEqual(was);
	expect(is[0]).toEqual(['hung on one that throws', 'on a bone', 'throws']);
	expect(is[1]).toEqual(['hung on one that does not']);
});

it('draws the fainter of its maps every other time for a place that is seen all the time, and both wherever that could be told', () => {
	const maps: unknown[] = [];
	let on: unknown;
	const renderer = { initRenderTarget() {}, setRenderTarget: (m: unknown) => (on = m), clear() {}, autoClear: true, render: () => maps.push(on) } as unknown as WebGLRenderer;
	const sun = new Sun(renderer);
	const all = (sun as unknown as { maps: unknown[] }).maps;
	const scene = new Scene();
	const at = new Vector3();
	const drawn = (seen = true) => {
		maps.length = 0;
		sun.draw(scene, at, seen);
		return all.map((m) => maps.includes(m));
	};
	for (const past of [0.1, 0.2]) {
		sun.goes(9 + STEP * past);
		sun.step = NaN;
		sun.goes(9 + STEP * past);
		const strong = sun.uniforms.uSunPast.value < 0.5 ? 0 : 1;
		const one = all.map((_, i) => i === strong);
		expect(drawn()).toEqual([true, true]);
		const four = [drawn(), drawn(), drawn(), drawn()];
		expect(four.filter((d) => d.every(Boolean)).length).toBe(2);
		expect(four.filter((d) => d.join() === one.join()).length).toBe(2);
		at.x += 5;
		expect(drawn()).toEqual([true, true]);
		drawn(false);
		expect(drawn()).toEqual([true, true]);
	}
	// Halfway between them neither is faint.
	sun.goes(9 + STEP * 1.5);
	for (let i = 0; i < 4; i++) expect(drawn()).toEqual([true, true]);
});
