import { CylinderGeometry, Group, Mesh, Vector3, type BufferGeometry, type Scene } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { along, asked, calm, pays, trade } from '../craft';
import { BETS, CUPS, Cups, TABLE } from '../cups';
import type { Game, System } from '../game';
import { ball, box, inks, part, tube } from '../gear';
import { surface } from '../psx';
import { ground } from '../valley';
import { gloss, words } from '../words';
import { Handwork } from './handwork';

/** How near the crate the player has to be, how far off they leave it, in metres, and how near the middle of the view, as a cosine. */
const NEAR = 1.9;
const LEAVES = 2.6;
const FACED = 0.84;
/** How far the cups are apart, how far out one goes to pass another, and how high one is lifted, in metres. */
const CUP = { apart: 0.2, out: 0.1, lifts: 0.15, high: 0.13 };

const whole = (parts: BufferGeometry[]): BufferGeometry => mergeGeometries(parts)!;
const crate = () =>
	whole([
		part(box(0.78, 0.04, 0.5), 'yew', [0, TABLE.high - 0.02, 0]),
		part(box(0.7, 0.012, 0.42), 'emerald', [0, TABLE.high + 0.003, 0]),
		...[-1, 1].flatMap((s) => [part(box(0.05, TABLE.high - 0.04, 0.4), 'hide', [s * 0.33, (TABLE.high - 0.04) / 2, 0]), part(box(0.62, 0.09, 0.03), 'yew', [0, 0.34, s * 0.18])]),
	]);
const cup = () => whole([part(new CylinderGeometry(0.045, 0.062, CUP.high, 10, 1, true), 'crust', [0, CUP.high / 2, 0]), part(tube(0.045, 0.045, 0.008, 10), 'crust', [0, CUP.high, 0]), part(tube(0.0655, 0.0655, 0.014, 10), 'gold', [0, 0.012, 0]), part(tube(0.0525, 0.0525, 0.01, 10), 'gold', [0, CUP.high * 0.72, 0])]);

/** The crate by the road with three cups on it, which nobody is seen to move. */
export function hustle(game: Game, scene: Scene): System {
	const { feet, pack, skills, stage } = game;
	const { camera } = stage;
	const trades = trade();
	game.trades.push(trades);
	const map = inks();
	const plain = surface({ map, smooth: true });
	const hand = new Handwork(game, { finger: { shape: part(tube(0.002, 0.002, 0.004, 4), 'leather'), tip: 0.03 } });
	const all = new Group();
	all.position.set(TABLE.x, ground(TABLE), TABLE.z);
	all.rotation.y = TABLE.yaw;
	const cups = Array.from({ length: CUPS }, () => new Mesh(cup(), plain));
	const pea = new Mesh(part(ball(0.022), 'red'), plain);
	all.add(new Mesh(crate(), plain), ...cups, pea);
	scene.add(all);
	all.updateMatrixWorld(true);
	const middle = all.localToWorld(new Vector3(0, TABLE.high + 0.05, 0));
	const place = (k: number): number => (k - (CUPS - 1) / 2) * CUP.apart;

	let job: { work: Cups; leaving?: boolean } | null = null;
	const [eye, look, o, d, v] = [new Vector3(), new Vector3(), new Vector3(), new Vector3(), new Vector3()];

	/** The place the player looks at. */
	function pointed(): number {
		all.worldToLocal(o.copy(eye));
		all.worldToLocal(d.copy(eye).add(look)).sub(o);
		if (d.y > -0.05) return -1;
		const x = o.x + (d.x * (TABLE.high + 0.06 - o.y)) / d.y;
		const k = Math.round(x / CUP.apart + (CUPS - 1) / 2);
		return k >= 0 && k < CUPS ? k : -1;
	}
	function leave(): void {
		if (!job || job.leaving) return;
		job.leaving = true;
		hand.leave();
	}
	function works(dt: number, { answers, strikes }: { answers: number | null; strikes: boolean }): void {
		if (!job || job.leaving || !hand.ready) return;
		const { work } = job;
		work.step(dt);
		const k = pointed();
		hand.to = work.how === 'asks' && k >= 0 ? all.localToWorld(v.set(place(k), TABLE.high + CUP.high + 0.02, 0.05)).clone() : null;
		const how = strikes && k >= 0 ? work.lifts(k) : answers !== null ? work.lifts(answers - 1) : null;
		if (how === 'empty') pack.news.push(words('cups.empty'));
		if (work.finished) {
			pays(game, 'thievery', BETS, work.spotless);
			pack.news.push(words(work.spotless ? 'cups.spotless' : 'cups.won'));
		} else if (work.spoiled) pack.news.push(words('cups.lost'));
		if (work.finished || work.spoiled) leave();
	}
	function show(): void {
		const work = job && !job.leaving ? job.work : null;
		const up = (t: number) => Math.sin(Math.min(1, Math.min(t, 1 - t) * 4) * (Math.PI / 2)) * CUP.lifts;
		cups.forEach((m, c) => {
			const k = work ? work.at.indexOf(c) : c;
			m.position.set(place(k), TABLE.high + 0.009, 0);
			if (!work) return;
			if (work.how === 'shows' && k === work.under) m.position.y += up(work.t);
			if (work.how === 'lifts' && (k === work.lifted || k === work.under)) m.position.y += up(work.t);
			if (work.how !== 'swaps' || !work.swap.includes(k)) return;
			const [a, b] = work.swap;
			const [from, to] = k === a ? [a, b] : [b, a];
			const t = work.t * work.t * (3 - 2 * work.t);
			m.position.x = place(from) + (place(to) - place(from)) * t;
			m.position.z = Math.sin(t * Math.PI) * CUP.out * (k === a ? 1 : -1);
		});
		pea.visible = !!work && work.how !== 'swaps' && work.how !== 'asks';
		if (work) pea.position.set(place(work.under), TABLE.high + 0.03, 0);
	}

	return (dt) => {
		if (!job && Math.hypot(feet.x - TABLE.x, feet.z - TABLE.z) > 20) {
			trades.at = trades.out = false;
			trades.gauge = null;
			trades.says = [];
			return;
		}
		const pressed = asked(trades);
		camera.getWorldPosition(eye);
		camera.getWorldDirection(look);
		const at = !job && calm(game) && middle.distanceTo(eye) < NEAR && v.copy(middle).sub(eye).normalize().dot(look) > FACED;
		trades.at = at;
		const level = skills.level('thievery');
		if (at && pressed.asks) {
			job = { work: new Cups(BETS, level) };
			hand.begin('finger', middle);
		} else if (job && !job.leaving && (pressed.asks || game.life.dead !== null || game.rides || middle.distanceTo(eye) > LEAVES)) leave();
		works(dt, pressed);
		hand.update(dt);
		if (job?.leaving && !hand.out) job = null;
		show();
		trades.out = job !== null;
		const work = job && !job.leaving ? job.work : null;
		trades.gauge = work && { low: true, heat: 0, band: null, done: work.done, flaws: work.flaws };
		trades.says = work
			? [...(work.how === 'asks' ? [[words('keys.click'), words('cups.pick')] as [string, string]] : [[words('keys.mouse'), words('cups.watch')] as [string, string]]), ['E', words('cups.leave')]]
			: at ? [['E', words('drills.begin', { what: gloss(BETS.name), level, much: along(skills, 'thievery', level) })]] : [];
	};
}
