import { Group, Mesh, Vector3, type BufferGeometry, type Scene } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { along, asked, calm, pays, trade } from '../craft';
import { Echo, HEARS, RING, STONES, stoneAt } from '../echoes';
import type { Game, System } from '../game';
import { INKED, box, inkAt, inks, part, tube, type Ink } from '../gear';
import { surface } from '../psx';
import { Shards } from '../shards';
import { ground } from '../valley';
import { gloss, words } from '../words';
import { TOOLS } from '../yard';
import { Handwork } from './handwork';

/** How near the middle of the ring the player has to be, and how far off they leave it, in metres. */
const NEAR = 0.9;
const LEAVES = 1.7;
/** How near the middle of the view a stone has to be to be touched, as a cosine. */
const FACED = 0.93;
const HIGH = 1.15;
/** How long a stone glows once it was touched, in seconds. */
const GLOWS = 0.35;

const whole = (parts: BufferGeometry[]): BufferGeometry => mergeGeometries(parts)!;
const stone = (k: number) => whole([part(box(0.38, HIGH, 0.2), k % 2 ? 'slate' : 'ash', [0, HIGH / 2 - 0.05, 0], [0.04 * Math.sin(k * 3), 0.1 * Math.cos(k * 2), 0.05 * Math.sin(k * 5)]), part(box(0.32, 0.16, 0.18), 'slate', [0.01, HIGH + 0.02, 0], [0, 0.2, 0.18 * (k % 2 ? 1 : -1)])]);
/** Five signs cut in stone, each of strokes of its own, facing +z. */
const CUTS: readonly (readonly [x: number, y: number, long: number, lean: number])[][] = [
	[[0, 0, 0.36, 0], [0.05, 0.1, 0.14, -0.8], [0.05, 0, 0.14, -0.8]],
	[[-0.055, 0, 0.32, -0.4], [0.055, 0, 0.32, 0.4]],
	[[0, 0, 0.36, 0], [0, 0.03, 0.2, 1.1], [0, 0.03, 0.2, -1.1]],
	[[-0.07, 0, 0.3, 0], [0.07, 0, 0.3, 0], [0, 0, 0.2, 0.9]],
	[[0, 0.08, 0.18, 0.8], [0, -0.08, 0.18, 0.8], [0, 0, 0.18, -0.8]],
];
const sign = (k: number, ink: Ink) => whole(CUTS[k].map(([x, y, long, lean]) => part(box(0.028, long, 0.02), ink, [x, y, 0], [0, 0, lean])));
const COLOURS: readonly Ink[] = ['azure', 'emerald', 'gold', 'violet', 'red'];

/** The ring of stones above the village, which light one after another and want an answer. */
export function echo(game: Game, scene: Scene): System {
	const { feet, pack, skills, stage } = game;
	const { camera } = stage;
	const trades = trade();
	game.trades.push(trades);
	const map = inks();
	const plain = surface({ map, smooth: true });
	const lit = surface({ map, smooth: true, glow: 1 });
	const hand = new Handwork(game, { wand: TOOLS.wand });
	const bits = new Shards(map, INKED);
	const all = new Group();
	all.position.set(RING.x, ground(RING), RING.z);
	all.rotation.y = RING.yaw;
	const ring = Array.from({ length: STONES }, (_, k) => {
		const { turn, x, z } = stoneAt(k);
		const own = new Group();
		const [cos, sin] = [Math.cos(RING.yaw), Math.sin(RING.yaw)];
		own.position.set(x, ground({ x: RING.x + x * cos + z * sin, z: RING.z - x * sin + z * cos }) - ground(RING), z);
		own.rotation.y = turn;
		const [dark, bright] = [sign(k, 'dark'), sign(k, COLOURS[k])];
		const face = new Mesh(dark, plain);
		face.position.set(0, 0.74, 0.112);
		own.add(new Mesh(stone(k), plain), face);
		all.add(own);
		return { bright, dark, face, glows: 0 };
	});
	all.add(new Mesh(part(tube(0.5, 0.55, 0.05, 9), 'slate', [0, 0.01, 0]), plain));
	scene.add(all, bits.mesh);
	all.updateMatrixWorld(true);
	const middle = all.position.clone();
	const spots = ring.map((r) => r.face.getWorldPosition(new Vector3()));

	let job: { work: Echo; leaving?: boolean } | null = null;
	const [eye, look, v] = [new Vector3(), new Vector3(), new Vector3()];
	const apart = () => Math.hypot(feet.x - middle.x, feet.z - middle.z);

	function pointed(): number {
		const by = spots.map((s) => v.copy(s).sub(eye).normalize().dot(look));
		const best = Math.max(...by);
		return best > FACED ? by.indexOf(best) : -1;
	}
	function leave(): void {
		if (!job || job.leaving) return;
		job.leaving = true;
		hand.leave();
	}
	function works(dt: number, strikes: boolean): void {
		if (!job || job.leaving || !hand.ready) return;
		const { work } = job;
		work.step(dt);
		const k = pointed();
		hand.to = work.answered !== null && k >= 0 ? eye.clone().lerp(spots[k], Math.min(1, 0.62 / eye.distanceTo(spots[k]))) : null;
		const how = strikes && k >= 0 ? work.touch(k) : null;
		if (how) {
			ring[k].glows = GLOWS;
			bits.burst(spots[k], look.clone().negate(), how === 'wrong' ? 3 : 7, inkAt(how === 'wrong' ? 'slate' : COLOURS[k]), 0.6);
		}
		if (how === 'wrong') {
			pack.news.push(words('stones.wrong'));
			game.jolt.x += 0.01;
		}
		if (work.finished) {
			pays(game, 'enchanting', HEARS, work.spotless);
			pack.news.push(words(work.spotless ? 'stones.spotless' : 'stones.done'));
		} else if (work.spoiled) pack.news.push(words('stones.lost'));
		if (work.finished || work.spoiled) leave();
	}

	return (dt) => {
		if (!job && apart() > 30) {
			trades.at = trades.out = false;
			trades.gauge = null;
			trades.says = [];
			return;
		}
		const pressed = asked(trades);
		bits.update(dt, eye);
		camera.getWorldPosition(eye);
		camera.getWorldDirection(look);
		const near = !job && calm(game) && apart() < NEAR;
		trades.at = near;
		const level = skills.level('enchanting');
		if (near && pressed.asks) {
			job = { work: new Echo(HEARS, level) };
			hand.begin('wand', null);
		} else if (job && !job.leaving && (pressed.asks || game.life.dead !== null || game.rides || apart() > LEAVES)) leave();
		works(dt, pressed.strikes);
		hand.update(dt);
		if (job?.leaving && !hand.out) job = null;
		const work = job && !job.leaving ? job.work : null;
		ring.forEach((r, k) => {
			r.glows = Math.max(0, r.glows - dt);
			const on = r.glows > 0 || work?.lit === k;
			r.face.geometry = on ? r.bright : r.dark;
			r.face.material = on ? lit : plain;
			r.face.scale.setScalar(on ? 1.12 : 1);
		});
		trades.out = job !== null;
		trades.gauge = work && { low: true, heat: 0, band: null, done: work.done, flaws: work.flaws };
		trades.says = work
			? [work.answered === null ? [words('keys.mouse'), words('stones.watch')] : [words('keys.click'), words('stones.touch', { n: work.answered + 1, of: work.many })], ['E', words('prompts.smith_leave')]]
			: near ? [['E', words('drills.begin', { what: gloss(HEARS.name), level, much: along(skills, 'enchanting', level) })]] : [];
	};
}
