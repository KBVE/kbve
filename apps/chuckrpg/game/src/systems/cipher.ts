import { Group, Mesh, TorusGeometry, Vector3, type BufferGeometry, type Scene } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { Cipher, DESK, LETTER, READS, SIGNS, WHEELS } from '../ciphers';
import { along, asked, calm, pays, spends, trade } from '../craft';
import type { Game, System } from '../game';
import { box, inks, part, tube, type Ink } from '../gear';
import { surface } from '../psx';
import { ground } from '../valley';
import { gloss, words } from '../words';
import { Handwork } from './handwork';

/** How near the desk the player has to be, how far off they leave it, in metres, and how near the middle of the view, as a cosine. */
const NEAR = 2;
const LEAVES = 2.6;
const FACED = 0.86;
/** How high the middle of the board is, and how far it is tipped back, in metres and radians. */
const BOARD = { high: 1.12, tips: -0.85 };
/** How many keys the paper has room for, where the first is, how far they are apart, and how large a sign is, in metres. */
const ROWS = 10;
const PAPER = { top: 0.2, row: 0.029, across: 0.036, sign: 0.0105, marks: 0.075 };
const WHEEL = { y: -0.165, across: 0.085, big: 0.024 };

const whole = (parts: BufferGeometry[]): BufferGeometry => mergeGeometries(parts)!;
const up = [Math.PI / 2, 0, 0] as [number, number, number];
/** Six signs that differ in shape as well as in colour, a unit from middle to edge, facing +z. */
const sign = (k: number): BufferGeometry => {
	const flat = 0.5;
	if (k === 0) return part(tube(1, 1, flat, 12), 'red', [0, 0, 0], up);
	if (k === 1) return part(box(1.7, 1.7, flat), 'cobalt');
	if (k === 2) return part(tube(1.15, 1.15, flat, 3), 'emerald', [0, -0.15, 0], [Math.PI / 2, Math.PI, 0]);
	if (k === 3) return whole([part(box(2.1, 0.6, flat), 'dark'), part(box(0.6, 2.1, flat), 'dark')]);
	if (k === 4) return part(new TorusGeometry(0.75, 0.27, 5, 12), 'violet');
	return whole([part(box(0.55, 2.2, flat), 'hide', [-0.5, 0, 0]), part(box(0.55, 2.2, flat), 'hide', [0.5, 0, 0])]);
};
const desk = () => whole([part(box(0.09, 0.98, 0.09), 'yew', [0, 0.49, 0]), part(box(0.46, 0.05, 0.4), 'yew', [0, 0.025, 0]), part(box(0.2, 0.05, 0.2), 'hide', [0, 0.98, 0])]);
const board = () =>
	whole([
		part(box(0.56, 0.56, 0.025), 'yew', [0, 0, -0.016]),
		part(box(0.56, 0.03, 0.05), 'hide', [0, -0.285, 0.005]),
		...Array.from({ length: WHEELS }, (_, k) => part(tube(0.037, 0.037, 0.012, 14), 'gold', [(k - (WHEELS - 1) / 2) * WHEEL.across, WHEEL.y, 0.004], up)),
		...Array.from({ length: WHEELS }, (_, k) => part(tube(0.031, 0.031, 0.012, 14), 'linen', [(k - (WHEELS - 1) / 2) * WHEEL.across, WHEEL.y, 0.006], up)),
	]);
const paper = () => whole([part(box(0.32, 0.33, 0.003), 'linen', [0, 0.065, 0]), ...Array.from({ length: ROWS }, (_, k) => part(box(0.28, 0.0016, 0.002), 'crumb', [0, PAPER.top - (k + 0.5) * PAPER.row, 0.001]))]);
const quill = () => whole([part(tube(0.0035, 0.0015, 0.2, 5), 'linen', [0, 0.08, 0]), part(box(0.028, 0.12, 0.003), 'chalk', [0.004, 0.0, 0]), part(tube(0.0018, 0.0005, 0.02, 5), 'dark', [0, 0.188, 0])]);

/** The desk by the bounty board, where letters taken from outlaws are read. */
export function cipher(game: Game, scene: Scene): System {
	const { feet, pack, skills, stage } = game;
	const { camera } = stage;
	const trades = trade();
	game.trades.push(trades);
	const map = inks();
	const plain = surface({ map, smooth: true });
	const lit = surface({ map, smooth: true, glow: 0.3 });
	const hand = new Handwork(game, { quill: { shape: quill(), tip: 0.195 } });
	const all = new Group();
	all.position.set(DESK.x, ground(DESK), DESK.z);
	all.rotation.y = DESK.yaw;
	const top = new Group();
	top.position.y = BOARD.high;
	top.rotation.x = BOARD.tips;
	const sheet = new Group();
	sheet.add(new Mesh(paper(), lit));
	top.add(new Mesh(board(), plain), sheet);
	all.add(new Mesh(desk(), plain), top);
	scene.add(all);
	all.updateMatrixWorld(true);
	const signs = Array.from({ length: SIGNS }, (_, k) => sign(k));
	const lays = (size: number, x: number, y: number) => {
		const m = new Mesh(signs[0], lit);
		m.scale.setScalar(size);
		m.position.set(x, y, 0.003);
		return m;
	};
	const keys = Array.from({ length: ROWS }, (_, r) => Array.from({ length: WHEELS }, (_, k) => lays(PAPER.sign, -0.115 + k * PAPER.across, PAPER.top - r * PAPER.row)));
	const wheels = Array.from({ length: WHEELS }, (_, k) => lays(WHEEL.big, (k - (WHEELS - 1) / 2) * WHEEL.across, WHEEL.y));
	for (const m of wheels) m.position.z = 0.016;
	const pips = { gold: part(tube(0.0085, 0.0085, 0.005, 8), 'gold' as Ink, [0, 0, 0], up), steel: part(new TorusGeometry(0.0065, 0.002, 4, 9), 'dark' as Ink) };
	const marks = Array.from({ length: ROWS }, (_, r) =>
		Array.from({ length: WHEELS }, (_, k) => {
			const m = new Mesh(pips.gold, lit);
			m.position.set(PAPER.marks + k * 0.021, PAPER.top - r * PAPER.row, 0.003);
			return m;
		}),
	);
	sheet.add(...keys.flat(), ...marks.flat());
	top.add(...wheels);
	const middle = top.getWorldPosition(new Vector3());

	let job: { work: Cipher; leaving?: boolean } | null = null;
	/** How far each wheel has yet to come round. */
	const spins = Array.from({ length: WHEELS }, () => 0);
	const [eye, look, to] = [new Vector3(), new Vector3(), new Vector3()];

	function leave(): void {
		if (!job || job.leaving) return;
		job.leaving = true;
		hand.leave();
	}
	function works({ answers, strikes }: { answers: number | null; strikes: boolean }): void {
		if (!job || job.leaving || !hand.ready) return;
		const { work } = job;
		if (answers !== null && answers <= WHEELS) {
			work.turn(answers - 1);
			spins[answers - 1] = 1;
		}
		if (strikes && !work.tries()) pack.news.push(words('cipher.again'));
		if (!work.finished && !work.spoiled) return;
		if (spends(pack, READS) && work.finished) pays(game, 'shadowcraft', READS, work.spotless);
		pack.news.push(words(work.spoiled ? 'cipher.lost' : work.spotless ? 'cipher.spotless' : 'cipher.done'));
		leave();
	}
	function show(dt: number): void {
		const work = job && !job.leaving ? job.work : null;
		sheet.visible = work !== null;
		wheels.forEach((m, k) => {
			spins[k] *= Math.exp(-dt * 11);
			m.visible = work !== null;
			m.rotation.z = spins[k] * 1.2;
			if (work) m.geometry = signs[work.wheels[k]];
		});
		if (!work) return;
		for (let r = 0; r < ROWS; r++) {
			const t = work.tried[r];
			for (let k = 0; k < WHEELS; k++) {
				keys[r][k].visible = !!t;
				marks[r][k].visible = !!t && k < t.right + t.near;
				if (!t) continue;
				keys[r][k].geometry = signs[t.key[k]];
				marks[r][k].geometry = k < t.right ? pips.gold : pips.steel;
			}
		}
	}

	return (dt) => {
		if (!job && Math.hypot(feet.x - DESK.x, feet.z - DESK.z) > 20) {
			trades.at = trades.out = false;
			trades.gauge = null;
			trades.says = [];
			return;
		}
		const pressed = asked(trades);
		camera.getWorldPosition(eye);
		camera.getWorldDirection(look);
		const at = !job && calm(game) && middle.distanceTo(eye) < NEAR && to.copy(middle).sub(eye).normalize().dot(look) > FACED;
		trades.at = at;
		const level = skills.level('shadowcraft');
		if (at && pressed.asks) {
			if (!pack.count(LETTER)) pack.news.push(words('cipher.none'));
			else {
				job = { work: new Cipher(READS, level) };
				hand.begin('quill', middle);
			}
		} else if (job && !job.leaving && (pressed.asks || game.life.dead !== null || game.rides || middle.distanceTo(eye) > LEAVES)) leave();
		works(pressed);
		if (job && !job.leaving) hand.to = top.localToWorld(to.set(0.2, PAPER.top - Math.min(ROWS - 1, job.work.tried.length) * PAPER.row, 0.012)).clone();
		hand.update(dt);
		if (job?.leaving && !hand.out) job = null;
		show(dt);
		trades.out = job !== null;
		const work = job && !job.leaving ? job.work : null;
		trades.gauge = null;
		trades.says = work
			? [[`1-${WHEELS}`, words('cipher.turn')], [words('keys.click'), words('cipher.try', { count: work.spare })], ['●', words('cipher.right')], ['○', words('cipher.near')], ['E', words('prompts.smith_leave')]]
			: at ? [['E', words('drills.begin', { what: gloss(READS.name), level, much: along(skills, 'shadowcraft', level) })]] : [];
	};
}
