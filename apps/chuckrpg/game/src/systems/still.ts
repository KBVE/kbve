import { CylinderGeometry, Group, Mesh, SphereGeometry, Vector3, type BufferGeometry, type Scene } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { asked, calm, free, pays, spends, trade } from '../craft';
import { Distilling, RUNS, STILL, type Drip } from '../distilling';
import type { Game, System } from '../game';
import { INKED, ball, box, inkAt, inks, part, tube, type Ink } from '../gear';
import { nameFor } from '../pack';
import { surface } from '../psx';
import { Shards } from '../shards';
import type { Action } from '../skill';
import { Menu, entry } from '../tatters';
import { ground } from '../valley';
import { gloss, words, type Word } from '../words';
import { Handwork } from './handwork';

/** How near the still the player has to be, how far off they leave it, in metres, and how near the middle of the view, as a cosine. */
const NEAR = 1.9;
const LEAVES = 2.7;
const FACED = 0.84;
/** Where the spout ends, and how far the two flasks slide to come under it, in metres. */
const SPOUT = { x: 0.3, y: 0.86, z: 0.1 };
const SLIDES = 0.13;
const FLASK = { y: 0.6, r: 0.048, high: 0.12 };
/** Where the fire is. */
const FIRE = { x: -0.24, y: 0.3 };
const DROPS = 4;

const whole = (parts: BufferGeometry[]): BufferGeometry => mergeGeometries(parts)!;
/** A copper pot on a ring of stones, its neck bent over into a cooling tub with a spout. */
const alembic = () =>
	whole([
		...Array.from({ length: 9 }, (_, k) => part(box(0.17, 0.32, 0.13), k % 2 ? 'slate' : 'ash', [FIRE.x + Math.cos(k * 0.698) * 0.24, 0.16, Math.sin(k * 0.698) * 0.24], [0, -k * 0.698 + 1.57, 0])).filter((_, k) => k !== 2),
		part(ball(0.23), 'crust', [FIRE.x, 0.55, 0], [0, 0, 0], [1, 0.92, 1]),
		part(tube(0.235, 0.235, 0.025, 12), 'gold', [FIRE.x, 0.55, 0]),
		part(tube(0.07, 0.13, 0.17, 10), 'crust', [FIRE.x, 0.82, 0]),
		part(ball(0.095), 'crust', [FIRE.x, 0.95, 0], [0, 0, 0], [1, 0.9, 1]),
		part(tube(0.022, 0.045, 0.42, 7), 'crust', [FIRE.x + 0.23, 1.01, 0.01], [0, 0, -1.72]),
		part(tube(0.16, 0.135, 0.3, 11), 'cork', [SPOUT.x - 0.08, 0.93, -0.07]),
		...[0.83, 1.03].map((y) => part(tube(0.166, 0.16, 0.022, 11), 'iron', [SPOUT.x - 0.08, y, -0.07])),
		part(tube(0.135, 0.135, 0.01, 11), 'azure', [SPOUT.x - 0.08, 1.073, -0.07]),
		part(tube(0.013, 0.013, 0.1, 6), 'gold', [SPOUT.x, SPOUT.y + 0.015, 0.07], [1.9, 0, 0]),
		part(box(0.52, 0.045, 0.34), 'yew', [SPOUT.x, 0.575, 0.02]),
		...[-1, 1].map((s) => part(box(0.05, 0.56, 0.28), 'hide', [SPOUT.x + s * 0.21, 0.28, 0])),
	]);
const flask = () => whole([part(new CylinderGeometry(0.018, FLASK.r, 0.05, 9, 1, true), 'linen', [0, FLASK.high + 0.02, 0]), part(tube(0.026, 0.026, 0.012, 8), 'linen', [0, FLASK.high + 0.045, 0]), part(tube(FLASK.r, FLASK.r, 0.008, 9), 'linen')]);
const jug = () => whole([part(new CylinderGeometry(0.05, 0.056, 0.13, 9, 1, true), 'hide', [0, 0.065, 0]), part(new CylinderGeometry(0.056, 0.05, 0.13, 9, 1, true).scale(-1, 1, 1), 'dark', [0, 0.065, 0], [Math.PI, 0, 0])]);
const bellows = () => whole([part(box(0.11, 0.17, 0.02), 'yew', [0, 0.02, 0.018]), part(box(0.11, 0.17, 0.02), 'yew', [0, 0.02, -0.018]), part(box(0.095, 0.15, 0.03), 'leather', [0, 0.02, 0]), part(tube(0.008, 0.014, 0.12, 6), 'iron', [0, 0.16, 0])]);
const FLAWS: Record<Drip, Word> = { boils: 'still.boils', taints: 'still.taints', wastes: 'still.wastes' };
/** What each runs like when it runs clear. */
const HEARTS: Record<string, Ink> = { 'distil-lavender-oil': 'violet', 'distil-honey-spirit': 'gold' };

/** The still by the training yard: a fire to be fanned, and two flasks to be changed under the spout. */
export function still(game: Game, scene: Scene): System {
	const { feet, pack, skills, stage } = game;
	const { camera } = stage;
	const trades = trade();
	game.trades.push(trades);
	const map = inks();
	const plain = surface({ map, smooth: true, shine: 0.25 });
	const lit = surface({ map, smooth: true, glow: 0.7 });
	const hand = new Handwork(game, { bellows: { shape: bellows(), tip: 0.22 } });
	const bits = new Shards(map, INKED);
	const all = new Group();
	all.position.set(STILL.x, ground(STILL), STILL.z);
	all.rotation.y = STILL.yaw;
	const coals = Array.from({ length: 7 }, (_, k) => {
		const m = new Mesh(part(box(0.075, 0.05, 0.06), 'dark'), plain);
		m.position.set(FIRE.x + Math.cos(k * 2.4) * 0.045 * Math.sqrt(k), 0.05 + 0.03 * (k % 2), Math.sin(k * 2.4) * 0.045 * Math.sqrt(k) + 0.04);
		m.rotation.y = k;
		return m;
	});
	const [cold, red] = [part(box(0.075, 0.05, 0.06), 'dark'), part(box(0.075, 0.05, 0.06), 'red')];
	const flasks = new Group();
	const [good, slops] = [new Mesh(flask(), plain), new Mesh(jug(), plain)];
	const fills = new Mesh(part(tube(FLASK.r * 0.9, FLASK.r * 0.9, 1, 9), 'gold'), lit);
	good.position.set(-SLIDES, 0, 0);
	slops.position.set(0, 0, 0);
	flasks.add(good, slops, fills);
	flasks.position.set(SPOUT.x, FLASK.y, SPOUT.z + 0.02);
	const inkOf = (ink: Ink) => part(new SphereGeometry(0.011, 6, 5), ink);
	const dropsOf = { heads: inkOf('ash'), tails: inkOf('hide'), gold: inkOf('gold'), violet: inkOf('violet') };
	const poured = { gold: part(tube(FLASK.r * 0.9, FLASK.r * 0.9, 1, 9), 'gold'), violet: part(tube(FLASK.r * 0.9, FLASK.r * 0.9, 1, 9), 'violet') };
	const drops = Array.from({ length: DROPS }, () => new Mesh(dropsOf.heads, lit));
	all.add(new Mesh(alembic(), plain), ...coals, flasks, ...drops);
	scene.add(all, bits.mesh);
	all.updateMatrixWorld(true);
	const middle = all.localToWorld(new Vector3(0.05, 0.72, 0.05));
	const mouth = all.localToWorld(new Vector3(FIRE.x, 0.14, 0.24));

	let job: { a: Action; work: Distilling; leaving?: boolean } | null = null;
	let asks: Menu | null = null;
	let [slid, falls] = [0, 0];
	const [eye, look, v] = [new Vector3(), new Vector3(), new Vector3()];

	const menu = () => new Menu(game, 'alchemy', words('still.name'), words('still.line'), () => RUNS.map((a) => entry(game, 'alchemy', a, nameFor(a.outputs![0].item_ref), () => begin(a))));
	/** What goes in is spent as the fire is lit: a pot that has boiled is not unmade. */
	function begin(a: Action): void {
		asks = null;
		if (!spends(pack, a)) return;
		job = { a, work: new Distilling(a, skills.level('alchemy')) };
		hand.begin('bellows', middle);
	}
	function leave(): void {
		if (!job || job.leaving) return;
		job.leaving = true;
		hand.leave();
	}
	function works(dt: number, pressed: { holds: boolean; strikes: boolean }, now: number): void {
		if (!job || job.leaving || !hand.ready) return;
		const { a, work } = job;
		const how = work.step(dt, pressed);
		hand.to = mouth.clone().add(v.set(0, pressed.holds ? 0.02 * Math.sin(now * 16) : 0.12, 0)).addScaledVector(look, -0.12);
		if (pressed.holds && Math.random() < dt * 14) bits.burst(mouth, v.set(0, 1, 0), 1, inkAt('red'), 0.5);
		if (how) {
			pack.news.push(words(FLAWS[how]));
			game.jolt.x += 0.005;
			if (how === 'boils') bits.burst(middle, v.set(0, 1, 0), 12, inkAt('chalk'), 1);
		}
		if (work.finished) {
			pays(game, 'alchemy', a, work.spotless);
			pack.news.push(words(work.spotless ? 'still.spotless' : 'still.done'));
		} else if (work.spoiled) pack.news.push(words('still.spoiled'));
		if (work.finished || work.spoiled) leave();
	}
	function show(dt: number): void {
		const work = job && !job.leaving ? job.work : null;
		slid += ((work?.keeps ? 1 : 0) - slid) * (1 - Math.exp(-dt * 12));
		flasks.position.x = SPOUT.x + slid * SLIDES;
		const ink = HEARTS[job?.a.ref ?? ''] === 'violet' ? 'violet' : 'gold';
		fills.visible = !!work && work.kept > 0.01;
		if (work && fills.visible) {
			const high = Math.min(0.1, work.kept * 0.17);
			fills.geometry = poured[ink];
			fills.scale.y = high;
			fills.position.set(-SLIDES, 0.006 + high / 2, 0);
		}
		coals.forEach((m, k) => {
			const hot = !!work && work.heat > 0.12 + k * 0.11;
			m.geometry = hot ? red : cold;
			m.material = hot ? lit : plain;
		});
		if (work && work.heat > 0.3) game.fires.push({ at: mouth, lit: Math.min(0.8, work.heat) });
		falls += dt * (0.9 + 1.6 * (work?.drips ?? 0));
		drops.forEach((m, k) => {
			const t = (falls + k / DROPS) % 1;
			m.visible = !!work && work.drips > 0;
			if (!work || !m.visible) return;
			m.geometry = work.clear > 0.5 ? dropsOf[ink] : dropsOf[work.over < 0.5 ? 'heads' : 'tails'];
			m.position.set(SPOUT.x, SPOUT.y - 0.02 - t * t * (SPOUT.y - FLASK.y - 0.06), SPOUT.z + 0.02);
			m.scale.set(1, 1.3, 1);
		});
	}

	return (dt, now) => {
		if (!job && !asks && Math.hypot(feet.x - STILL.x, feet.z - STILL.z) > 20) {
			trades.at = trades.out = false;
			trades.gauge = null;
			trades.says = [];
			return;
		}
		const pressed = asked(trades);
		bits.update(dt, eye);
		camera.getWorldPosition(eye);
		camera.getWorldDirection(look);
		const far = middle.distanceTo(eye);
		const at = !job && calm(game) && far < NEAR && v.copy(middle).sub(eye).normalize().dot(look) > FACED;
		trades.at = at;
		if (asks) {
			if (pressed.asks || !free(game) || far > LEAVES) asks = trades.talk = null;
			else if (pressed.answers) trades.talk = asks.choose(pressed.answers);
		} else if (at && pressed.asks && free(game)) {
			asks = menu();
			trades.talk = asks.talk();
		}
		if (job && !job.leaving && (pressed.asks || game.life.dead !== null || game.rides || far > LEAVES)) leave();
		works(dt, pressed, now);
		hand.update(dt);
		if (job?.leaving && !hand.out) job = null;
		show(dt);
		trades.out = job !== null;
		const work = job && !job.leaving ? job.work : null;
		trades.gauge = work && { low: true, heat: Math.min(1, work.heat), band: work.band, done: work.done, flaws: work.flaws, shades: ['#6a5a48', '#d8b070', '#c0281c'] };
		trades.says = work
			? [[words('keys.hold', { key: words('keys.mouse') }), words('still.fan', { what: gloss(job!.a.name) })], [words('keys.click'), words(work.keeps ? 'still.jug' : 'still.flask')], ['E', words('still.leave')]]
			: at ? [['E', words('still.use')]] : [];
	};
}
