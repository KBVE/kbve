import { Mesh, MeshBasicMaterial, Vector3, type WebGLRenderer } from 'three';
import { describe, expect, it } from 'vitest';
import { Coat, Spray, Stains, volume } from './blood';
import { Soaked } from './soak';

const down = new Vector3(0, -1, 0);
/** Paints nothing. */
const renderer = { getRenderTarget: () => null, setRenderTarget: () => {}, render: () => {} } as unknown as WebGLRenderer;

function pile(name: string, x: number) {
	const mesh = new Mesh();
	mesh.name = name;
	new Mesh().add(mesh);
	return { mesh, at: new Vector3(x, 0, 0), wide: 0.3 };
}

describe('bones that lie about', () => {
	const plain = new MeshBasicMaterial();
	const set = (...piles: ReturnType<typeof pile>[]) => {
		for (const p of piles) p.mesh.material = plain;
		return new Soaked(() => new MeshBasicMaterial(), () => piles);
	};

	it('are marked by what lands on them, and by nothing else', () => {
		const [near, far] = [pile('near', 0), pile('far', 2)];
		const soaked = set(near, far);
		expect(soaked.land(new Vector3(0.1, 0, 0), down, 0.1)).toBeGreaterThan(0);
		expect(soaked.land(new Vector3(1, 0, 0), down, 0.1)).toBe(0);
		expect(near.mesh.material).toBe(soaked.look('near'));
		expect(far.mesh.material).toBe(plain);
	});

	it('hold as much as the floor goes without, until it is drawn off', () => {
		const soaked = set(pile('a', 0), pile('b', 0.2));
		const stains = new Stains();
		const struck = (_: Vector3, to: Vector3) => (to.y < 0 ? { at: new Vector3(0.1, 0, 0), normal: new Vector3(0, 1, 0), lo: new Vector3(-5, 0, -5), hi: new Vector3(5, 0, 5) } : null);
		const spray = new Spray(struck as never, stains, (at, way, size) => soaked.land(at, way, size));
		const v = volume(0.1);
		spray.shed(new Vector3(0.1, 0.05, 0), down.clone(), 0, v);
		for (let i = 0; i < 60; i++) {
			spray.update(1 / 60);
			soaked.update(renderer);
		}
		const held = () => soaked.near(new Vector3(), 5).reduce((n, { coat }) => n + coat.load, 0);
		expect(held()).toBeGreaterThan(0);
		expect(held() + stains.total).toBeCloseTo(v, 8);
		for (const { coat } of soaked.near(new Vector3(), 5)) coat.take(renderer, 1);
		expect(held()).toBe(0);
	});

	it('pass what is on them to the body they become', () => {
		const a = pile('a', 0);
		const soaked = set(a);
		soaked.land(new Vector3(), down, 0.1);
		soaked.update(renderer);
		const { mask } = soaked.near(new Vector3(), 5)[0].coat;
		const picture = mask.value;
		const body = new Coat();
		soaked.pass('a', body);
		expect(body.mask.value).toBe(picture);
		expect(soaked.look('a')).toBeUndefined();
	});
});
