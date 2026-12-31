import { Group, Mesh, TorusGeometry, Vector3, type BufferGeometry, type Scene } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { COMBS, Drawing, FILLS, HIVES, KEEPS, type Hum } from '../bees';
import { along, asked, calm, pays, trade } from '../craft';
import type { Game, System } from '../game';
import { INKED, ball, box, inkAt, inks, part, tube } from '../gear';
import { surface } from '../psx';
import { Shards } from '../shards';
import { growth } from '../sources';
import { takes } from '../tally';
import { ground } from '../valley';
import { gloss, words, type Word } from '../words';
import { Handwork } from './handwork';

/** How near a hive the player has to be, how far off they leave it, in metres, and how near the middle of the view, as a cosine. */
const NEAR = 2.1;
const LEAVES = 2.9;
const FACED = 0.88;
/** How high a hive is where its combs come out, how far one is drawn, and how far off bees are drawn, in metres. */
const TOP = 0.92;
const DRAWN = 0.27;
const SEEN = 26;
const BEES = 9;

const whole = (parts: BufferGeometry[]): BufferGeometry => mergeGeometries(parts)!;
/** A wooden hive of two boxes on legs, open at the top, its door toward +z. */
const hive = () =>
	whole([
		...[[-1, -1], [1, -1], [-1, 1], [1, 1]].map(([x, z]) => part(box(0.05, 0.3, 0.05), 'hide', [x * 0.18, 0.15, z * 0.16])),
		part(box(0.5, 0.04, 0.5), 'hide', [0, 0.31, 0.02]),
		...[0.45, 0.72].flatMap((y, k) => [...[-1, 1].map((s) => part(box(0.03, 0.25, 0.4), k ? 'crumb' : 'linen', [s * 0.205, y, 0])), ...[-1, 1].map((s) => part(box(0.44, 0.25, 0.03), k ? 'crumb' : 'linen', [0, y, s * 0.185]))]),
		part(box(0.46, 0.02, 0.42), 'yew', [0, 0.585, 0]),
		part(box(0.16, 0.025, 0.012), 'dark', [0, 0.36, 0.203]),
		part(box(0.36, 0.01, 0.33), 'dark', [0, 0.8, 0]),
	]);
const lid = () => whole([part(box(0.52, 0.045, 0.48), 'yew'), part(box(0.3, 0.03, 0.05), 'hide', [0, 0.035, 0])]);
const comb = () => whole([part(box(0.31, 0.2, 0.022), 'gold'), part(box(0.38, 0.026, 0.032), 'yew', [0, 0.11, 0]), ...[-1, 1].map((s) => part(box(0.018, 0.22, 0.03), 'yew', [s * 0.163, 0, 0])), ...Array.from({ length: 9 }, (_, k) => part(box(0.03, 0.03, 0.028), 'crust', [((k % 3) - 1) * 0.09 + (k > 2 && k < 6 ? 0.03 : 0), (Math.floor(k / 3) - 1) * 0.055, 0]))]);
const smoker = () => whole([part(tube(0.038, 0.042, 0.13, 9), 'steel', [0, 0.07, 0]), part(tube(0.012, 0.036, 0.07, 9), 'steel', [0, 0.17, 0]), part(box(0.05, 0.1, 0.05), 'leather', [0, 0.06, -0.06]), part(new TorusGeometry(0.041, 0.005, 5, 10), 'iron', [0, 0.02, 0], [Math.PI / 2, 0, 0])]);
const mite = () => whole([part(ball(0.013), 'gold', [0, 0, 0], [0, 0, 0], [0.8, 0.8, 1.3]), part(box(0.022, 0.022, 0.007), 'dark'), part(box(0.036, 0.003, 0.012), 'linen', [0, 0.012, 0])]);

const FLAWS: Record<Exclude<Hum, 'comb'>, Word> = { stings: 'bees.stings', chokes: 'bees.chokes' };

/** The hives by the garden: their combs are drawn between one rising of the bees and the next. */
export function apiary(game: Game, scene: Scene): System {
	const { feet, pack, skills, stage } = game;
	const { camera } = stage;
	const trades = trade();
	game.trades.push(trades);
	const map = inks();
	const plain = surface({ map, smooth: true });
	const hand = new Handwork(game, { smoker: { shape: smoker(), tip: 0.2 } });
	const bits = new Shards(map, INKED);
	scene.add(bits.mesh);
	const [body, cover, frame, bee] = [hive(), lid(), comb(), mite()];
	const hives = HIVES.map((h) => {
		const all = new Group();
		all.position.set(h.x, ground(h), h.z);
		all.rotation.y = h.yaw;
		const top = new Mesh(cover, plain);
		const combs = Array.from({ length: COMBS }, () => new Mesh(frame, plain));
		const bees = Array.from({ length: BEES }, () => new Mesh(bee, plain));
		all.add(new Mesh(body, plain), top, ...combs, ...bees);
		scene.add(all);
		all.updateMatrixWorld(true);
		return { all, top, combs, bees, middle: all.localToWorld(new Vector3(0, TOP, 0)), empty: 0, open: 0, flies: Math.random() * 20 };
	});
	type Hive = (typeof hives)[number];
	let job: { hive: Hive; work: Drawing; leaving?: boolean } | null = null;
	/** How long a puff is yet blown. */
	let puffs = 0;
	const [eye, look, to] = [new Vector3(), new Vector3(), new Vector3()];

	function leave(): void {
		if (!job || job.leaving) return;
		job.leaving = true;
		hand.leave();
	}
	function works(dt: number, pressed: { holds: boolean; strikes: boolean }): void {
		if (!job || job.leaving || !hand.ready) return;
		const { hive: own, work } = job;
		const how = work.step(dt, pressed);
		if (pressed.strikes) puffs = 0.35;
		if (puffs > 0) {
			puffs -= dt;
			bits.burst(own.middle, to.set(0, 1, 0), 2, inkAt('chalk'), 0.5);
		}
		if (how === 'comb') bits.burst(own.middle, to.set(0, 1, 0), 5, inkAt('gold'), 0.5);
		else if (how) {
			pack.news.push(words(FLAWS[how]));
			game.jolt.x += how === 'stings' ? 0.02 : 0.004;
		}
		if (work.finished) {
			takes(growth(`hive ${hives.indexOf(own)}`), () => pays(game, 'farming', KEEPS, work.spotless), KEEPS.ref);
			pack.news.push(words(work.spotless ? 'bees.spotless' : 'bees.done'));
		} else if (work.spoiled) pack.news.push(words('bees.lost'));
		if (work.finished || work.spoiled) {
			own.empty = FILLS;
			leave();
		}
	}
	function show(h: Hive, dt: number): void {
		const work = job?.hive === h && !job.leaving ? job.work : null;
		h.open += ((work ? 1 : 0) - h.open) * (1 - Math.exp(-dt * 6));
		h.top.position.set(0.44 * h.open, 0.86 - 0.42 * h.open, 0);
		h.top.rotation.z = -1.25 * h.open;
		h.combs.forEach((m, k) => {
			m.visible = work !== null && k >= work.drawn;
			m.position.set(0, 0.8 + (work && k === work.drawn ? work.out * DRAWN : 0), (k - 1) * 0.09);
		});
		const wild = work ? 0.35 + work.anger * 0.9 + (work.roused ? 0.9 : 0) : 0.25;
		h.flies += dt * (1.6 + wild * 4);
		h.bees.forEach((m, k) => {
			const a = h.flies * (0.7 + 0.09 * k) + k * 2.1;
			const r = 0.22 + 0.16 * wild + 0.06 * Math.sin(a * 1.7 + k);
			m.position.set(Math.cos(a) * r, (work ? 0.95 : 0.55) + 0.17 * Math.sin(a * 1.3 + k * 1.9), Math.sin(a) * r + 0.1);
			m.rotation.y = -a;
			m.visible = !h.empty || k < 3;
		});
	}

	return (dt) => {
		for (const h of hives) h.empty = Math.max(0, h.empty - dt);
		if (!job && !HIVES.some((h) => Math.hypot(feet.x - h.x, feet.z - h.z) < SEEN)) {
			trades.at = trades.out = false;
			trades.gauge = null;
			trades.says = [];
			return;
		}
		const pressed = asked(trades);
		bits.update(dt, eye);
		camera.getWorldPosition(eye);
		camera.getWorldDirection(look);
		const at = !job && calm(game) ? (hives.find((h) => h.middle.distanceTo(eye) < NEAR && to.copy(h.middle).sub(eye).normalize().dot(look) > FACED) ?? null) : null;
		trades.at = at !== null;
		const level = skills.level('farming');
		if (at && pressed.asks) {
			if (at.empty) pack.news.push(words('bees.empty'));
			else if (level < KEEPS.required_level) pack.news.push(words('bees.low', { level: KEEPS.required_level }));
			else {
				job = { hive: at, work: new Drawing(KEEPS, level) };
				hand.begin('smoker', at.middle);
			}
		} else if (job && !job.leaving && (pressed.asks || game.life.dead !== null || game.rides || job.hive.middle.distanceTo(eye) > LEAVES)) leave();
		if (job && !job.leaving) hand.to = to.set(1, 0, 0).applyQuaternion(camera.quaternion).multiplyScalar(puffs > 0 ? 0.13 : 0.24).add(job.hive.middle).setY(job.hive.middle.y + 0.08).clone();
		works(dt, pressed);
		hand.update(dt);
		if (job?.leaving && !hand.out) job = null;
		for (const h of hives) show(h, dt);
		trades.out = job !== null;
		const work = job && !job.leaving ? job.work : null;
		trades.gauge = work && { low: true, heat: Math.min(1, work.anger), band: { low: 0, high: 0.7 }, done: work.done, flaws: work.flaws, shades: ['#d8b070', '#d8b070', '#c0281c'] };
		trades.says = work
			? [[words('keys.hold', { key: words('keys.mouse') }), words(work.roused ? 'bees.wait' : 'bees.draw')], [words('keys.click'), words('bees.puff')], ['E', words('prompts.smith_leave')]]
			: at ? [['E', words('drills.begin', { what: gloss(KEEPS.name), level, much: along(skills, 'farming', level) })]] : [];
	};
}
