import { BoxGeometry, BufferAttribute, BufferGeometry, Group, Mesh, type Scene, type Texture } from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { MeshoptDecoder } from 'three/addons/libs/meshopt_decoder.module.js';
import { swings } from '../closing';
import { BOARDS, DOORS, MODEL, SIZE, type Leaf } from '../doorways';
import { file } from '../files';
import { Enemy, Folk, Side, bodies, type Game, type System } from '../game';
import { inks, part } from '../gear';
import { surface } from '../psx';
import { raids } from '../raid';
import { stays } from '../resting';
import { planked } from '../signs';
import { home } from './foes';

/** How long a door stays open after whoever it swung for, in seconds, and how fast it swings, as a share of the way a second. */
const STAYS = 1.2;
const SWINGS = 2.4;
/** From how far off a door is drawn, and a sign, in metres. */
const SEEN = { door: 70, sign: 60 };
/** The model's shape in plain numbers: packed ones hold nothing past a metre once it is put in its place. */
export function widened(g: BufferGeometry): BufferGeometry {
	const out = new BufferGeometry().setIndex(g.index);
	for (const [name, size] of [['position', 3], ['normal', 3], ['uv', 2]] as const) {
		const a = g.getAttribute(name);
		out.setAttribute(name, new BufferAttribute(Float32Array.from({ length: a.count * size }, (_, i) => a.getComponent(Math.floor(i / size), i % size)), size));
	}
	return out;
}
const ease = (t: number) => t * t * (3 - 2 * t);

/** The doors of the village, that swing for whoever comes to them, and the signs beside them, on each house whose walls are `up`. One of a house that is shut swings only for its people, for raiders, and for who is within. Behind any of them a player may slip in, but not behind who only goes with a player. */
export function doorways(game: Game, scene: Scene, up: (at: number) => boolean): System {
	const all = new Group();
	scene.add(all);
	const doors: { leaf: Leaf; mesh: Mesh; much: number; left: number; lets: number }[] = [];
	new GLTFLoader()
		.setMeshoptDecoder(MeshoptDecoder)
		.loadAsync(file('models/props/door.glb'))
		.then(({ scene: made }) => {
			let model: Mesh | undefined;
			made.updateMatrixWorld(true);
			made.traverse((o) => void (o instanceof Mesh && (model = o)));
			if (!model) return;
			const shape = widened(model.geometry as BufferGeometry).applyMatrix4(model.matrixWorld);
			const look = surface({ map: (model.material as { map?: Texture }).map });
			for (const leaf of DOORS) {
				const mesh = new Mesh(shape, look);
				mesh.position.set(leaf.x, leaf.y, leaf.z);
				mesh.rotation.y = leaf.shut;
				mesh.scale.set(leaf.wide / MODEL.w, leaf.high / MODEL.h, leaf.mirrored ? -1 : 1);
				mesh.visible = false;
				all.add(stays(mesh));
				doors.push({ leaf, mesh, much: 0, left: 0, lets: 0 });
			}
		})
		.catch(() => undefined);

	const board = new BoxGeometry(SIZE.w, SIZE.h, SIZE.thick);
	const [stake, wood] = [part(new BoxGeometry(0.09, 2.3, 0.09), 'ash'), surface({ map: inks(), smooth: true })];
	const signs = BOARDS.map((b) => {
		const mesh = new Mesh(board, surface({ map: planked(b.sign) }));
		mesh.position.set(b.x, b.y, b.z);
		mesh.rotation.y = b.yaw;
		if (b.post) {
			const post = new Mesh(stake, wood);
			post.position.set(0, -0.75, -0.06);
			mesh.add(post);
		}
		all.add(stays(mesh));
		return { b, mesh };
	});
	const { feet } = game;
	const who: { x: number; y: number; z: number }[] = [];
	const free = new Set<{ x: number; z: number }>();
	const led = new Set<{ x: number; z: number }>();
	return (dt) => {
		for (const { b, mesh } of signs) mesh.visible = Math.hypot(b.x - feet.x, b.z - feet.z) < SEEN.sign && up(b.at);
		who.length = 0;
		free.clear();
		led.clear();
		for (const d of doors) {
			const { leaf, mesh } = d;
			mesh.visible = Math.hypot(leaf.x - feet.x, leaf.z - feet.z) < SEEN.door && up(leaf.at);
			if (!mesh.visible) continue;
			if (!who.length) {
				who.push(feet, ...game.fellows);
				for (const at of game.trains) led.add(at);
				for (const e of bodies(game)) {
					if (Enemy[e].fallen) continue;
					who.push(Enemy[e].at);
					if (Folk[e] || raids(home(e) ?? '')) free.add(Enemy[e].at);
					if (Side[e] === 'ally') led.add(Enemy[e].at);
				}
			}
			const by = who.filter((p) => swings(leaf, p, game.hours, free.has(p)));
			d.left = by.length ? STAYS : Math.max(0, d.left - dt);
			d.lets = by.some((p) => !led.has(p)) ? STAYS : Math.max(0, d.lets - dt);
			const to = d.left > 0 ? 1 : 0;
			if (d.lets > 0) game.ajar.add(leaf);
			else game.ajar.delete(leaf);
			if (d.much === to) continue;
			d.much = to > d.much ? Math.min(1, d.much + dt * SWINGS) : Math.max(0, d.much - dt * SWINGS);
			mesh.rotation.y = leaf.shut + (leaf.open - leaf.shut) * ease(d.much);
			mesh.updateMatrix();
			mesh.matrixWorld.copy(mesh.matrix);
		}
	};
}
