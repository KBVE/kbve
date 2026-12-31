import { BoxGeometry, CylinderGeometry, Group, Mesh, Vector3, type BufferGeometry, type Scene } from 'three';
import { asked, calm, crafts, free, learns, list, spends, teaches, trade, wants } from '../craft';
import { CELL, SPAN } from '../dungeon';
import type { Game, System } from '../game';
import { INKED, inkAt, inks, part, whole, type Ink } from '../gear';
import { stationOf } from '../lift';
import { BOTCHES, Mending, NAMES, RUNS, SIZES, SPARES, TRAY, mends, partOf, stood, wage, type Stood, type Work } from '../machinery';
import { surface } from '../psx';
import { Shards } from '../shards';
import { levelOf } from '../stairs';
import { SIDE } from '../station';
import { words } from '../words';
import { Bench } from './bench';

/** How near one has to be to set to a part, how far off they are drawn, in metres, and how near the middle of the view, as a cosine. */
const REACH = 1.9;
const SEEN = 26;
const FACED = 0.82;
/** Half the board, how high its middle is on a wall, under a shelf and on a bench, and how far out from the wall, in metres. */
const HALF = 0.23;
const HIGH = { wall: 1.42, shelf: 1.38, bench: 0.52 };
const OFF = { wall: 0.15, shelf: 0.14, bench: 0.42 };
const UP = new Vector3(0, 1, 0);

const flat = (g: BufferGeometry) => g.rotateX(Math.PI / 2);
const teeth = (ink: Ink) => Array.from({ length: 9 }, (_, k) => (k / 9) * Math.PI * 2).map((a) => part(new BoxGeometry(0.26, 0.24, 0.2), ink, [Math.cos(a) * 0.9, Math.sin(a) * 0.9, 0], [0, 0, a]));
/** Wheels a metre from the middle to the rim, facing +z, each with something on it that shows how it turns. */
const wheel = (ink: Ink) => whole([part(flat(new CylinderGeometry(0.84, 0.84, 0.18, 12)), ink), ...teeth(ink), part(flat(new CylinderGeometry(0.2, 0.2, 0.3, 8)), 'dark'), part(new BoxGeometry(0.5, 0.13, 0.06), 'red', [0.5, 0, 0.1])]);
const cell = () => whole([part(flat(new CylinderGeometry(0.98, 0.98, 0.3, 12)), 'steel'), part(flat(new CylinderGeometry(0.78, 0.78, 0.06, 12)), 'linen', [0, 0, 0.16]), part(new BoxGeometry(0.78, 0.12, 0.05), 'red', [0.3, 0, 0.21]), part(flat(new CylinderGeometry(0.15, 0.15, 0.1, 6)), 'crust', [0, 0, 0.22])]);
const bolt = () => whole([part(flat(new CylinderGeometry(0.98, 0.98, 0.08, 14)), 'steel'), part(flat(new CylinderGeometry(0.8, 0.8, 0.3, 6)), 'iron', [0, 0, 0.14]), part(new BoxGeometry(1.1, 0.16, 0.04), 'dark', [0, 0, 0.3]), part(new BoxGeometry(0.2, 0.16, 0.05), 'red', [0.45, 0, 0.3])]);

/** What stands at a station for each: its back to the wall, facing +z, its foot on the floor. */
function housing(w: Work): BufferGeometry {
	if (w === 'bench') return whole([part(new BoxGeometry(0.62, 0.03, 0.3), 'steel', [0, 0.475, 0.33])]);
	if (w === 'shelf')
		return whole([
			part(new BoxGeometry(1.4, 0.04, 0.36), 'crust', [0, 1.7, 0.2]),
			...[-0.6, 0.6].map((x) => part(new BoxGeometry(0.04, 0.3, 0.3), 'steel', [x, 1.55, 0.17])),
			part(new BoxGeometry(0.56, 0.5, 0.06), 'steel', [0, HIGH.shelf, 0.09]),
			// Luggage nobody came back for.
			part(new BoxGeometry(0.52, 0.26, 0.26), 'leather', [-0.34, 1.85, 0.2], [0, 0.06, 0]),
			...[-0.5, -0.18].map((x) => part(new BoxGeometry(0.03, 0.27, 0.27), 'dark', [x, 1.85, 0.2], [0, 0.06, 0])),
			part(new BoxGeometry(0.36, 0.18, 0.24), 'cloth', [0.22, 1.81, 0.2], [0, -0.12, 0]),
			part(new BoxGeometry(0.1, 0.02, 0.03), 'dark', [0.22, 1.91, 0.2], [0, -0.12, 0]),
		]);
	return whole([
		part(new BoxGeometry(0.6, 0.62, 0.1), 'steel', [0, HIGH.wall, 0.06]),
		...[-0.3, 0.3].map((x) => part(new BoxGeometry(0.04, 0.66, 0.16), 'linen', [x, HIGH.wall, 0.08])),
		...[-0.33, 0.33].map((y) => part(new BoxGeometry(0.64, 0.04, 0.16), 'linen', [0, HIGH.wall + y, 0.08])),
		...(w === 'winch'
			? [part(new CylinderGeometry(0.03, 0.03, 1.2, 6), 'hide', [0.2, 2.36, 0.08]), part(new CylinderGeometry(0.03, 0.03, 1.2, 6), 'hide', [-0.2, 2.36, 0.08])]
			: w === 'cells'
				? [part(new CylinderGeometry(0.018, 0.018, 0.5, 5), 'dark', [0, 2, 0.05]), ...[-0.1, 0.1].map((x) => part(new CylinderGeometry(0.03, 0.03, 0.07, 6), x < 0 ? 'crust' : 'malachite', [x, HIGH.wall + 0.38, 0.08]))]
				: [part(new CylinderGeometry(0.03, 0.12, 0.13, 9), 'gold', [0, HIGH.wall + 0.46, 0.11]), part(new CylinderGeometry(0.02, 0.02, 0.04, 6), 'dark', [0, HIGH.wall + 0.38, 0.11])]),
	]);
}
/** The door over a cabinet's works while nobody is at them, with its sign on it. */
const SIGNS: Partial<Record<Work, () => BufferGeometry>> = { winch: () => wheel('steel').scale(0.13, 0.13, 0.13), cells: () => cell().scale(0.12, 0.12, 0.12), bell: () => wheel('gold').scale(0.11, 0.11, 0.11) };

/** The machinery of the lifts' stations, which wears and is mended by whoever will, for a wage at the clerk's window. */
export function repairs(game: Game): System {
	const { feet, me, pack, skills, stage, warren } = game;
	const scene: Scene = stage.world;
	const { camera } = stage;
	const own = trade();
	game.trades.push(own);
	const sheet = inks();
	const drab = surface({ map: sheet, smooth: true });
	const lit = surface({ map: sheet, smooth: true, glow: 0.3 });
	const lamp = surface({ map: sheet, smooth: true, glow: 1.1 });
	const kinds = ['winch', 'cells', 'bell', 'shelf', 'bench'] as const;
	const flags = { worn: part(new CylinderGeometry(0.028, 0.028, 0.03, 8).rotateX(Math.PI / 2), 'red'), runs: part(new CylinderGeometry(0.028, 0.028, 0.03, 8).rotateX(Math.PI / 2), 'emerald') };
	const all = Object.fromEntries(
		kinds.map((w) => {
			const group = new Group();
			const door = new Group();
			const sign = SIGNS[w];
			if (sign) {
				const s = new Mesh(sign(), drab);
				s.position.set(0, HIGH.wall, 0.17);
				door.add(new Mesh(whole([part(new BoxGeometry(0.56, 0.6, 0.02), 'chalk', [0, HIGH.wall, 0.14]), part(new BoxGeometry(0.03, 0.1, 0.03), 'dark', [0.22, HIGH.wall, 0.16])]), drab), s);
			}
			const flag = new Mesh(flags.worn, lamp);
			flag.position.set(0.24, w === 'bench' ? 0.5 : w === 'shelf' ? HIGH.shelf + 0.2 : HIGH.wall + 0.25, w === 'bench' ? 0.44 : w === 'shelf' ? 0.13 : 0.17);
			if (w === 'bench') flag.rotation.x = -Math.PI / 2;
			group.add(new Mesh(housing(w), drab), door, flag);
			group.visible = false;
			scene.add(group);
			game.later.push(group);
			return [w, { group, door, flag }];
		}),
	) as unknown as Record<Work, { group: Group; door: Group; flag: Mesh }>;

	const bench = new Bench(game, null, 0.05);
	bench.back.set(0.35, -0.6, 0.72).normalize();
	bench.lifts = 0.05;
	// Aside, or it would hide what turns.
	bench.holds = [1.05, -1.1];
	const shapes = { winch: wheel('iron'), bell: wheel('gold'), cells: cell(), shelf: bolt(), bench: bolt() };
	const wheels = Array.from({ length: 5 }, () => new Mesh(shapes.winch, lit));
	const spares = SPARES.map(() => new Mesh(shapes.winch, lit));
	const axle = new Mesh(part(new CylinderGeometry(0.03, 0.03, 0.1, 6).rotateX(Math.PI / 2), 'crust'), lit);
	const tray = new Mesh(whole([part(new BoxGeometry(1.9, 1.3, 0.02), 'dark', [0, -0.26, -0.06]), part(new BoxGeometry(1.7, 0.5, 0.03), 'hide', [0, TRAY, -0.06])]), lit);
	bench.board.add(tray, axle, ...wheels, ...spares);
	scene.add(bench.board);
	const sparks = new Shards(sheet, INKED);
	scene.add(sparks.mesh);
	game.later.push(sparks.mesh);

	/** For how much longer each that was mended runs, in seconds. */
	const runs: Record<string, number> = {};
	for (const [k, left] of Object.entries(game.resumes?.mended ?? {})) if (Number(left) > 0) runs[k] = Math.min(RUNS, Number(left));
	game.keeps.push((save) => {
		save.mended = Object.fromEntries(Object.entries(runs).map(([k, left]) => [k, Math.ceil(left)]));
		save.owed = game.owed;
	});

	let there: { level: number; all: Stood[] } | null = null;
	let job: { of: Stood; key: string; work: Mending } | null = null;
	/** What lies open, until the hand is off it. */
	let laid: { of: Stood; work: Mending } | null = null;
	const level = () => skills.level('engineering');

	/** Puts the machinery where the station of this floor has it. */
	function stands(now: number): void {
		if (there?.level === now) return;
		const s = stationOf(warren.shaft!, now);
		const middle = { x: (s.x + SIDE / 2) * CELL, z: (s.z + SIDE / 2) * CELL };
		there = { level: now, all: stood(s, warren.open, warren.props(middle, SIDE * CELL)) };
		for (const w of kinds) all[w].group.visible = false;
		for (const { work, at, out } of there.all) {
			const { group } = all[work];
			group.position.set(at.x, 0, at.z);
			group.rotation.y = Math.atan2(out[0], out[1]);
		}
	}

	const nearest = (): Stood | null => {
		if (!there || !game.fray?.calm) return null;
		let [best, most]: [Stood | null, number] = [null, FACED];
		for (const one of there.all) {
			const off = one.work === 'bench' ? OFF.bench : OFF.wall;
			const [dx, dz] = [one.at.x + one.out[0] * off - feet.x, one.at.z + one.out[1] * off - feet.z];
			const far = Math.hypot(dx, dz);
			const faced = (-Math.sin(me.yaw) * dx - Math.cos(me.yaw) * dz) / (far || 1);
			if (far > REACH || faced <= most || runs[partOf(there.level, one.work)]) continue;
			[best, most] = [one, faced];
		}
		return best;
	};

	function begin(of: Stood): void {
		const a = mends(of.work);
		if (level() < a.required_level || wants(a, (ref) => pack.count(ref)).length) return;
		const where = of.work === 'bench' || of.work === 'shelf' ? of.work : 'wall';
		const out = new Vector3(of.out[0], 0, of.out[1]);
		if (where === 'bench') out.y = 1.5;
		out.normalize();
		job = { of, key: partOf(there!.level, of.work), work: new Mending(a, level()) };
		laid = job;
		for (const m of [...wheels, ...spares]) m.geometry = shapes[of.work];
		bench.begin({ at: new Vector3(of.at.x + of.out[0] * OFF[where], HIGH[where] + 0.02, of.at.z + of.out[1] * OFF[where]), out, up: UP.clone().addScaledVector(out, -out.y).normalize(), half: HALF, ahead: 0.44, over: where === 'bench' ? 0.42 : 0.06 }, scene);
	}

	function touch(): void {
		const { key, work } = job!;
		const at = bench.sees();
		const did = at && work.touch(...at);
		if (!at || !did) return;
		bench.goes([{ long: 0.07, to: () => bench.aims(at, 0.01) }]);
		const right = did === 'takes' || did === 'fits';
		sparks.floor = feet.y;
		sparks.burst(bench.place(...at, 0.04), UP, right ? 5 : 3, inkAt(right ? 'gold' : 'steel'), 0.2);
		if (!right) {
			me.pitch -= 0.006;
			pack.news.push(words(work.botched ? 'news.mend_botched' : did === 'sound' ? 'news.mend_sound' : 'news.mend_misfits'));
		}
		if (work.botched) spends(pack, work.a);
		else if (work.finished && spends(pack, work.a)) {
			runs[key] = RUNS;
			game.owed += wage(work.a);
			crafts(work.a, () => learns(game, 'engineering', teaches(work.a, level(), work.spotless)));
			if (work.spotless) pack.news.push(words('news.craft_spotless'));
			pack.news.push(words('news.mended', { count: wage(work.a) }));
			sparks.burst(bench.place(0, 0.2, 0.05), UP, 14, inkAt('gold'), 0.25);
		}
		if (work.botched || work.finished) {
			job = null;
			bench.leave();
		}
	}

	function show(): void {
		if (!laid) return;
		const { work } = laid;
		work.wheels.forEach(({ u, v, size }, k) => {
			const m = wheels[k];
			m.visible = !(work.out && k === work.worn);
			m.position.set(u, v, 0.02 + 0.015 * (k % 2));
			m.scale.set(size, size, size * 0.6);
			m.rotation.z = work.turned(k);
		});
		const gap = work.wheels[work.worn];
		axle.position.set(gap.u, gap.v, 0);
		spares.forEach((m, i) => {
			const size = SIZES[work.spares[i]];
			m.position.set(SPARES[i], TRAY, 0);
			m.scale.set(size, size, size * 0.6);
		});
	}

	return (dt) => {
		const { asks, strikes } = asked(own);
		for (const k of Object.keys(runs)) if ((runs[k] -= dt) <= 0) delete runs[k];
		sparks.update(dt, camera.position);
		const { shaft } = warren;
		const now = levelOf(Math.floor(feet.x / SPAN));
		const s = shaft && stationOf(shaft, now);
		const by = !!s && Math.hypot((s.x + SIDE / 2) * CELL - feet.x, (s.z + SIDE / 2) * CELL - feet.z) < SEEN;
		if (by) stands(now);
		for (const w of kinds) {
			const { door, flag, group } = all[w];
			group.visible = by && !!there?.all.some((o) => o.work === w);
			if (!group.visible) continue;
			door.visible = laid?.of.work !== w;
			flag.geometry = runs[partOf(now, w)] ? flags.runs : flags.worn;
		}
		const near = by && !job && !bench.out && calm(game) ? nearest() : null;
		if (asks && job) {
			job = null;
			bench.leave();
		} else if (asks && near && free(game)) begin(near);
		if (job && !game.fray?.calm) {
			job = null;
			bench.leave();
		}
		laid?.work.step(dt);
		if (job && strikes && bench.ready) touch();
		show();
		bench.step(dt);
		if (bench.leaving) job = null;
		if (!bench.out) laid = null;
		own.at = near !== null;
		own.out = bench.out;
		own.gauge = job ? { low: true, heat: 0, band: { low: 0, high: 0 }, done: job.work.done, flaws: Math.min(BOTCHES, job.work.flaws) } : null;
		own.says = job ? [[words('keys.click'), words(job.work.out ? 'prompts.mend_set' : 'prompts.mend_take')], ['E', words('prompts.craft_leave')]] : near ? [['E', says(near)]] : [];
	};

	function says({ work }: Stood): string {
		const a = mends(work);
		const what = words(NAMES[work]);
		if (level() < a.required_level) return words('prompts.mend_low', { what, level: a.required_level });
		const short = wants(a, (ref) => pack.count(ref));
		return short.length ? words('prompts.mend_short', { what, list: list(short) }) : words('prompts.mend', { what });
	}
}
