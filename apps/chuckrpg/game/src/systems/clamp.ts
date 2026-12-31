import { Group, Mesh, Vector3, type BufferGeometry, type Scene } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { CHARS, CLAMP, Charring, VENTS } from '../charcoal';
import { along, asked, calm, list, pays, spends, trade, wants } from '../craft';
import type { Game, System } from '../game';
import { INKED, ball, box, inkAt, inks, part, tube } from '../gear';
import { surface } from '../psx';
import { Shards } from '../shards';
import { ground } from '../valley';
import { gloss, words } from '../words';
import { Handwork } from './handwork';

/** How near the clamp's foot the player has to be, how far off they leave it, in metres, and how near the middle of the view, as a cosine. */
const NEAR = 2.9;
const LEAVES = 3.8;
const FACED = 0.85;
/** How far from a hole the player may look and still hit it, in metres, and how long a sod takes to lay, in seconds. */
const NIGH = 0.26;
const LAYS = 0.24;

const whole = (parts: BufferGeometry[]): BufferGeometry => mergeGeometries(parts)!;
const over = (turn: number, up: number): [number, number, number] => {
	const [a, e] = [turn * Math.PI, (up * Math.PI) / 2];
	return [Math.sin(a) * Math.cos(e) * CLAMP.r, Math.sin(e) * CLAMP.high, Math.cos(a) * Math.cos(e) * CLAMP.r];
};
/** A dome of sods, with logs showing at its foot and a chimney at the top. */
const dome = () =>
	whole([
		part(ball(0.93), 'dark', [0, 0, 0], [0, 0, 0], [1, 0.97, 1]),
		...[0.08, 0.27, 0.46, 0.65, 0.84].flatMap((up, r) => {
			const many = [15, 14, 11, 8, 4][r];
			return Array.from({ length: many }, (_, k) => {
				const turn = (k + (r % 2) / 2) * (2 / many);
				const [x, y, z] = over(turn, up);
				return part(box(0.36, 0.27, 0.1), (['hide', 'emerald', 'crust'] as const)[(k * 5 + r * 3) % 3], [x, y, z], [(-up * Math.PI) / 2, turn * Math.PI, 0.1 * Math.sin(k * 3 + r)]);
			});
		}),
		...Array.from({ length: 12 }, (_, k) => part(tube(0.05, 0.05, 0.3, 7), 'cork', [Math.sin(k * 0.524) * 0.98, 0.05, Math.cos(k * 0.524) * 0.98], [Math.PI / 2, 0, -k * 0.524])),
		part(tube(0.07, 0.09, 0.12, 7), 'dark', [0, CLAMP.high + 0.02, 0]),
	]);
const spade = () => whole([part(tube(0.013, 0.014, 0.5, 6), 'yew', [0, 0.12, 0]), part(box(0.15, 0.2, 0.012), 'iron', [0, 0.46, 0]), part(box(0.17, 0.12, 0.05), 'emerald', [0, 0.5, 0.03])]);

/** The charcoal clamp: wood under turf, whose skin is kept whole while it burns. */
export function clamp(game: Game, scene: Scene): System {
	const { feet, pack, skills, stage } = game;
	const { camera } = stage;
	const trades = trade();
	game.trades.push(trades);
	const map = inks();
	const plain = surface({ map, smooth: true });
	const lit = surface({ map, smooth: true, glow: 0.9 });
	const hand = new Handwork(game, { spade: { shape: spade(), tip: 0.52 } });
	const bits = new Shards(map, INKED);
	const all = new Group();
	all.position.set(CLAMP.x, ground(CLAMP), CLAMP.z);
	all.rotation.y = CLAMP.yaw;
	const [ember, damp] = [part(ball(0.1), 'red', [0, 0, 0], [0, 0, 0], [1, 0.75, 0.6]), part(ball(0.085), 'chalk', [0, 0, 0], [0, 0, 0], [1, 0.7, 0.5])];
	const holes = VENTS.map(({ turn, up }) => {
		const m = new Mesh(ember, lit);
		m.position.set(...over(turn, up)).multiplyScalar(1.03);
		m.rotation.set((-up * Math.PI) / 2, turn * Math.PI, 0, 'YXZ');
		m.visible = false;
		return m;
	});
	all.add(new Mesh(dome(), plain), ...holes);
	scene.add(all, bits.mesh);
	all.updateMatrixWorld(true);
	const spots = holes.map((m) => m.getWorldPosition(new Vector3()));
	const outs = VENTS.map(({ turn, up }) => new Vector3(...over(turn, up)).applyQuaternion(all.quaternion).normalize());
	const middle = all.localToWorld(new Vector3(0, 0.5, 0.45));

	let job: { work: Charring; leaving?: boolean } | null = null;
	let lay: { t: number; at: Vector3; k: number; done: boolean } | null = null;
	const [eye, look, v] = [new Vector3(), new Vector3(), new Vector3()];

	/** The place nearest to where the player looks, if any is near. */
	function pointed(): number {
		const far = spots.map((s) => {
			const on = v.copy(s).sub(eye).dot(look);
			return v.copy(eye).addScaledVector(look, on).distanceTo(s);
		});
		const least = Math.min(...far);
		return least < NIGH ? far.indexOf(least) : -1;
	}
	function leave(): void {
		if (!job || job.leaving) return;
		job.leaving = true;
		hand.leave();
	}
	function works(dt: number, strikes: boolean): void {
		if (!job || job.leaving || !hand.ready) return;
		const { work } = job;
		if (work.step(dt)) {
			pack.news.push(words('clamp.catches'));
			game.jolt.x += 0.008;
		}
		const k = pointed();
		if (strikes && k >= 0 && !lay) lay = { t: 0, at: spots[k], k, done: false };
		hand.to = lay ? lay.at.clone().addScaledVector(look, -0.08) : k >= 0 ? spots[k].clone().addScaledVector(look, -0.35) : null;
		if (lay) {
			lay.t += dt;
			if (lay.t >= LAYS / 2 && !lay.done) {
				lay.done = true;
				const how = work.lays(lay.k);
				bits.burst(lay.at, outs[lay.k], how === 'nothing' ? 2 : 8, inkAt('hide'), 0.6);
				if (how === 'chokes') pack.news.push(words('clamp.chokes'));
			}
			if (lay.t >= LAYS) lay = null;
		}
		work.holes.forEach((h, n) => {
			if (!h || Math.random() > dt * 22) return;
			bits.burst(spots[n], v.copy(outs[n]).setY(1.4), 1, inkAt(h.how === 'burns' ? 'azure' : 'linen'), 0.55);
		});
		if (work.finished) {
			pays(game, 'woodcutting', CHARS, work.spotless);
			pack.news.push(words(work.spotless ? 'clamp.spotless' : 'clamp.done'));
		} else if (work.spoiled) pack.news.push(words('clamp.lost'));
		if (work.finished || work.spoiled) leave();
	}
	function show(now: number): void {
		const work = job && !job.leaving ? job.work : null;
		holes.forEach((m, k) => {
			const h = work?.holes[k];
			m.visible = !!h;
			if (!h) return;
			m.geometry = h.how === 'burns' ? ember : damp;
			m.scale.setScalar(h.how === 'burns' ? 0.5 + Math.min(0.9, h.t * 0.32) + 0.06 * Math.sin(now * 21 + k) : 0.7);
		});
		if (work) game.fires.push({ at: middle, lit: 0.15 + 0.6 * work.worst });
	}

	return (dt, now) => {
		if (!job && Math.hypot(feet.x - CLAMP.x, feet.z - CLAMP.z) > 25) {
			trades.at = trades.out = false;
			trades.gauge = null;
			trades.says = [];
			return;
		}
		const pressed = asked(trades);
		bits.update(dt, eye);
		camera.getWorldPosition(eye);
		camera.getWorldDirection(look);
		const at = !job && calm(game) && middle.distanceTo(eye) < NEAR && v.copy(middle).sub(eye).normalize().dot(look) > FACED;
		trades.at = at;
		const level = skills.level('woodcutting');
		if (at && pressed.asks) {
			const short = wants(CHARS, (ref) => pack.count(ref));
			if (level < CHARS.required_level) pack.news.push(words('clamp.low', { level: CHARS.required_level }));
			else if (short.length || !spends(pack, CHARS)) pack.news.push(words('talk.smith.short', { list: list(short) }));
			else {
				job = { work: new Charring(CHARS, level) };
				lay = null;
				hand.begin('spade', null);
			}
		} else if (job && !job.leaving && (pressed.asks || game.life.dead !== null || game.rides || middle.distanceTo(eye) > LEAVES)) leave();
		works(dt, pressed.strikes);
		hand.update(dt);
		if (job?.leaving && !hand.out) job = null;
		show(now);
		trades.out = job !== null;
		const work = job && !job.leaving ? job.work : null;
		trades.gauge = work && { low: true, heat: work.worst, band: { low: 0, high: 0.6 }, done: work.done, flaws: work.flaws, shades: ['#d8b070', '#d8b070', '#c0281c'] };
		trades.says = work
			? [[words('keys.click'), words('clamp.sod')], ['E', words('clamp.leave')]]
			: at ? [['E', words('clamp.begin', { what: gloss(CHARS.name), list: list((CHARS.inputs ?? []).map((i) => ({ ref: i.item_ref, count: i.quantity }))), level, much: along(skills, 'woodcutting', level) })]] : [];
	};
}
