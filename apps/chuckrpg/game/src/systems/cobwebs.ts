import { Mesh, Quaternion, Vector3, type Scene } from 'three';
import type { Pose } from '../arms';
import { DAY } from '../clock';
import { SILK, WEBS, aimed, hem, shape, spin, woven } from '../cobweb';
import { Course } from '../course';
import type { Game, System } from '../game';
import { GEAR, inks } from '../gear';
import type { Aim } from '../moves';
import { nameFor } from '../pack';
import { surface } from '../psx';
import { words } from '../words';
import { fist, open } from './grip';

/** How near the eye a web has to be to be taken, in metres. */
const REACH = 2.1;
/** How long one is gone before it is spun again, and how long the spinning takes, in seconds. */
const GONE = DAY / 3;
const SPINS = 40;
/** How far the wind bellies one at its strongest, in metres, and how fast it trembles. */
const SWAYS = 0.035;
/** Past this, in metres, none sway: nobody would see it. */
const SEEN = 14;
/** How long each part of the hand's work takes, in seconds: out to it, closing on it, pulling it down, each turn of winding it round the fingers, to the belt, and back. */
const TAKES = { reach: 0.36, close: 0.12, pull: 0.26, wind: 0.13, belt: 0.28, back: 0.3 };
/** The hand drawn back before the chest with the silk, turning it round the fingers, and at the belt. */
const PULLED: Pose = { at: [0.16, -0.14, -0.38], point: [-0.25, 0.8, -0.55], palm: [-0.95, 0, 0.25], curl: 0.9 };
const WOUND: Pose[] = [
	{ at: [0.11, -0.2, -0.33], point: [-0.35, 0.6, -0.7], palm: [-0.9, -0.1, 0.4], curl: 0.85 },
	{ at: [0.07, -0.15, -0.36], point: [-0.65, 0.5, -0.55], palm: [-0.6, -0.4, 0.7], curl: 0.92 },
];
const BELT: Pose = { at: [0.23, -0.48, -0.18], point: [-0.1, -0.5, -0.8], palm: [-0.95, 0, 0.1], curl: 0.9 };
/** How big the wad in the fist is, of a dropped one. */
const WAD = 0.3;
/** Which step of the hand's work draws the web out. */
const PULLS = 2;

/** The cobwebs in the barrows' doorways, swaying in the wind, which the player can pull down for their silk. */
export function cobwebs(game: Game, scene: Scene): System {
	const { feet, hands, pack, stage } = game;
	const { camera, near } = stage;
	const { left } = hands;
	const threads = surface({ map: woven(), cut: true, smooth: true });
	const meshes = WEBS.map((w) => {
		const mesh = new Mesh(spin(w), threads);
		scene.add(mesh);
		return mesh;
	});
	const wad = new Mesh(GEAR[SILK]().scale(WAD, WAD, WAD), surface({ map: inks(), smooth: true, place: camera.matrixWorld }));
	wad.visible = false;
	wad.frustumCulled = false;
	near.add(wad);
	/** How far each is spun, 0 to 1; one torn down waits below 0 until it is spun again. */
	const grown = WEBS.map(() => 1);
	/** The web the hand is at, how far it has drawn it out toward the fist, and the fist in the world. */
	let take: { i: number; course: Course; pull: number; fist: Vector3 } | null = null;
	const look = new Vector3();
	const mine = { aim: (): Aim => take?.course.aim ?? left.aim(BELT), out: 0 };

	const own = new Quaternion();

	function begin(i: number): void {
		const w = WEBS[i];
		const at = hem(w);
		const wind = WOUND.map((pose) => ({ long: TAKES.wind, to: () => left.aim(pose) }));
		const course = new Course([
			{ long: TAKES.reach, to: () => open(game, at, 0) },
			{ long: TAKES.close, to: () => open(game, at, 1), does: () => void (wad.visible = true) },
			{
				long: TAKES.pull,
				to: () => left.aim(PULLED),
				does: () => {
					if (pack.add(SILK, w.silk) === w.silk) pack.news.push(words('news.no_room', { item: nameFor(SILK) }));
					grown[i] = -GONE / SPINS;
				},
			},
			...wind,
			...wind,
			{ long: TAKES.belt, to: () => left.aim(BELT), does: () => void (wad.visible = false) },
			{ long: TAKES.back },
		]);
		take = { i, course, pull: 0, fist: new Vector3() };
		hands.touch = mine;
	}

	return (dt, now) => {
		const asked = game.tears;
		game.tears = false;
		const free = !take && game.awake && !game.menu && game.life.dead === null && !game.rides && !game.carries && !hands.touch && !hands.holding && !hands.gathers && !hands.works;
		game.web = free ? aimed(camera.position, camera.getWorldDirection(look), WEBS, REACH, (i) => grown[i] >= 1) : null;
		if (asked && game.web !== null) begin(game.web);
		if (take) {
			const going = game.life.dead === null && take.course.go(dt);
			mine.out = take.course.out;
			if (take.course.at === PULLS) take.pull = Math.min(1, take.pull + dt / TAKES.pull);
			fist(game, take.fist);
			if (!going) {
				if (hands.touch === mine) hands.touch = null;
				wad.visible = false;
				take = null;
			}
		}
		if (wad.visible) {
			left.grip.updateWorldMatrix(true, false);
			left.grip.getWorldPosition(wad.position);
			left.grip.getWorldQuaternion(own);
			wad.quaternion.copy(own);
		}
		const { way, strength } = game.wind;
		meshes.forEach((mesh, i) => {
			if (grown[i] < 1 && take?.i !== i) grown[i] = Math.min(1, grown[i] + dt / SPINS);
			const w = WEBS[i];
			const pulled = take?.i === i && grown[i] > 0 ? { to: take.fist, much: take.pull } : undefined;
			mesh.visible = grown[i] > 0.02;
			if (!mesh.visible || (!pulled && Math.hypot(w.corner.x - feet.x, w.corner.z - feet.z) > SEEN)) return;
			// The wind through the doorway bellies it in or out, and it trembles.
			const through = way.x * w.out.x + way.y * w.out.z;
			const sway = SWAYS * strength * (through * 0.7 + 0.3 * Math.sin(now * (5 + i * 0.7) + i));
			shape(mesh.geometry, w, Math.min(1, grown[i]), sway, pulled);
		});
	};
}
