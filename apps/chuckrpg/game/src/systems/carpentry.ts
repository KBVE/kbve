import { Group, Mesh, Vector3, type Scene } from 'three';
import { asked, calm, free, pays, recipes, spends, trade } from '../craft';
import type { Game, System } from '../game';
import { INKED, box, inkAt, inks, part } from '../gear';
import { CLOSES } from '../jewels';
import { surface } from '../psx';
import type { HeldItem } from '../rows';
import { Shards } from '../shards';
import type { Action, Skill } from '../skill';
import { nameFor } from '../pack';
import { Menu, entry, fixes, mends } from '../tatters';
import { ground } from '../valley';
import { gloss, words, type Word } from '../words';
import { BOARD, BOW, FRAME, PIECES, SHOP, TAKES, TOOLS, bent, bolt, feathers, frame, length, line, shop, streaks, touched } from '../woodshop';
import { BOLTED, Bolting, LENGTHS, Sawing, Shaving, TURNS, Tillering, way } from '../woodwork';
import { Handwork } from './handwork';

/** How near the bench the player has to be to work at it, how far off they leave it, in metres, and how near the middle of the view, as a cosine. */
const NEAR = 1.9;
const LEAVES = 2.7;
const FACED = 0.84;
/** How far a saw goes back and forth, in metres, and how often, in radians a second. */
const STROKES = { long: 0.05, often: 17 };
/** How long a scrape or a turn of the wrench takes, in seconds, and how far that turns a bolt, in radians. */
const SCRAPES = 0.22;
const WRENCHES = 1.05;
/** How many marks the line on a board is drawn with, and how many the cut. */
const MARKS = 40;
const CUTS = 64;
/** How far beside the stave the drawknife still bites, in metres. */
const BITES = 0.075;

type Job = { a: Action; skill: Skill; leaving?: boolean; work: Sawing | Shaving | Tillering | Bolting; mends?: HeldItem };
const FLAWS: Record<'strays' | 'splits' | 'weak' | 'jumps' | 'scratches', Word> = { strays: 'carpentry.strays', splits: 'carpentry.splits', weak: 'carpentry.weak', jumps: 'carpentry.springs', scratches: 'carpentry.strips' };

/** The carpenter's bench before the woodcutter's house: boards are sawn to a line, staves shaved along their grain, bows thinned until they bend alike, and an engineer's frames bolted together. */
export function carpentry(game: Game, scene: Scene): System {
	const { pack, skills, stage } = game;
	const { camera } = stage;
	const trades = trade();
	game.trades.push(trades);
	const map = inks();
	const plain = surface({ map, smooth: true });
	const lit = surface({ map, smooth: true, glow: 0.6 });
	const hand = new Handwork(game, TOOLS);
	const bits = new Shards(map, INKED);

	const stand = new Group();
	stand.position.set(SHOP.x, ground(SHOP), SHOP.z);
	stand.rotation.y = SHOP.yaw;
	// What is worked on lies in a space of its own: x to the right, y away from the player, z up off the bench.
	const space = new Group();
	space.position.set(0, SHOP.high, SHOP.near);
	space.rotation.x = -Math.PI / 2;
	const idle = new Group();
	idle.add(new Mesh(part(box(0.6, 0.12, 0.022), 'crumb', [-0.06, -0.02, 0], [0, 0, 0.16]), plain), new Mesh(part(box(0.5, 0.09, 0.022), 'crust', [0.08, 0.05, 0.02], [0, 0, -0.1]), plain));
	const [sawn, shaved, tillered, bolted] = [new Group(), new Group(), new Group(), new Group()];
	space.add(idle, sawn, shaved, tillered, bolted);
	stand.add(new Mesh(shop(), plain), space);
	scene.add(stand, bits.mesh);
	stand.updateMatrixWorld(true);
	const middle = space.getWorldPosition(new Vector3());

	const [w, h] = SHOP.size;
	const half = BOARD.wide / 2;
	const grains = Array.from({ length: TURNS }, (_, k) => [1, -1].map((s) => new Mesh(streaks(k, s), plain)));
	const mark = part(box(w / MARKS / 1.8, 0.004, 0.002), 'dark');
	const marks = Array.from({ length: MARKS }, () => new Mesh(mark, plain));
	const slit = part(box(1, 0.007, 0.004), 'dark');
	const slits = Array.from({ length: CUTS }, () => new Mesh(slit, plain));
	sawn.add(new Mesh(part(box(w, BOARD.wide, 0.024), 'crumb', [0, 0, -0.013]), plain), ...grains.flat(), ...marks, ...slits);
	const coats = [0, 1, 2].map(length);
	const staves = Array.from({ length: LENGTHS }, (_, k) => {
		const one = new Mesh(coats[2], plain);
		one.position.set(((k + 0.5) / LENGTHS - 0.5) * w, 0, 0.02);
		return one;
	});
	const quills = staves.map((s) => {
		const one = new Mesh(feathers(), lit);
		one.position.copy(s.position);
		// Tipped to the eyes of whoever works at it.
		one.rotation.order = 'XYZ';
		one.rotation.x = 0.7;
		one.position.y = -0.016;
		return one;
	});
	shaved.add(...staves, ...quills);
	const parts = Array.from({ length: PIECES }, () => new Mesh(part(box(1, 1, 0.022), 'crust'), plain));
	const chalks = Array.from({ length: PIECES * 5 }, () => new Mesh(part(box(0.014, 0.004, 0.002), 'linen'), lit));
	const string = new Mesh(part(box(1, 0.004, 0.004), 'linen'), lit);
	const grip = new Mesh(part(box(0.07, 0.04, 0.034), 'leather', [0, BOW.low, 0.012]), plain);
	tillered.add(...parts, ...chalks, string, grip);
	const heads = { iron: bolt('iron'), bronze: bolt('gold') };
	const bolts = Array.from({ length: 6 }, () => new Mesh(heads.iron, lit));
	bolted.add(new Mesh(frame(), plain), ...bolts);
	const aims = bent(Array(PIECES).fill(1));
	chalks.forEach((m, k) => {
		const [[ax, ay], [bx, by]] = aims[Math.floor(k / 5)];
		const t = ((k % 5) + 0.5) / 5;
		m.position.set(ax + (bx - ax) * t, ay + (by - ay) * t, 0.026);
		m.rotation.z = Math.atan2(by - ay, bx - ax);
	});

	let job: Job | null = null;
	let asks: Menu | null = null;
	/** What was left before it was done. */
	const left = new Map<string, Job>();
	let scrape: { t: number; at: Vector3; part: number; done: boolean } | null = null;
	let t = 0;
	const [eye, look, o, d] = [new Vector3(), new Vector3(), new Vector3(), new Vector3()];
	const all = [...recipes('carpentry', 'workbench').map((a) => ({ a, skill: 'carpentry' as Skill })), ...BOLTED.map((a) => ({ a, skill: 'engineering' as Skill }))];

	const faced = (): boolean => {
		const to = middle.clone().sub(eye);
		return to.length() < NEAR && to.normalize().dot(look) > FACED;
	};
	/** Where on the bench the player looks, in metres from its middle, `over` it by so much. */
	function pointed(over = 0): { x: number; y: number } | null {
		space.worldToLocal(o.copy(eye));
		space.worldToLocal(d.copy(eye).add(look)).sub(o);
		if (d.z > -0.05) return null;
		const at = o.clone().addScaledVector(d, (over - o.z) / d.z);
		return Math.abs(at.x) > w * 0.6 || Math.abs(at.y) > h * 0.75 ? null : { x: at.x, y: at.y };
	}
	const out = (x: number, y: number, z: number) => space.localToWorld(new Vector3(x, y, z));
	/** Where on the board the saw is. */
	const front = (s: Sawing): [number, number] => [(s.cut - 0.5) * w, (line(job!.a.ref, s.cut) + s.off) * half];

	const menu = () =>
		new Menu(game, 'carpentry', words('carpentry.bench'), words('carpentry.line'), () => [
			...mends(game, ['dress'], (a, item) => begin(a, 'carpentry', item)),
			...all.map(({ a, skill }) => entry(game, skill, a, nameFor(a.outputs![0].item_ref), () => begin(a, skill))),
		]);

	function begin(a: Action, skill: Skill, mends?: HeldItem): void {
		asks = null;
		const level = skills.level(skill);
		const how = mends && /-bow$/.test(mends.item_ref) ? 'tiller' : way(a);
		const was = mends ? undefined : left.get(a.ref);
		job = was ? { ...was, leaving: false } : { a, skill, mends, work: how === 'saw' ? new Sawing(a, level) : how === 'shave' ? new Shaving(a, level) : how === 'bolt' ? new Bolting(a, level) : new Tillering(a, level) };
		if (how === 'bolt') for (const m of bolts) m.geometry = heads[a.inputs?.some((i) => i.item_ref === 'bronze-bolts') ? 'bronze' : 'iron'];
		if (!mends) left.delete(a.ref);
		hand.begin(TAKES[how], middle);
	}

	function leave(): void {
		if (!job || job.leaving) return;
		const { work } = job;
		if (!work.finished && !work.spoiled && !job.mends) left.set(job.a.ref, job);
		job.leaving = true;
		scrape = null;
		hand.leave();
	}

	function flawed(how: keyof typeof FLAWS): void {
		pack.news.push(words(FLAWS[how]));
		game.jolt.x += 0.006;
	}

	/** Pays for finished work, or takes what spoiled work was made of. */
	function ends(): void {
		const { a, skill, work, mends } = job!;
		if (mends) fixes(game, a, 'dress', mends, work);
		else if (!spends(pack, a)) pack.news.push(words('news.smith_short'));
		else if (work.spoiled) pack.news.push(words('carpentry.spoiled'));
		else {
			if (work.spotless) pack.news.push(words('carpentry.spotless'));
			pays(game, skill, a, work.spotless);
		}
		leave();
	}

	/** Where a bolt goes through the frame. */
	const seat = (work: Bolting, k: number): [number, number] => [work.way(k).x * FRAME.wide, work.way(k).y * FRAME.deep];

	const flies = (at: Vector3, many: number, fast: number) => bits.burst(at, look.clone().negate().setY(0.5), many, inkAt('crumb'), fast);

	function works(dt: number, { holds, strikes }: { holds: boolean; strikes: boolean }): void {
		if (!job || job.leaving || !hand.ready) return;
		const { work } = job;
		if (work instanceof Sawing) {
			const p = pointed();
			const [x, y] = front(work);
			const how = work.step(dt, p ? (p.y - y) / BOARD.leans : 0, holds);
			if (how === 'saws') t += dt;
			hand.to = out(x + Math.sin(t * STROKES.often) * STROKES.long * (how === 'saws' ? 1 : 0), y, how === 'saws' ? 0.004 : 0.05);
			if (how === 'saws' && Math.random() < dt * 24) flies(out(x, y, 0.01), 1, 0.25);
			if (how === 'strays') flawed(how);
		} else if (work instanceof Shaving) {
			const p = pointed(0.03);
			const on = p && Math.abs(p.y) < BITES;
			hand.to = p && out(Math.max(-w / 2, Math.min(w / 2, p.x)), on ? 0 : p.y, holds && on ? 0.04 : 0.09);
			const how = work.step(on ? Math.max(0, Math.min(1, p.x / w + 0.5)) : null, holds);
			if (how === 'curls') flies(out(p!.x, 0, 0.05), 5, 0.5);
			if (how === 'splits') flawed(how);
		} else if (work instanceof Bolting) {
			const p = pointed(0.03);
			if (scrape) {
				scrape.t += dt;
				const k = Math.min(1, scrape.t / SCRAPES);
				[hand.to, hand.turn] = [scrape.at, k * WRENCHES];
				if (k >= 0.5 && !scrape.done) {
					scrape.done = true;
					const how = work.press(scrape.part);
					if (how === 'closes') bits.burst(scrape.at, new Vector3(0, 1, 0), 2, inkAt('steel'), 0.25);
					else flawed(how);
				}
				if (k >= 1) [scrape, hand.turn] = [null, 0];
			} else {
				const far = bolts.map((_, k) => (p && k < work.claws ? Math.hypot(seat(work, k)[0] - p.x, seat(work, k)[1] - p.y) : Infinity));
				const near = far.indexOf(Math.min(...far));
				hand.to = p && out(...seat(work, near), 0.09);
				if (strikes && p) scrape = { t: 0, at: out(...seat(work, near), 0.05), part: near, done: false };
			}
		} else {
			const p = pointed();
			if (scrape) {
				scrape.t += dt;
				const k = Math.min(1, scrape.t / SCRAPES);
				hand.to = scrape.at.clone().add(new Vector3(0, 0.02 * (1 - Math.sin(k * Math.PI)), 0)).addScaledVector(new Vector3(1, 0, 0).transformDirection(space.matrixWorld), (k - 0.5) * 0.07);
				if (k >= 0.5 && !scrape.done) {
					scrape.done = true;
					if (work.scrape(scrape.part) === 'weak') flawed('weak');
					flies(scrape.at, 4, 0.35);
				}
				if (k >= 1) scrape = null;
			} else {
				hand.to = p && out(p.x, p.y, 0.07);
				const at = strikes && p ? touched(work.bends, p.x, p.y) : null;
				if (at !== null) scrape = { t: 0, at: out(p!.x, p!.y, 0.03), part: at, done: false };
			}
		}
		if (!scrape && (work.finished || work.spoiled)) ends();
	}

	function show(): void {
		const at = job && !job.leaving ? job : null;
		const work = at?.work;
		idle.visible = !at;
		sawn.visible = work instanceof Sawing;
		shaved.visible = work instanceof Shaving;
		tillered.visible = work instanceof Tillering;
		bolted.visible = work instanceof Bolting;
		if (work instanceof Sawing) {
			grains.forEach((both, k) => both.forEach((m, s) => (m.visible = work.grain[k] > 0 === !s)));
			marks.forEach((m, k) => {
				const u = (k + 0.5) / MARKS;
				m.position.set((u - 0.5) * w, line(at!.a.ref, u) * half, 0.002);
				m.rotation.z = Math.atan2((line(at!.a.ref, u + 0.01) - line(at!.a.ref, u - 0.01)) * half, 0.02 * w);
			});
			const been = [...work.been, [work.cut, work.off] as [number, number]];
			slits.forEach((m, k) => {
				m.visible = k + 1 < been.length;
				if (!m.visible) return;
				const [[a, p], [b, q]] = [been[k], been[k + 1]];
				const [ax, ay, bx, by] = [(a - 0.5) * w, (line(at!.a.ref, a) + p) * half, (b - 0.5) * w, (line(at!.a.ref, b) + q) * half];
				m.position.set((ax + bx) / 2, (ay + by) / 2, 0.003);
				m.rotation.z = Math.atan2(by - ay, bx - ax);
				m.scale.x = Math.hypot(bx - ax, by - ay) + 0.002;
			});
		} else if (work instanceof Shaving) {
			staves.forEach((m, k) => (m.geometry = coats[work.left[k]]));
			quills.forEach((m, k) => {
				m.visible = work.left[k] > 0;
				m.position.z = 0.04 + work.left[k] * 0.0065;
				m.rotation.z = work.grain[k] > 0 ? 0 : Math.PI;
			});
		} else if (work instanceof Bolting) {
			bolted.rotation.set(-work.lean.y * FRAME.tips, work.lean.x * FRAME.tips, 0);
			bolts.forEach((m, k) => {
				m.visible = k < work.claws;
				if (!m.visible) return;
				const turning = scrape && scrape.part === k && !scrape.done ? Math.min(1, scrape.t / SCRAPES) : 0;
				m.position.set(...seat(work, k), 0.029 + (CLOSES - work.shut[k]) * FRAME.stands);
				m.rotation.z = -(work.shut[k] + turning) * WRENCHES;
			});
		} else if (work instanceof Tillering) {
			const runs = bent(work.bends);
			runs.forEach(([[ax, ay], [bx, by]], k) => {
				const m = parts[k];
				m.position.set((ax + bx) / 2, (ay + by) / 2, 0.012);
				m.rotation.z = Math.atan2(by - ay, bx - ax);
				// What is too thick is drawn thicker than it is, to be told by eye.
				m.scale.set(Math.hypot(bx - ax, by - ay) + 0.008, BOW.thick * (1 + (work.thick[k] - 1) * 1.6) * (k === 0 || k === PIECES - 1 ? 0.8 : 1), 1);
			});
			const [[[ax, ay]], [, [bx, by]]] = [runs[0], runs[PIECES - 1]];
			string.position.set((ax + bx) / 2, (ay + by) / 2, 0.012);
			string.rotation.z = Math.atan2(by - ay, bx - ax);
			string.scale.x = Math.hypot(bx - ax, by - ay);
		}
	}

	return (dt) => {
		const pressed = asked(trades);
		bits.update(dt, eye);
		camera.getWorldPosition(eye);
		camera.getWorldDirection(look);
		trades.at = !job && calm(game) && faced();
		if (asks) {
			if (pressed.asks || !free(game) || middle.distanceTo(eye) > LEAVES) asks = trades.talk = null;
			else if (pressed.answers) trades.talk = asks.choose(pressed.answers);
		} else if (trades.at && pressed.asks && free(game)) {
			asks = menu();
			trades.talk = asks.talk();
		}
		if (job && !job.leaving && (pressed.asks || game.life.dead !== null || game.rides || middle.distanceTo(eye) > LEAVES)) leave();
		works(dt, pressed);
		hand.update(dt);
		if (job?.leaving && !hand.out) job = null;
		show();
		trades.out = job !== null;
		trades.gauge = gauge();
		trades.says = says();
	};

	function gauge(): typeof trades.gauge {
		if (!job || job.leaving) return null;
		const { work } = job;
		const { done, flaws } = work;
		if (work instanceof Sawing) return { low: true, heat: 0.5 + (work.off / work.wide) * 0.4, band: { low: 0.1, high: 0.9 }, done, flaws, shades: ['#c0281c', '#d8b070', '#c0281c'] };
		if (work instanceof Bolting) return { low: true, heat: Math.min(1, Math.hypot(work.lean.x, work.lean.y) / (work.most * 1.2)), band: { low: 0, high: 1 / 1.2 }, done, flaws, shades: ['#6a5a48', '#d8b070', '#c0281c'] };
		return { low: true, heat: 0, band: null, done, flaws };
	}

	function says(): [string, string][] {
		if (!job) return trades.at ? [['E', words('carpentry.use')]] : [];
		if (job.leaving) return [];
		const { a, work } = job;
		const what = gloss(a.name);
		const does = work instanceof Sawing ? words('carpentry.saw', { what }) : work instanceof Shaving ? words('carpentry.shave', { what }) : work instanceof Bolting ? words('carpentry.bolt', { what }) : words('carpentry.scrape', { what });
		return [[work instanceof Tillering || work instanceof Bolting ? words('keys.click') : words('keys.hold', { key: words('keys.mouse') }), does], ['E', words('prompts.smith_leave')]];
	}
}
