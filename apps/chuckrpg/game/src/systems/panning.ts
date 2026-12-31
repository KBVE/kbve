import { CylinderGeometry, Group, Mesh, Vector3, type Scene } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { along, asked, calm, pays, trade } from '../craft';
import type { Game, System } from '../game';
import { INKED, ball, box, inkAt, inks, part, tube, type Ink } from '../gear';
import { BARS, PANS, Panning, REFILLS } from '../panning';
import { surface } from '../psx';
import { Shards } from '../shards';
import { growth } from '../sources';
import { takes } from '../tally';
import { ground } from '../valley';
import { gloss, words } from '../words';
import { Handwork } from './handwork';

/** How near a bar the player has to be, how far off they leave it, in metres, and how near the middle of the view, as a cosine. */
const NEAR = 2;
const LEAVES = 2.7;
const FACED = 0.88;
/** How high the pan is over the gravel, how wide it is, and how far it tips, in metres and radians. */
const PAN = { high: 0.5, r: 0.2, tips: 0.16 };
/** How many stones are in a pan, and how many grains of worth under them. */
const STONES = 30;
const GRAINS = 7;

const whole = (parts: ReturnType<typeof part>[]) => mergeGeometries(parts)!;
/** A bank of gravel with a keg to rest a pan on. */
const bar = () =>
	whole([
		...Array.from({ length: 22 }, (_, k) => {
			const [a, r] = [k * 2.4, 0.22 + 0.085 * Math.sqrt(k)];
			return part(ball(0.05 + 0.03 * ((k * 7) % 5) * 0.4), (['ash', 'slate', 'chalk', 'crumb'] as const)[k % 4], [Math.cos(a) * r * 1.3, 0.015, Math.sin(a) * r], [0, k, 0], [1.2, 0.6, 1]);
		}),
		part(tube(0.13, 0.11, 0.42, 9), 'cork', [0, 0.2, 0]),
		...[0.08, 0.34].map((y) => part(tube(0.136, 0.13, 0.022, 9), 'iron', [0, y, 0])),
	]);
const pan = () => whole([part(new CylinderGeometry(PAN.r, PAN.r * 0.66, 0.055, 16, 1, true), 'iron'), part(new CylinderGeometry(PAN.r * 0.66, PAN.r, 0.056, 16, 1, true).scale(-1, 1, 1), 'steel', [0, 0, 0], [Math.PI, 0, 0]), part(tube(PAN.r * 0.67, PAN.r * 0.67, 0.006, 16), 'steel', [0, -0.026, 0])]);

/** The gravel the tarn has washed up, and a pan to look through it with. */
export function panning(game: Game, scene: Scene): System {
	const { feet, pack, skills, stage } = game;
	const { camera } = stage;
	const trades = trade();
	game.trades.push(trades);
	const map = inks();
	const plain = surface({ map, smooth: true, shine: 0.2 });
	const hand = new Handwork(game, { grip: { shape: part(tube(0.012, 0.012, 0.02, 5), 'leather'), tip: 0.02 } });
	const bits = new Shards(map, INKED);
	scene.add(bits.mesh);
	const spots = BARS.map((b) => {
		const all = new Group();
		all.position.set(b.x, ground(b), b.z);
		all.add(new Mesh(bar(), plain));
		scene.add(all);
		return { ...b, middle: new Vector3(b.x, ground(b) + PAN.high, b.z), empty: 0 };
	});
	const dish = new Group();
	const stones = Array.from({ length: STONES }, (_, k) => new Mesh(part(box(0.024, 0.016, 0.02), (['ash', 'slate', 'chalk', 'hide', 'cork'] as Ink[])[k % 5]), plain));
	const grains = Array.from({ length: GRAINS }, (_, k) => new Mesh(part(ball(k % 3 ? 0.007 : 0.01), (['steel', 'gold', 'diamond'] as Ink[])[k % 3]), plain));
	dish.add(new Mesh(pan(), plain), ...stones, ...grains);
	dish.visible = false;
	scene.add(dish);

	let job: { spot: (typeof spots)[number]; work: Panning; leaving?: boolean } | null = null;
	let turned = 0;
	const [eye, look, at] = [new Vector3(), new Vector3(), new Vector3()];

	/** Where over the pan the player looks, in metres from its middle. */
	function pointed(m: Vector3): { x: number; y: number } | null {
		if (look.y > -0.05) return null;
		at.copy(eye).addScaledVector(look, (m.y - eye.y) / look.y).sub(m);
		return Math.hypot(at.x, at.z) > 0.6 ? null : { x: at.x, y: at.z };
	}
	function leave(): void {
		if (!job || job.leaving) return;
		job.leaving = true;
		hand.leave();
	}

	return (dt) => {
		if (!job && !spots.some((s) => Math.hypot(feet.x - s.x, feet.z - s.z) < 12)) {
			trades.at = trades.out = false;
			trades.gauge = null;
			trades.says = [];
			for (const s of spots) s.empty = Math.max(0, s.empty - dt);
			return;
		}
		const pressed = asked(trades);
		bits.update(dt, eye);
		camera.getWorldPosition(eye);
		camera.getWorldDirection(look);
		for (const s of spots) s.empty = Math.max(0, s.empty - dt);
		const near = !job && calm(game) ? (spots.find((s) => s.middle.distanceTo(eye) < NEAR && s.middle.clone().sub(eye).normalize().dot(look) > FACED) ?? null) : null;
		trades.at = near !== null;
		if (near && pressed.asks) {
			if (near.empty) pack.news.push(words('panning.empty'));
			else {
				job = { spot: near, work: new Panning(PANS, skills.level('mining')) };
				hand.begin('grip', near.middle);
			}
		} else if (job && !job.leaving && (pressed.asks || game.life.dead !== null || game.rides || job.spot.middle.distanceTo(eye) > LEAVES)) leave();

		dish.visible = job !== null && !job.leaving;
		if (job && !job.leaving) {
			const { spot, work } = job;
			const p = pointed(spot.middle);
			if (hand.ready) {
				if (work.step(dt, pressed.holds ? p : null)) {
					pack.news.push(words('panning.slops'));
					bits.burst(spot.middle, new Vector3(0, 1, 0), 9, inkAt('chalk'), 0.9);
				}
				if (work.rate > 0.4 && Math.random() < dt * 9) bits.burst(spot.middle, new Vector3(p?.x ?? 0, 0.3, p?.y ?? 0).normalize(), 1, inkAt('slate'), 0.6);
			}
			const [x, y] = p ? [p.x, p.y] : [0, 0];
			const far = Math.min(1, Math.hypot(x, y) / 0.12) / (Math.hypot(x, y) || 1);
			dish.position.copy(spot.middle);
			dish.rotation.set(y * far * PAN.tips, 0, -x * far * PAN.tips);
			turned += work.rate * dt * 5;
			stones.forEach((m, k) => {
				m.visible = k >= Math.floor(work.done * STONES);
				const [a, r] = [k * 2.4 + turned, 0.115 * Math.sqrt(((k * 11) % STONES) / STONES)];
				m.position.set(Math.cos(a) * r + x * far * 0.02, -0.012 + 0.006 * (k % 3), Math.sin(a) * r + y * far * 0.02);
				m.rotation.set(k, a * 1.7, 0);
			});
			grains.forEach((m, k) => m.position.set(Math.cos(k * 2.4 + turned * 0.3) * 0.02 * Math.sqrt(k + 1), -0.019, Math.sin(k * 2.4 + turned * 0.3) * 0.02 * Math.sqrt(k + 1)));
			hand.to = new Vector3(x, 0, y).multiplyScalar(far * 0.03).add(spot.middle).addScaledVector(new Vector3(1, 0, 0).applyQuaternion(camera.quaternion), PAN.r + 0.01);
			if (work.finished) {
				takes(growth(`bar ${spots.indexOf(spot)}`), () => pays(game, 'mining', PANS, work.spotless), PANS.ref);
				pack.news.push(words(work.spotless ? 'panning.clean' : 'panning.done'));
			} else if (work.spoiled) pack.news.push(words('panning.lost'));
			if (work.finished || work.spoiled) {
				spot.empty = REFILLS;
				leave();
			}
		}
		hand.update(dt);
		if (job?.leaving && !hand.out) job = null;
		trades.out = job !== null;
		trades.gauge = job && !job.leaving ? { low: true, heat: job.work.heat, band: job.work.band, done: job.work.done, flaws: job.work.flaws, shades: ['#6a5a48', '#d8b070', '#c0281c'] } : null;
		const level = skills.level('mining');
		trades.says = job ? (job.leaving ? [] : [[words('keys.hold', { key: words('keys.mouse') }), words('panning.swirl')], ['E', words('prompts.smith_leave')]]) : near ? [['E', words('drills.begin', { what: gloss(PANS.name), level, much: along(skills, 'mining', level) })]] : [];
	};
}
