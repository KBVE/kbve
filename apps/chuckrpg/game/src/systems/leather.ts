import { Color, Group, Mesh, Raycaster, Vector3, type BufferGeometry, type Scene, type SkinnedMesh } from 'three';
import { WOLF, claim } from '../claims';
import { asked, calm, crafts, free, gives, learns, recipes, spends, stows, teaches, trade } from '../craft';
import { craftOf } from '../jewels';
import { SKINNED } from '../belongings';
import { part as piece } from '../figures';
import { Struck, type Game, type System } from '../game';
import { INKED, box, inkAt, inks, part } from '../gear';
import { DAMP, Flensing, PARTS, PULL, STROKES, Scraping, Stitching, TUFTS, Tanning } from '../hide';
import { surface } from '../psx';
import { offers, salvaged } from '../salvage';
import { npcdb, type HeldItem } from '../rows';
import { nameFor } from '../pack';
import { Menu, entry, fixes, mends } from '../tatters';
import { toggle } from '../menu';
import { Shards } from '../shards';
import { action, type Action } from '../skill';
import { BOARDS, TOOLS, along, bench, cut, damp, lacing, on, rack, seam, sheet, table, tuft, type Board } from '../tannery';
import { ground } from '../valley';
import { Wolf } from '../wolf';
import { gloss, words, type Word } from '../words';
import { Handwork } from './handwork';
import { pelt } from './wolves';

/** How near a board the player has to be to work at it, how far off they leave it, in metres, and how near the middle of the view, as a cosine. */
export const NEAR = 1.8;
const LEAVES = 2.6;
export const FACED = 0.86;
/** How far off a carcass is left, in metres. */
const PARTS_FROM = 2.8;
/** How long the hand takes to put a brush or an awl to a place and draw it back, in seconds. */
const DABS = 0.2;
/** How many marks a stroke is drawn with, how wide the strokes lie apart and how far they wander, in metres, and how far off the skin they lie. */
const MARKS = 22;
const LINES = { apart: 0.1, wanders: 0.035, over: 0.012 };
/** What a thing taken apart is laid out as. */
const TEARS = { leatherworking: 'sew-tears', tailoring: 'darn-cloth' } as const;
const RAW = new Color(0.98, 0.86, 0.68);
const TANNED = new Color(0.6, 0.36, 0.18);

type Job = { a: Action; leaving?: boolean } & (
	| { board: null; e: number; work: Flensing; lines: number[][][] | null }
	| { board: Board; work: Scraping | Tanning }
	| { board: Board; work: Stitching; line: [number, number][]; mends?: HeldItem; old?: HeldItem }
);

const FLAWS: Record<string, Word> = { slips: 'leather.slips', through: 'leather.through', tears: 'leather.tears', sodden: 'leather.sodden', cracks: 'leather.cracks', near: 'leather.near', wide: 'leather.wide', off: 'leather.off' };

/** Skinning what lies dead in the valley, and all that is done to a hide at the rack and the bench behind the smithy, with a tailor's table beside them. */
export function leather(game: Game, scene: Scene): System {
	const { feet, pack, skills, stage } = game;
	const { camera } = stage;
	const trades = trade();
	game.trades.push(trades);
	const map = inks();
	const plain = surface({ map, smooth: true });
	const lit = surface({ map, smooth: true, glow: 0.7 });
	// The line to cut along shows through the grass a carcass lies in.
	const over = surface({ map, smooth: true, glow: 0.9 });
	over.depthTest = false;
	const hand = new Handwork(game, TOOLS);
	const bits = new Shards(map, INKED);
	scene.add(bits.mesh);

	/** Each board's own things, and a space whose middle is that of what is worked on it, x to the right, y up it, and z out of it. */
	const spaces = new Map(
		BOARDS.map((b) => {
			const all = new Group();
			all.position.set(b.x, ground(b), b.z);
			all.rotation.y = b.yaw;
			const space = new Group();
			space.position.y = b.high;
			space.rotation.x = -b.leans;
			const idle = new Group();
			if (b.at === 'tanning-rack') {
				const hide = new Mesh(sheet('crumb'), plain);
				hide.scale.set(...b.size, 1);
				idle.add(hide);
				const laces = new Mesh(lacing(), plain);
				laces.scale.set(...b.size, 1);
				space.add(laces);
			} else {
				const scrap = new Mesh(part(box(0.3, 0.2, 0.012), b.skill === 'tailoring' ? 'linen' : 'leather', [0.05, 0, 0.004], [0, 0, 0.2]), plain);
				idle.add(scrap);
			}
			all.add(new Mesh(b.at === 'tanning-rack' ? rack() : b.skill === 'tailoring' ? table() : bench(), plain), space);
			space.add(idle);
			scene.add(all);
			all.updateMatrixWorld(true);
			return [b, { all, space, idle, middle: space.getWorldPosition(new Vector3()) }];
		}),
	);

	const [furred, tanned, sewn] = [new Group(), new Group(), new Group()];
	const back = new Mesh(sheet('crumb'), plain);
	const tufts = Array.from({ length: TUFTS.across * TUFTS.down }, (_, k) => new Mesh(tuft(k), plain));
	furred.add(back, ...tufts);
	const damps = Array.from({ length: PARTS.across * PARTS.down }, (_, k) => new Mesh(damp(k), surface({ map, smooth: true, shine: 0.3 })));
	tanned.add(...damps);
	const pieces = new Map<string, BufferGeometry>();
	const pieceOf = (ref: string): BufferGeometry => pieces.get(ref) ?? pieces.set(ref, cut(ref)).get(ref)!;
	const slab = new Mesh(pieceOf('sew-tears'), plain);
	const chalk = Array.from({ length: 60 }, () => new Mesh(part(box(0.006, 0.0025, 0.002), 'crumb'), plain));
	const holes = Array.from({ length: 24 }, () => new Mesh(part(box(0.009, 0.009, 0.003), 'dark'), plain));
	const threads = Array.from({ length: 24 }, () => new Mesh(part(box(1, 0.005, 0.005), 'linen'), lit));
	sewn.add(slab, ...chalk, ...holes, ...threads);
	const marks = Array.from({ length: MARKS * STROKES }, () => new Mesh(part(box(0.02, 0.006, 0.006), 'gold'), over));
	const cuts = Array.from({ length: MARKS * STROKES }, () => new Mesh(part(box(0.034, 0.011, 0.006), 'red'), plain));
	const spot = new Mesh(part(box(0.016, 0.016, 0.016), 'crumb'), over);
	for (const m of [...marks, spot]) m.renderOrder = 5;
	const groups = [furred, tanned, sewn];
	for (const one of [...groups, ...marks, ...cuts, spot, bits.mesh]) {
		one.visible = false;
		scene.add(one);
		game.later.push(one);
	}

	let job: Job | null = null;
	let asks: { board: Board; menu: Menu } | null = null;
	/** What was left before it was done, by what it is or whose skin it is, and those that have been skinned. */
	const left = new Map<string | number, Job>();
	const skinned = new WeakSet<object>();
	/** Those that are the player's to skin, and those they have asked the zone for. */
	const mine = new WeakSet<Wolf>();
	const waits = new WeakSet<Wolf>();
	/** A dab of the brush or a push of the awl: how long ago it was begun, and where it comes down. */
	let dabs: { t: number; at: Vector3; does: () => void; done: boolean } | null = null;
	const [eye, look, o, d] = [new Vector3(), new Vector3(), new Vector3(), new Vector3()];
	const caster = new Raycaster();

	const middleOf = (j: Job): Vector3 => (j.board ? spaces.get(j.board)!.middle : Struck[j.e]?.middle ?? eye);
	const faced = (): Board | null =>
		BOARDS.find((b) => {
			const to = spaces.get(b)!.middle.clone().sub(eye);
			return to.length() < NEAR && to.normalize().dot(look) > FACED;
		}) ?? null;

	/** Where on a board the player looks, in metres from its middle, or null past its edge. */
	function pointed(b: Board): { x: number; y: number; at: Vector3 } | null {
		const { space } = spaces.get(b)!;
		space.worldToLocal(o.copy(eye));
		space.worldToLocal(d.copy(eye).add(look)).sub(o);
		if (d.z > -0.05) return null;
		const at = o.clone().addScaledVector(d, -o.z / d.z);
		if (Math.abs(at.x) > b.size[0] * 0.58 || Math.abs(at.y) > b.size[1] * 0.58) return null;
		return { x: at.x, y: at.y, at: space.localToWorld(at.clone()) };
	}

	const menu = (board: Board) => {
		const rack = board.at === 'tanning-rack';
		const { skill } = board;
		const sews = skill === 'tailoring';
		return new Menu(game, skill, words(rack ? 'leather.rack' : sews ? 'tailor.bench' : 'leather.bench'), words(rack ? 'leather.rack_line' : sews ? 'tailor.bench_line' : 'leather.bench_line'), () => [
			...(rack ? [] : mends(game, [sews ? 'darn' : 'sew'], (a, item) => begin(board, a, item))),
			...recipes(skill, board.at).filter((a) => !craftOf(a)).map((a) => entry(game, skill, a, nameFor(a.outputs![0].item_ref), () => begin(board, a))),
			...(rack ? [] : offers(game, skill, (a, item) => begin(board, a, undefined, item))),
		]);
	};

	function begin(board: Board, a: Action, mends?: HeldItem, old?: HeldItem): void {
		asks = null;
		const level = skills.level(board.skill);
		const key = `${a.ref} ${board.at}`;
		const was = mends || old ? undefined : left.get(key);
		if (was) job = { ...was, leaving: false } as Job;
		else if (a.ref === 'scrape-pelt') job = { a, board, work: new Scraping(a, level) };
		else if (a.ref === 'tan-leather') job = { a, board, work: new Tanning(a, level) };
		else job = { a, board, work: new Stitching(a, level), line: seam(old ? TEARS[board.skill] : a.ref, board.size), mends, old };
		if (!mends && !old) left.delete(key);
		hand.begin(a.ref === 'scrape-pelt' ? 'scraper' : a.ref === 'tan-leather' ? 'brush' : board.skill === 'tailoring' ? 'needle' : 'awl', spaces.get(board)!.middle);
	}

	/** Has the player set to skinning what lies there, or look through what is left of it. */
	function flay(e: number): void {
		const wolf = Struck[e];
		if (!(wolf instanceof Wolf)) return;
		if (skinned.has(wolf)) return opens(e);
		// One that fell to the player alone was never the zone's.
		if (!mine.has(wolf) && (wolf.no !== null || game.apart)) {
			if (waits.has(wolf)) return;
			waits.add(wolf);
			return claim(
				game,
				WOLF + wolf.no,
				(made) => {
					waits.delete(wolf);
					if (!made) return;
					mine.add(wolf);
					if (!job && free(game) && Struck[e] === wolf) flay(e);
				},
				'online.first',
			);
		}
		const a = action('leatherworking', 'skin-hide');
		const was = left.get(e);
		job = was && !was.board && was.work instanceof Flensing ? { ...was, lines: null, leaving: false } : { a, board: null, e, work: new Flensing(a, skills.level('leatherworking')), lines: null };
		left.delete(e);
		hand.begin('knife', wolf.middle.setY(wolf.at.y + 0.3));
	}

	const opens = (e: number) => toggle(game, { pack: pelt(game, e), name: gloss(npcdb['timber-wolf'].name), e, dead: true });

	function leave(): void {
		if (!job || job.leaving) return;
		const { work } = job;
		if (!work.finished && !work.spoiled && !('mends' in job && (job.mends || job.old))) left.set(job.board ? `${job.a.ref} ${job.board.at}` : job.e, job);
		job.leaving = true;
		dabs = null;
		hand.leave();
	}

	function flawed(how: string): void {
		pack.news.push(words(FLAWS[how]));
		game.jolt.x += 0.006;
	}

	/** Pays for finished work, or takes what spoiled work was made of. */
	function ends(): void {
		if (!job) return;
		const { a, work } = job;
		const skill = job.board?.skill ?? 'leatherworking';
		const level = skills.level(skill);
		if (!job.board) {
			const wolf = Struck[job.e];
			if (wolf) skinned.add(wolf);
			const on = pelt(game, job.e);
			if (work.spoiled) {
				for (const ref of SKINNED) if (ref === 'wolf-pelt') on.take(ref);
				pack.news.push(words('leather.spoiled_hide'));
			}
		} else if ('mends' in job && job.mends) {
			fixes(game, a, skill === 'tailoring' ? 'darn' : 'sew', job.mends, work);
			return leave();
		} else if ('old' in job && job.old) {
			if (salvaged(game, skill, a, job.old, work) && work.spoiled) pack.news.push(words('leather.spoiled'));
			return leave();
		} else if (!spends(pack, a)) {
			pack.news.push(words('news.smith_short'));
			return leave();
		} else if (work.spoiled) pack.news.push(words('leather.spoiled'));
		if (work.finished) {
			crafts(a, () => {
				stows(pack, gives(a, level, Math.random));
				if (work.spotless) pack.news.push(words('leather.spotless'));
				learns(game, skill, teaches(a, level, work.spotless));
			});
		}
		leave();
	}

	/** The strokes over a carcass as it lies: along it from its neck back, each on the skin as it is seen from here. */
	function strokes(wolf: Wolf): number[][][] {
		const body = piece(wolf.figure, 'body') as SkinnedMesh;
		body.updateWorldMatrix(true, false);
		const count = body.geometry.getAttribute('position').count;
		const every = Math.max(1, Math.floor(count / 1500));
		const all: Vector3[] = [];
		for (let k = 0; k < count; k += every) all.push(body.localToWorld(body.getVertexPosition(k, new Vector3())));
		const bone = (name: string) => wolf.figure.getObjectByName(name)!.getWorldPosition(new Vector3());
		const [neck, tail] = [bone('Wolf_-Neck'), bone('Wolf_-Pelvis')];
		const long = tail.clone().sub(neck);
		const toEye = eye.clone().sub(neck.clone().lerp(tail, 0.5)).normalize();
		const side = long.clone().cross(toEye).normalize();
		// From whichever end is on the left as it is seen.
		const flips = long.dot(new Vector3(1, 0, 0).applyQuaternion(camera.quaternion)) < 0;
		return Array.from({ length: STROKES }, (_, s) =>
			Array.from({ length: MARKS }, (_, k) => {
				const t = k / (MARKS - 1);
				const p = neck.clone().addScaledVector(long, 0.02 + 0.96 * (flips !== (s === 1) ? 1 - t : t)).addScaledVector(side, (s - 1) * LINES.apart + LINES.wanders * Math.sin(t * 5 + s * 2.1));
				const ray = p.clone().sub(eye).normalize();
				let [near, weight] = [0, 0];
				const seen = all.map((v) => ({ v: v.clone().sub(eye), far: 0 })).map(({ v }) => ({ deep: v.dot(ray), off: Math.sqrt(Math.max(0, v.lengthSq() - v.dot(ray) ** 2)) })).filter((v) => v.off < 0.09);
				const front = Math.min(...seen.map((v) => v.deep));
				for (const { deep, off } of seen) {
					if (deep > front + 0.12) continue;
					const w = 1 / (0.01 + off);
					[near, weight] = [near + deep * w, weight + w];
				}
				return eye.clone().addScaledVector(ray, (weight ? near / weight : p.distanceTo(eye)) - LINES.over).toArray();
			}),
		);
	}

	/** Where along a stroke in the room the player looks. */
	function sighted(line: number[][]): { along: number; off: number; at: Vector3 } {
		let best = { along: 0, off: Infinity, at: new Vector3() };
		const near = new Vector3();
		for (let k = 1; k < line.length; k++) {
			caster.ray.set(eye, look);
			const [a, b] = [new Vector3(...line[k - 1]), new Vector3(...line[k])];
			const off = Math.sqrt(caster.ray.distanceSqToSegment(a, b, undefined, near));
			if (off < best.off) best = { along: (k - 1 + near.distanceTo(a) / Math.max(1e-6, a.distanceTo(b))) / (line.length - 1), off, at: near.clone() };
		}
		return best;
	}

	function works(dt: number, { holds, strikes }: { holds: boolean; strikes: boolean }): void {
		if (!job || job.leaving || !hand.ready) return;
		const { work } = job;
		if (!job.board) {
			const wolf = Struck[job.e] as Wolf | undefined;
			if (!wolf) return leave();
			job.lines ??= strokes(wolf);
			const line = job.lines[Math.min(STROKES - 1, job.work.stroke)];
			const { along: t, off, at } = sighted(line);
			const far = Math.min(1.8, new Vector3(...on(line, job.work.cut)).distanceTo(eye));
			hand.to = off < 0.12 ? at : eye.clone().addScaledVector(look, far);
			const how = job.work.step(dt, t, off, holds);
			if (how === 'cuts' && Math.random() < dt * 14) bits.burst(at, look.clone().negate(), 1, inkAt('red'), 0.2);
			if (how === 'slips' || how === 'through') flawed(how);
		} else if (work instanceof Scraping) {
			const p = pointed(job.board);
			const [w, h] = job.board.size;
			hand.to = p?.at ?? null;
			if (p) hand.to = p.at.addScaledVector(look, holds ? 0.004 : -0.05);
			const how = work.step(dt, p && Math.abs(p.x) < w / 2 && Math.abs(p.y) < h * 0.56 ? { u: p.x / w + 0.5, h: Math.max(0, Math.min(1, p.y / h + 0.5)) } : null, holds);
			if (how === 'scrapes' && p) bits.burst(p.at, look.clone().negate().setY(-0.4), 3, inkAt('fur'), 0.4);
			if (how === 'tears') flawed(how);
		} else {
			const p = pointed(job.board);
			if (dabs) {
				dabs.t += dt;
				const k = Math.min(1, dabs.t / DABS);
				hand.to = dabs.at.clone().addScaledVector(look, k < 0.5 ? 0.004 : -0.07);
				if (k >= 0.5 && !dabs.done) {
					dabs.done = true;
					dabs.does();
				}
				if (k >= 1) dabs = null;
			} else hand.to = p ? p.at.clone().addScaledVector(look, -0.07) : null;
			if (work instanceof Tanning) {
				if (work.step(dt) !== null) flawed('cracks');
				const [w, h] = job.board.size;
				if (strikes && p && !dabs) {
					const k = PARTS.across * Math.max(0, Math.min(PARTS.down - 1, Math.floor((0.5 - p.y / h) * PARTS.down))) + Math.max(0, Math.min(PARTS.across - 1, Math.floor((p.x / w + 0.5) * PARTS.across)));
					dabs = {
						t: 0, at: p.at, done: false,
						does: () => {
							const how = work.daub(k);
							bits.burst(p.at, look.clone().negate().setY(-0.6), 4, inkAt('hide'), 0.25);
							if (how === 'sodden') flawed(how);
						},
					};
				}
			} else if ('line' in job && strikes && p && !dabs) {
				const { line } = job;
				const { along: t, off } = along(line, [p.x, p.y]);
				dabs = {
					t: 0, at: p.at, done: false,
					does: () => {
						const how = (work as Stitching).pierce(t, off);
						if (how !== 'holds') flawed(how);
					},
				};
			}
		}
		if (work.finished || work.spoiled) ends();
	}

	function show(): void {
		const at = job?.board && !job.leaving ? job : null;
		for (const [b, { idle }] of spaces) idle.visible = at?.board !== b;
		for (const g of groups) g.visible = false;
		const lines = job && !job.board && !job.leaving ? job.lines : null;
		for (const m of [...marks, ...cuts]) m.visible = false;
		spot.visible = false;
		if (lines && job && !job.board) {
			const { stroke, cut } = job.work;
			lines.forEach((line, s) =>
				line.forEach((p, k) => {
					const t = k / (MARKS - 1);
					const through = s < stroke || (s === stroke && t <= cut);
					if (!through && s !== stroke) return;
					const m = (through ? cuts : marks)[s * MARKS + k];
					m.visible = true;
					m.position.set(p[0], p[1], p[2]);
					const next = line[Math.min(MARKS - 1, k + 1)];
					const way = new Vector3(...(k === MARKS - 1 ? p : next)).sub(new Vector3(...(k === MARKS - 1 ? line[k - 1] : p))).normalize();
					m.quaternion.setFromUnitVectors(new Vector3(1, 0, 0), way);
				}),
			);
			if (stroke < STROKES) {
				spot.visible = true;
				spot.position.fromArray(on(lines[stroke], cut));
			}
		}
		if (!at) return;
		const { space } = spaces.get(at.board!)!;
		const { work } = at;
		const g = work instanceof Scraping ? furred : work instanceof Tanning ? tanned : sewn;
		g.visible = true;
		if (g.parent !== space) space.add(g);
		g.position.z = 0.012;
		const [w, h] = at.board!.size;
		if (work instanceof Stitching && 'line' in at) {
			slab.geometry = pieceOf(at.old ? TEARS[at.board.skill] : at.a.ref);
			slab.scale.set(w, h, 1);
			const { line } = at;
			chalk.forEach((m, k) => {
				const [x, y] = on(line, (k + 0.5) / chalk.length);
				m.position.set(x, y, 0.009);
			});
			holes.forEach((m, k) => {
				m.visible = k < work.holes.length;
				if (m.visible) m.position.set(...(on(line, work.holes[k]) as [number, number]), 0.009);
			});
			threads.forEach((m, k) => {
				m.visible = k + 1 < work.holes.length;
				if (!m.visible) return;
				const [a, b] = [on(line, work.holes[k]), on(line, work.holes[k + 1])];
				m.position.set((a[0] + b[0]) / 2, (a[1] + b[1]) / 2, 0.011);
				m.rotation.z = Math.atan2(b[1] - a[1], b[0] - a[0]);
				m.scale.x = Math.hypot(b[0] - a[0], b[1] - a[1]) * 0.86;
			});
			return;
		}
		g.scale.set(w, h, 1);
		if (work instanceof Scraping) tufts.forEach((m, k) => (m.visible = !work.off[k]));
		else if (work instanceof Tanning)
			damps.forEach((m, k) => {
				const { uniforms } = m.material as typeof plain;
				const wet = Math.max(0, Math.min(1, work.tan[k] >= 1 ? 0.35 : work.wet[k]));
				(uniforms.uTint.value as Color).copy(RAW).lerp(TANNED, work.tan[k]).multiplyScalar(1.12 - 0.72 * wet);
				uniforms.uShine.value = wet;
			});
	}

	return (dt) => {
		const pressed = asked(trades);
		bits.update(dt, eye);
		camera.getWorldPosition(eye);
		camera.getWorldDirection(look);
		const flays = game.flays;
		game.flays = null;
		const at = !job && calm(game) ? faced() : null;
		trades.at = at !== null;
		if (asks) {
			if (pressed.asks || !free(game) || spaces.get(asks.board)!.middle.distanceTo(eye) > LEAVES) asks = trades.talk = null;
			else if (pressed.answers) trades.talk = asks.menu.choose(pressed.answers);
		} else if (at && pressed.asks && free(game)) {
			asks = { board: at, menu: menu(at) };
			trades.talk = asks.menu.talk();
		}
		if (flays !== null && !job) flay(flays);
		if (job && !job.leaving && (pressed.asks || game.life.dead !== null || game.rides || middleOf(job).distanceTo(eye) > (job.board ? LEAVES : PARTS_FROM))) leave();
		works(dt, pressed);
		hand.update(dt);
		if (job?.leaving && !hand.out) {
			const { board, work } = job;
			const e = board ? null : job.e;
			job = null;
			// What else it has on it is there to be taken once its skin is off.
			if (e !== null && (work.finished || work.spoiled) && Struck[e] && game.life.dead === null && !game.menu) opens(e);
		}
		show();
		trades.out = job !== null;
		trades.gauge = gauge();
		trades.says = says();
	};

	function gauge(): typeof trades.gauge {
		if (!job || job.leaving) return null;
		const { work } = job;
		const { done, flaws } = work;
		if (work instanceof Flensing) return { heat: work.pull, band: { low: 0.02, high: PULL }, done, flaws, shades: ['#6a5a48', '#d8b070', '#c0281c'] };
		if (work instanceof Scraping) return { heat: work.press, band: work.band, done, flaws, shades: ['#6a5a48', '#d8b070', '#c0281c'] };
		if (work instanceof Tanning && job.board) {
			const p = pointed(job.board);
			const [w, h] = job.board.size;
			const k = p ? PARTS.across * Math.max(0, Math.min(PARTS.down - 1, Math.floor((0.5 - p.y / h) * PARTS.down))) + Math.max(0, Math.min(PARTS.across - 1, Math.floor((p.x / w + 0.5) * PARTS.across))) : -1;
			return { heat: k < 0 ? 0 : Math.min(1, work.wet[k]), band: DAMP, done, flaws, shades: ['#d8c8a0', '#a87038', '#4a3a30'] };
		}
		return { heat: 0, band: null, done, flaws };
	}

	function says(): [string, string][] {
		if (job) {
			if (job.leaving) return [];
			const { work } = job;
			const what = 'old' in job && job.old ? nameFor(job.old.item_ref) : gloss(job.a.name);
			const does = work instanceof Flensing ? words('leather.flense', { what }) : work instanceof Scraping ? words('leather.scrape', { what }) : work instanceof Tanning ? words('leather.daub', { what }) : words(job.a.ref === 'weave-cloth' ? 'tailor.weave' : 'leather.stitch', { what });
			return [[work instanceof Flensing || work instanceof Scraping ? words('keys.hold', { key: words('keys.mouse') }) : words('keys.click'), does], ['E', words('prompts.smith_leave')]];
		}
		const at = trades.at ? faced() : null;
		return at ? [['E', words(at.at === 'tanning-rack' ? 'leather.use_rack' : at.skill === 'tailoring' ? 'tailor.use_bench' : 'leather.use_bench')]] : [];
	}
}
