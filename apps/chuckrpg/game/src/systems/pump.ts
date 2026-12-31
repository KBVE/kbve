import { Group, Mesh, TorusGeometry, Vector3, type BufferGeometry, type Scene } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { along, asked, calm, pays, trade } from '../craft';
import { heavens } from '../day';
import type { Game, System } from '../game';
import { box, inks, part, tube, type Ink } from '../gear';
import { GRID, PLUMBS, PUMP, Plumbing, STRAIGHT, turned } from '../pipes';
import { surface } from '../psx';
import { Spray, Stream, basin } from '../stream';
import { open } from '../tarn';
import { ground } from '../valley';
import { Rings } from '../water';
import { gloss, words } from '../words';
import { Handwork } from './handwork';

/** How near the pump the player has to be, how far off they leave it, in metres, and how near the middle of the view, as a cosine. */
const NEAR = 1.9;
const LEAVES = 2.7;
const FACED = 0.84;
/** How far a pipe is from the next, and how thick one is, in metres. */
const CELL = 0.165;
const THICK = 0.026;
/** How long it runs dry again once it has been mended, in seconds. */
const HOLDS = 240;
const UP = new Vector3(0, 1, 0);

const whole = (parts: BufferGeometry[]): BufferGeometry => mergeGeometries(parts)!;
const at = (k: number): [number, number] => [((k % GRID.w) - (GRID.w - 1) / 2) * CELL, (Math.floor(k / GRID.w) - (GRID.h - 1) / 2) * CELL];
const rowAt = (y: number): number => (y - (GRID.h - 1) / 2) * CELL;
const WIDE = GRID.w * CELL;
const HIGH = GRID.h * CELL;
/** The trough under the outlet, and how high water stands in it. */
const TROUGH = { x: WIDE / 2 + 0.4, z: 0.03, w: 0.56, d: 0.44, h: 0.36, stands: 0.3 };
/** Where the outlet ends, and how wide the water that comes out of it is, by half. */
const MOUTH = WIDE / 2 + 0.12;
const POURS = 0.024;
/** How many drops fly up where it lands, and how many rings go out from there, a second. */
const SPLASHES = 34;
const RIPPLES = 5;
const frame = () =>
	whole([
		part(box(WIDE + 0.06, HIGH + 0.06, 0.03), 'yew', [0, 0, -0.05]),
		...[-1, 1].flatMap((s) => [part(box(0.07, PUMP.high + HIGH / 2 + 0.12, 0.09), 'hide', [s * (WIDE / 2 + 0.07), (HIGH / 2 + 0.12 - PUMP.high) / 2, -0.04]), part(box(WIDE + 0.22, 0.06, 0.09), 'hide', [0, s * (HIGH / 2 + 0.06), -0.04])]),
		part(box(1.3, 0.03, 0.5), 'yew', [0, HIGH / 2 + 0.2, -0.02], [0.3, 0, 0]),
		part(box(TROUGH.w, 0.1, TROUGH.d), 'slate', [TROUGH.x, 0.05 - PUMP.high, TROUGH.z]),
		...[-1, 1].flatMap((s) => [part(box(0.05, TROUGH.h, TROUGH.d), 'slate', [TROUGH.x + s * (TROUGH.w / 2 - 0.025), TROUGH.h / 2 - PUMP.high, TROUGH.z]), part(box(TROUGH.w, TROUGH.h, 0.05), 'slate', [TROUGH.x, TROUGH.h / 2 - PUMP.high, TROUGH.z + s * (TROUGH.d / 2 - 0.025)])]),
		part(tube(0.05, 0.05, PUMP.high + 0.2, 8), 'iron', [-WIDE / 2 - 0.2, (0.2 - PUMP.high) / 2, 0]),
	]);
const straight = (ink: Ink) => whole([part(tube(THICK, THICK, CELL * 0.98, 8), ink), ...[-1, 1].map((s) => part(tube(THICK * 1.35, THICK * 1.35, 0.02, 8), 'iron', [0, s * (CELL / 2 - 0.012), 0]))]);
/** Opens up and to the right. */
const bend = (ink: Ink) => whole([part(new TorusGeometry(CELL / 2, THICK, 7, 6, Math.PI / 2), ink, [CELL / 2, CELL / 2, 0], [0, 0, Math.PI]), part(tube(THICK * 1.35, THICK * 1.35, 0.02, 8), 'iron', [0, CELL / 2 - 0.012, 0]), part(tube(THICK * 1.35, THICK * 1.35, 0.02, 8), 'iron', [CELL / 2 - 0.012, 0, 0], [0, 0, Math.PI / 2])]);
const stub = () => part(tube(THICK * 1.1, THICK * 1.1, 0.13, 8), 'gold', [0, 0, 0], [0, 0, Math.PI / 2]);
const wrench = () => whole([part(box(0.024, 0.22, 0.012), 'iron', [0, 0.05, 0]), part(box(0.06, 0.03, 0.014), 'iron', [0, 0.17, 0]), ...[-1, 1].map((s) => part(box(0.018, 0.035, 0.014), 'iron', [s * 0.021, 0.198, 0]))]);

/** The village pump, whose pipes are turned until water has a way through them. */
export function pump(game: Game, scene: Scene): System {
	const { feet, pack, skills, stage } = game;
	const { camera } = stage;
	const trades = trade();
	game.trades.push(trades);
	const map = inks();
	const plain = surface({ map, smooth: true, shine: 0.25 });
	const lit = surface({ map, smooth: true, glow: 0.35 });
	const hand = new Handwork(game, { wrench: { shape: wrench(), tip: 0.21 } });
	const stream = new Stream(POURS);
	const spray = new Spray();
	const rings = new Rings();
	const all = new Group();
	all.position.set(PUMP.x, ground(PUMP), PUMP.z);
	all.rotation.y = PUMP.yaw;
	const space = new Group();
	space.position.y = PUMP.high;
	const shapes = { dry: { straight: straight('crust'), bend: bend('crust') }, wet: { straight: straight('azure'), bend: bend('azure') } };
	const pipes = Array.from({ length: GRID.w * GRID.h }, (_, k) => {
		const m = new Mesh(shapes.dry.straight, plain);
		m.position.set(...at(k), 0);
		return m;
	});
	const [inlet, outlet] = [new Mesh(stub(), plain), new Mesh(stub(), plain)];
	space.add(new Mesh(frame(), plain), inlet, outlet, ...pipes);
	const still = new Mesh(basin(TROUGH.w - 0.1, TROUGH.d - 0.1, 0.22), open(rings));
	still.position.set(TROUGH.x, TROUGH.stands - PUMP.high, TROUGH.z);
	space.add(still, stream.mesh);
	all.add(space);
	scene.add(all, spray.mesh);
	game.later.push(stream.mesh, spray.mesh);
	all.updateMatrixWorld(true);
	const middle = space.getWorldPosition(new Vector3());

	/** What it shows when nobody is at it. */
	let last = new Plumbing(PLUMBS, 0);
	let job: { work: Plumbing; leaving?: boolean } | null = null;
	let sound = 0;
	const angles = pipes.map(() => 0);
	const [eye, look, o, d, v] = [new Vector3(), new Vector3(), new Vector3(), new Vector3(), new Vector3()];

	/** The pipe the player looks at. */
	function pointed(): number {
		space.worldToLocal(o.copy(eye));
		space.worldToLocal(d.copy(eye).add(look)).sub(o);
		if (d.z > -0.05) return -1;
		const p = o.clone().addScaledVector(d, -o.z / d.z);
		const [x, y] = [Math.round(p.x / CELL + (GRID.w - 1) / 2), Math.round(p.y / CELL + (GRID.h - 1) / 2)];
		return x >= 0 && x < GRID.w && y >= 0 && y < GRID.h ? y * GRID.w + x : -1;
	}
	function leave(): void {
		if (!job || job.leaving) return;
		job.leaving = true;
		hand.leave();
	}
	function works(dt: number, { strikes, turns }: { strikes: boolean; turns: boolean }): void {
		if (!job || job.leaving || !hand.ready) return;
		const { work } = job;
		const k = pointed();
		hand.to = k < 0 ? null : space.localToWorld(v.set(...at(k), 0.05)).clone();
		if (strikes && k >= 0 && work.turn(k)) angles[k] += Math.PI / 2;
		if (turns && !work.flows) work.opens();
		const tip = work.full.at(-1);
		if (work.step(dt) === 'leaks') {
			const spot = space.localToWorld(tip === undefined ? v.set(-WIDE / 2, rowAt(work.from), 0.03) : v.set(...at(tip), 0.03));
			spray.burst(spot, look.clone().negate().setY(0.6), 40, 1.7);
			pack.news.push(words('pump.leaks'));
			game.jolt.x += 0.008;
		}
		if (work.finished) {
			pays(game, 'engineering', PLUMBS, work.spotless);
			pack.news.push(words(work.spotless ? 'pump.spotless' : 'pump.done'));
			sound = HOLDS;
		} else if (work.spoiled) pack.news.push(words('pump.lost'));
		if (work.finished || work.spoiled) leave();
	}
	function show(dt: number): void {
		const work = job?.work ?? last;
		inlet.position.set(-WIDE / 2 - 0.06, rowAt(work.from), 0);
		outlet.position.set(WIDE / 2 + 0.06, rowAt(work.to), 0);
		pipes.forEach((m, k) => {
			const mask = work.pipes[k];
			const line = mask === STRAIGHT || mask === turned(STRAIGHT);
			const base = line ? STRAIGHT : 3;
			let by = 0;
			while (turned(base, by) !== mask) by++;
			m.geometry = shapes[work.full.includes(k) ? 'wet' : 'dry'][line ? 'straight' : 'bend'];
			m.material = work.full.includes(k) ? lit : plain;
			// It comes round to where it is, rather than being there at once.
			angles[k] *= Math.exp(-dt * 16);
			m.rotation.z = (-by * Math.PI) / 2 + angles[k];
		});
	}
	/** The water that runs out of it once it is mended, and what that does where it lands. */
	function pours(dt: number): void {
		const from = rowAt((job?.work ?? last).to);
		if (!stream.mesh.visible) {
			stream.mesh.position.set(MOUTH, from, 0);
			stream.aim(TROUGH.x - MOUTH, from + PUMP.high - TROUGH.stands);
		}
		stream.update(dt, sound > 0);
		spray.update();
		if (!stream.lands) return;
		const on = space.localToWorld(v.set(TROUGH.x, TROUGH.stands - PUMP.high + 0.01, 0));
		if (Math.random() < dt * SPLASHES) spray.burst(on, UP, 1, 1.1, 0.26);
		if (Math.random() < dt * RIPPLES) rings.add({ x: on.x + (Math.random() - 0.5) * 0.04, z: on.z + (Math.random() - 0.5) * 0.04 }, heavens.uNow.value, 0.9);
	}

	return (dt) => {
		sound = Math.max(0, sound - dt);
		pours(dt);
		if (!job && Math.hypot(feet.x - PUMP.x, feet.z - PUMP.z) > 20) {
			trades.at = trades.out = false;
			trades.gauge = null;
			trades.says = [];
			return;
		}
		const pressed = asked(trades);
		camera.getWorldPosition(eye);
		camera.getWorldDirection(look);
		const near = !job && calm(game) && middle.distanceTo(eye) < NEAR && v.copy(middle).sub(eye).normalize().dot(look) > FACED;
		trades.at = near;
		const level = skills.level('engineering');
		if (near && pressed.asks) {
			if (sound) pack.news.push(words('pump.sound'));
			else {
				job = { work: new Plumbing(PLUMBS, level) };
				hand.begin('wrench', null);
			}
		} else if (job && !job.leaving && (pressed.asks || game.life.dead !== null || game.rides || middle.distanceTo(eye) > LEAVES)) leave();
		works(dt, pressed);
		hand.update(dt);
		if (job?.leaving && !hand.out) {
			last = job.work;
			job = null;
		}
		show(dt);
		trades.out = job !== null;
		const work = job && !job.leaving ? job.work : null;
		trades.gauge = work && { low: true, heat: work.left, band: { low: 0.2, high: 1 }, done: work.done, flaws: work.flaws, shades: ['#c0281c', '#d8b070', '#d8b070'] };
		trades.says = work
			? [[words('keys.click'), words('pump.turn')], ...(work.flows ? [] : [['R', words('pump.open')] as [string, string]]), ['E', words('prompts.smith_leave')]]
			: near ? [['E', words('drills.begin', { what: gloss(PLUMBS.name), level, much: along(skills, 'engineering', level) })]] : [];
	};
}
