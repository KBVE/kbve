import { Group, Mesh, Vector3, type BufferGeometry, type Scene } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { along, asked, calm, pays, trade } from '../craft';
import type { Game, System } from '../game';
import { INKED, ball, box, inkAt, inks, part, tube } from '../gear';
import { surface } from '../psx';
import { Shards } from '../shards';
import { growth } from '../sources';
import { takes } from '../tally';
import { GROVES, REACH, REGROWS, ROOTS, Rooting } from '../truffles';
import { ground } from '../valley';
import { gloss, words, type Word } from '../words';
import { Handwork } from './handwork';

/** How near a stake the player has to be to begin, how far from it they give up, in metres, and how far ahead of them they dig. */
const NEAR = 1.8;
const LEAVES = REACH + 4;
const AHEAD = 0.75;
/** How long a hole takes to dig, in seconds, and how many can be seen at once. */
const DIGS = 0.55;
const HOLES = 12;

const whole = (parts: BufferGeometry[]): BufferGeometry => mergeGeometries(parts)!;
/** A stake with a rag on it, where somebody rooted before. */
const stake = () => whole([part(tube(0.022, 0.03, 0.9, 6), 'cork', [0, 0.42, 0], [0.06, 0, 0.05]), part(box(0.16, 0.1, 0.01), 'red', [0.09, 0.78, 0.02], [0, 0.3, -0.15]), ...Array.from({ length: 6 }, (_, k) => part(ball(0.05), k % 2 ? 'hide' : 'dark', [Math.cos(k * 1.05) * 0.1, 0.01, Math.sin(k * 1.05) * 0.1], [0, k, 0], [1.2, 0.5, 1]))]);
const hole = () => whole([part(ball(0.15), 'dark', [0, -0.01, 0], [0, 0, 0], [1, 0.18, 1]), ...Array.from({ length: 8 }, (_, k) => part(ball(0.05), 'hide', [Math.cos(k * 0.785) * 0.18, 0.01, Math.sin(k * 0.785) * 0.18], [0, k, 0], [1.2, 0.6, 1]))]);
const fork = () => whole([part(tube(0.012, 0.012, 0.34, 6), 'yew', [0, 0.08, 0]), part(box(0.1, 0.014, 0.014), 'iron', [0, 0.26, 0]), ...[-1, 0, 1].map((s) => part(box(0.011, 0.13, 0.011), 'iron', [s * 0.043, 0.325, 0]))]);
const SAYS: Record<'close' | 'nothing' | 'truffle', Word> = { truffle: 'truffles.found', close: 'truffles.close', nothing: 'truffles.nothing' };

/** The staked groves, where truffles are rooted out by their smell. */
export function rooting(game: Game, scene: Scene): System {
	const { feet, me, pack, skills } = game;
	const { camera } = game.stage;
	const trades = trade();
	game.trades.push(trades);
	const map = inks();
	const plain = surface({ map, smooth: true });
	const hand = new Handwork(game, { fork: { shape: fork(), tip: 0.38 } });
	const bits = new Shards(map, INKED);
	const [post, pit] = [stake(), hole()];
	const groves = GROVES.map((g) => {
		const all = new Group();
		all.position.set(g.x, ground(g), g.z);
		all.add(new Mesh(post, plain));
		scene.add(all);
		return { ...g, empty: 0 };
	});
	const holes = Array.from({ length: HOLES }, () => {
		const m = new Mesh(pit, plain);
		m.visible = false;
		scene.add(m);
		return m;
	});
	scene.add(bits.mesh);

	let job: { grove: (typeof groves)[number]; work: Rooting; leaving?: boolean } | null = null;
	let dig: { t: number; at: Vector3; done: boolean } | null = null;
	const eye = new Vector3();
	const apart = (g: { x: number; z: number }) => Math.hypot(feet.x - g.x, feet.z - g.z);

	/** The ground before the player's feet. */
	function ahead(): Vector3 {
		const [x, z] = [feet.x - Math.sin(me.yaw) * AHEAD, feet.z - Math.cos(me.yaw) * AHEAD];
		return new Vector3(x, ground({ x, z }), z);
	}
	function leave(): void {
		if (!job || job.leaving) return;
		job.leaving = true;
		hand.leave();
	}
	function works(dt: number, strikes: boolean): void {
		if (!job || job.leaving || !hand.ready) return;
		const { grove, work } = job;
		if (strikes && !dig) {
			dig = { t: 0, at: ahead(), done: false };
			hand.over = dig.at;
		}
		if (!dig) return;
		dig.t += dt;
		const k = dig.t / DIGS;
		hand.to = dig.at.clone().setY(dig.at.y + (k < 0.4 ? 0.3 : 0.02));
		if (k >= 0.6 && !dig.done) {
			dig.done = true;
			const { x, z } = dig.at;
			const how = work.digs(x - grove.x, z - grove.z);
			bits.burst(dig.at, new Vector3(0, 1, 0), 10, inkAt('hide'), 0.8);
			if (how) {
				pack.news.push(words(SAYS[how]));
				const m = holes[(work.holes.length - 1) % HOLES];
				m.position.copy(dig.at);
				m.visible = true;
			}
		}
		if (k < 1) return;
		dig = null;
		hand.to = hand.over = null;
		if (work.finished) {
			takes(growth(`grove ${groves.indexOf(grove)}`), () => pays(game, 'foraging', ROOTS, work.spotless), ROOTS.ref);
			pack.news.push(words(work.spotless ? 'truffles.spotless' : 'truffles.done'));
		} else if (work.spoiled) pack.news.push(words('truffles.lost'));
		if (work.finished || work.spoiled) {
			grove.empty = REGROWS;
			leave();
		}
	}

	return (dt) => {
		for (const g of groves) g.empty = Math.max(0, g.empty - dt);
		if (!job && !groves.some((g) => apart(g) < 30)) {
			trades.at = trades.out = false;
			trades.gauge = null;
			trades.says = [];
			return;
		}
		const pressed = asked(trades);
		camera.getWorldPosition(eye);
		bits.update(dt, eye);
		const near = !job && calm(game) ? (groves.find((g) => apart(g) < NEAR) ?? null) : null;
		trades.at = near !== null;
		const level = skills.level('foraging');
		if (near && pressed.asks) {
			if (near.empty) pack.news.push(words('truffles.empty'));
			else {
				for (const m of holes) m.visible = false;
				job = { grove: near, work: new Rooting(ROOTS, level) };
				dig = null;
				hand.begin('fork', null);
			}
		} else if (job && !job.leaving && (pressed.asks || game.life.dead !== null || game.rides || apart(job.grove) > LEAVES)) leave();
		works(dt, pressed.strikes);
		hand.update(dt);
		if (job?.leaving && !hand.out) job = null;
		trades.out = job !== null;
		const live = job && !job.leaving ? job : null;
		const on = ahead();
		trades.gauge = live && { low: true, heat: live.work.smell(on.x - live.grove.x, on.z - live.grove.z), band: { low: 0.9, high: 1 }, done: live.work.done, flaws: live.work.flaws, shades: ['#6a5a48', '#d8b070', '#d8b070'] };
		trades.says = live
			? [[words('keys.click'), words('truffles.dig', { count: live.work.spare })], ['E', words('prompts.smith_leave')]]
			: near ? [['E', words('drills.begin', { what: gloss(ROOTS.name), level, much: along(skills, 'foraging', level) })]] : [];
	};
}
