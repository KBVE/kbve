import { BoxGeometry, BufferAttribute, Group, Mesh, MeshBasicMaterial, Texture, TextureLoader } from 'three';
import { expect, it, vi } from 'vitest';
import { LEFT, hamlet } from './hamlet';
import { HAMLET, settled } from './valley';

vi.mock('three/addons/loaders/GLTFLoader.js', () => ({
	GLTFLoader: class {
		setMeshoptDecoder() {
			return this;
		}
		loadAsync = async () => ({ scene: new Group().add(new Mesh(new BoxGeometry().setAttribute('color', new BufferAttribute(new Float32Array(72), 3)), new MeshBasicMaterial({ map: new Texture() }))) });
	},
}));
vi.mock('./ivy', async (real) => ({ ...(await real<object>()), ivyPage: () => new Texture() }));
vi.spyOn(TextureLoader.prototype, 'load').mockImplementation(() => new Texture());

it('a house that was left undrawn from afar is drawn, and its floors are known, for who comes back into it', async () => {
	const village = hamlet(new Texture(), { initTexture: () => {} });
	const home = HAMLET.findIndex(({ house }) => house === 'inn');
	const at = { x: HAMLET[home].x, z: HAMLET[home].z };
	const away = { x: at.x, z: at.z + LEFT + 400 };
	const drawn = () => village.all.children.filter((o) => o.visible && o.position.x === at.x && o.position.z === at.z).length;
	const comes = () => {
		for (let i = 0; i < 200; i++) village.comes();
	};
	village.near(away.x, away.z);
	expect(settled(at)).toBe(false);
	await village.stood(at);
	expect(settled(at)).toBe(true);
	await vi.waitFor(() => {
		comes();
		expect(drawn()).toBeGreaterThan(1);
	});
	const all = drawn();
	village.near(away.x, away.z);
	expect(drawn()).toBe(0);
	expect(settled(at)).toBe(true);
	village.near(at.x, at.z);
	expect(drawn()).toBe(all);
});

it('what comes of a house once the player is far off again stays undrawn until they are back', async () => {
	const village = hamlet(new Texture(), { initTexture: () => {} });
	const { x, z } = HAMLET[0];
	const of = () => village.all.children.filter((o) => o.position.x === x && o.position.z === z);
	village.near(x, z);
	village.near(x, z + LEFT + 400);
	await vi.waitFor(() => {
		for (let i = 0; i < 200; i++) village.comes();
		expect(of().length).toBeGreaterThan(1);
	});
	expect(of().filter((o) => o.visible)).toEqual([]);
	village.near(x, z);
	expect(of().filter((o) => o.visible).length).toBeGreaterThan(1);
});
