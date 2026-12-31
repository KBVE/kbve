import { Color, Mesh, Vector3, type Object3D } from 'three';
import { query } from 'bitecs';
import { LOOT, claim } from '../claims';
import { asked, calm, free, learns, pays, teaches, trade } from '../craft';
import { FOLK, nameOf } from '../folk';
import { Enemy, Folk, seen, type Game, type System } from '../game';
import { inks } from '../gear';
import { HELD, HOLE, KEY, LOCKS, Picking, faces, lockOf, padlock, picks, within, work, type Lock, type Pick } from '../lock';
import { out, type Drops } from '../loot';
import { nameFor, type Ref } from '../pack';
import { Reaching, mark, pocket } from '../pocket';
import { PROPS, type Prop } from '../props';
import { surface } from '../psx';
import { professiondb } from '../rows';
import type { Action } from '../skill';
import { prop } from '../sources';
import { gloss, words, type Word } from '../words';
import { Handwork } from './handwork';

/** How near a lock has to be, and how far off it is left, in metres, and how near the middle of the view, as a cosine. */
const NEAR = 1.75;
const LEAVES = 2.4;
const FACED = 0.9;
/** How high on a chest its padlock hangs, and how far out from its middle, in metres. */
const HANGS = { y: 0.27, out: PROPS.chest.w / 2 + 0.045 };
/** How many padlocks are drawn at once, and how far off, in metres. */
const MOST = 6;
const FAR = 14;
/** How much of a turn of the pick each radian the view would have turned is. */
const TURNS = 0.9;
/** How quickly the view comes to rest on the work, per second. */
const RESTS = 7;

/** How a level too low for an action is said beside it. */
const barred = (a: Action): string => words('talk.craft.low', { what: gloss(a.name), skill: gloss(professiondb.thievery.name), level: a.required_level });

const key = (game: Game, p: Prop) => `${game.warren.seed}:${p.id}`;
/** Whether what it held is out, by the player's own hand or, as the zone told, by another's. */
export const emptied = (game: Game, p: Prop): boolean => game.thefts.opened.has(`${game.warren.seed}:${p.id}`) || game.warren.worked.has(p.id);
const shut = (game: Game, p: Prop): Lock | null => (game.warren.standing(p) && !emptied(game, p) ? lockOf(p) : null);

/** The locked chests of the dungeon: their padlocks, and a pick at work in one. */
export function locks(game: Game): System {
	const { feet, me, pack, skills, stage, thefts, warren } = game;
	const { camera } = stage;
	const trades = trade();
	game.trades.push(trades);
	game.keeps.push((save) => {
		save.thefts = { opened: [...thefts.opened], emptied: [...thefts.emptied], wary: [...thefts.wary], worn: { ...thefts.worn } };
	});
	const metal = surface({ map: inks(), glow: 0.3, shine: 0.7 });
	const shapes = Object.fromEntries(LOCKS.map((l) => [l, [padlock(l, false), padlock(l, true)]])) as Record<Lock, [Mesh['geometry'], Mesh['geometry']]>;
	const hung = Array.from({ length: MOST }, () => {
		const mesh = new Mesh(shapes.simple[0], metal);
		mesh.visible = false;
		stage.world.add(mesh);
		game.later.push(mesh);
		return mesh;
	});
	const hand = new Handwork<Pick['ref']>(game, HELD);
	let job: { p: Prop; lock: Lock; pick: Pick; work: Picking; hole: Vector3; yaw: number; pitch: number; leaving: boolean } | null = null;
	let asks: { p: Prop; lock: Lock; by: Ref[] } | null = null;
	let shakes = 0;
	const [eye, look] = [new Vector3(), new Vector3()];

	const place = (p: Prop, to: Object3D | null = null): Vector3 => {
		const f = faces(p);
		const at = new Vector3(p.x + f.x * HANGS.out, (p.y ?? 0) + HANGS.y, p.z + f.z * HANGS.out);
		if (to) {
			to.position.copy(at);
			to.rotation.set(0, Math.atan2(f.x, f.z), 0);
		}
		return at;
	};

	const faced = (): { p: Prop; lock: Lock } | null => {
		for (const p of warren.props(feet, NEAR + 0.6)) {
			const lock = shut(game, p);
			if (!lock) continue;
			const at = place(p);
			const to = at.clone().sub(eye);
			if (Math.hypot(at.x - feet.x, at.z - feet.z) < NEAR && to.normalize().dot(look) > FACED && seen(game, at.addScaledVector(look, -0.12))) return { p, lock };
		}
		return null;
	};

	/** What the player has that opens a lock, the plainest pick first and the key last. */
	const has = (lock: Lock): Ref[] => [...picks(lock).map((p) => p.ref as Ref), ...(lock === 'masterwork' ? [] : [KEY as Ref])].filter((ref) => pack.count(ref) > 0);

	function begin(p: Prop, lock: Lock, by: Ref): void {
		asks = trades.talk = null;
		if (by === KEY) {
			pack.take(KEY);
			pack.news.push(words('lock.key'));
			return opens(p, () => void (pack.add(KEY) && pack.thrown.push({ ref: KEY, count: 1 })));
		}
		const pick = picks(lock).find((k) => k.ref === by)!;
		const hole = place(p).add(new Vector3(faces(p).x * HOLE.z, HOLE.y, faces(p).z * HOLE.z));
		job = { p, lock, pick, work: new Picking(lock, work(lock), skills.level('thievery'), pick), hole, yaw: me.yaw, pitch: me.pitch, leaving: false };
		hand.begin(pick.ref, hole);
	}

	function ask(p: Prop, lock: Lock): void {
		const a = work(lock);
		if (skills.level('thievery') < a.required_level && !(lock !== 'masterwork' && pack.count(KEY))) return void pack.news.push(barred(a));
		const by = has(lock).filter((ref) => ref === KEY || skills.level('thievery') >= a.required_level);
		if (!by.length) return void pack.news.push(words('lock.no_pick', { item: nameFor(picks(lock)[0].ref) }));
		if (by.length === 1 && by[0] !== KEY) return begin(p, lock, by[0]);
		asks = { p, lock, by };
		trades.talk = { name: gloss(a.name), line: words('lock.with'), choices: [...by.map((ref, k): [string, string] => [String(k + 1), words('prompts.smith_part', { count: pack.count(ref), item: nameFor(ref) })]), ['E', words('talk.leave')]] };
	}

	/** Lets out all that is in a chest, which stands open after, or has `fails` see to it that it was not the player's. */
	function opens(p: Prop, fails?: () => void): void {
		const { drops } = game;
		claim(game, LOOT + p.id, (made) => (made ? lets(p, drops) : fails?.()), 'online.first');
	}

	function lets(p: Prop, drops: Drops): void {
		thefts.opened.add(key(game, p));
		const f = faces(p);
		drops.stir();
		const { items } = drops;
		const lay = new Set(items);
		drops.spill({ x: p.x + f.x * 0.4, z: p.z + f.z * 0.4 }, (p.y ?? 0) + PROPS.chest.h + 0.1, out(prop(game.seed, p.id), within(p)), { x: f.x * 0.9, z: f.z * 0.9 });
		// It is the player's to take, unlike what they threw down.
		for (const one of items) if (!lay.has(one)) one.left = false;
	}

	function leave(): void {
		if (!job || job.leaving) return;
		job.leaving = true;
		hand.leave();
	}

	function picksAt(dt: number, holds: boolean): void {
		if (!job || job.leaving) return;
		// The mouse turns the pick, and the view stays where the lock is.
		const turn = job.yaw - me.yaw;
		const to = job.hole;
		const k = 1 - Math.exp(-dt * RESTS);
		const yaw = Math.atan2(eye.x - to.x, eye.z - to.z);
		job.yaw += Math.atan2(Math.sin(yaw - job.yaw), Math.cos(yaw - job.yaw)) * k;
		job.pitch += (Math.atan2(to.y - eye.y, Math.hypot(to.x - eye.x, to.z - eye.z)) - job.pitch) * k;
		[me.yaw, me.pitch] = [job.yaw, job.pitch];
		if (!hand.ready) return;
		const { work: w, pick, lock, p } = job;
		const felt = w.step(dt, turn * TURNS, holds);
		shakes = w.near;
		hand.turn = (w.at - 0.5) * 2.4;
		hand.to = to.clone().add(new Vector3(Math.random() - 0.5, Math.random() - 0.5, Math.random() - 0.5).multiplyScalar(0.012 * w.near ** 2));
		if (felt === 'set') game.jolt.x += 0.004;
		if (felt === 'drops') pack.news.push(words('lock.drops'));
		if (felt === 'strains') {
			game.jolt.x += 0.01;
			const worn = (thefts.worn[pick.ref] ?? 0) + 1;
			thefts.worn[pick.ref] = worn % pick.bears;
			if (worn < pick.bears) return void pack.news.push(words('lock.strains'));
			pack.take(pick.ref);
			pack.news.push(words('lock.snaps', { item: nameFor(pick.ref) }));
			return leave();
		}
		if (felt !== 'open') return;
		opens(p);
		if (w.spotless) pack.news.push(words('lock.clean'));
		const a = work(lock);
		learns(game, 'thievery', teaches(a, skills.level('thievery'), w.spotless));
		leave();
	}

	function hang(): void {
		let n = 0;
		for (const p of warren.props(feet, FAR)) {
			if (n >= MOST) break;
			const lock = warren.standing(p) ? lockOf(p) : null;
			if (!lock) continue;
			const mesh = hung[n++];
			mesh.visible = true;
			mesh.geometry = shapes[lock][emptied(game, p) ? 1 : 0];
			place(p, mesh);
			if (job && !job.leaving && job.p.id === p.id) mesh.rotation.z = (Math.random() - 0.5) * 0.08 * shakes + (job.work.set / job.work.pins.length) * 0.16;
		}
		for (; n < MOST; n++) hung[n].visible = false;
	}

	return (dt) => {
		const pressed = asked(trades);
		const ends = job !== null && pressed.asks;
		camera.getWorldPosition(eye);
		camera.getWorldDirection(look);
		const at = !job && !asks && calm(game) ? faced() : null;
		trades.at = at !== null;
		if (asks) {
			if (pressed.asks || !free(game) || !shut(game, asks.p) || place(asks.p).distanceTo(eye) > LEAVES) asks = trades.talk = null;
			else if (pressed.answers && asks.by[pressed.answers - 1]) begin(asks.p, asks.lock, asks.by[pressed.answers - 1]);
		} else if (at && pressed.asks && free(game)) ask(at.p, at.lock);
		if (job && !job.leaving && (ends || game.life.dead !== null || game.outside || !warren.standing(job.p) || Math.hypot(job.hole.x - feet.x, job.hole.z - feet.z) > LEAVES)) leave();
		picksAt(dt, pressed.holds);
		hand.update(dt);
		if (job?.leaving && !hand.out) job = null;
		hang();
		trades.out = job !== null;
		const w = job && !job.leaving ? job.work : null;
		trades.gauge = w && { heat: w.load, band: w.band, done: w.done, flaws: w.flaws, shades: ['#5a5650', glint(w.near), '#c0281c'] };
		trades.says = says(at);
	};

	function says(at: { p: Prop; lock: Lock } | null): [string, string][] {
		if (job) return job.leaving ? [] : [[words('keys.hold', { key: words('keys.mouse') }), words('lock.feel')], ['E', words('prompts.smith_leave')]];
		if (!at) return [];
		const a = work(at.lock);
		return [['E', skills.level('thievery') < a.required_level ? barred(a) : gloss(a.name)]];
	}
}

const [DULL, BRIGHT] = [new Color('#7a6a48'), new Color('#ffe890')];
const glint = (near: number): string => `#${DULL.clone().lerp(BRIGHT, near ** 1.5).getHexString()}`;

/** How near someone has to be to be robbed, and how far off a hand is taken back, in metres; how far round behind them, as a cosine; and how fast whoever is heard goes, in metres a second. */
const REACH = 1.55;
const PARTS = 2.2;
const BEHIND = -0.35;
const HEARD = 2.6;
/** How far off and how near the middle of their view anyone else sees a theft, in metres and as a cosine. */
const WITNESS = { far: 7, ahead: 0.6 };
/** How long until there is anything in a pocket again, and how long whoever was robbed will have nothing to do with the thief, in hours. */
const FILLS = 20;
const SULKS = 10;
const ANGRY = ['pocket.angry_1', 'pocket.angry_2', 'pocket.angry_3'] as const satisfies readonly Word[];

/** The pockets of those who live in the valley, from behind them. */
export function pockets(game: Game): System {
	const { feet, pack, skills, stage, thefts } = game;
	const { camera } = stage;
	const trades = trade();
	game.trades.push(trades);
	const hand = new Handwork<'fingers'>(game, { fingers: { shape: HELD['crude-lockpick'].shape.clone().scale(0, 0, 0), tip: 0.09, curl: 0.35 } });
	let job: { e: number; a: Action; work: Reaching; yaw: number; leaving: boolean } | null = null;
	const was = { x: feet.x, z: feet.z, pace: 0 };
	const [eye, look] = [new Vector3(), new Vector3()];

	/** How far before someone the player is, from 1 before them to -1 behind. */
	const before = (e: number): number => {
		const { at, figure } = Enemy[e];
		const [dx, dz] = [feet.x - at.x, feet.z - at.z];
		return (dx * Math.sin(figure.rotation.y) + dz * Math.cos(figure.rotation.y)) / Math.max(0.01, Math.hypot(dx, dz));
	};
	const away = (e: number) => Math.hypot(feet.x - Enemy[e].at.x, feet.z - Enemy[e].at.z);
	const stands = (e: number) => !!Enemy[e] && !Enemy[e].fallen && !Folk[e].fear && !Folk[e].hurt && !game.astride.has(e) && (Folk[e].walk !== null || Folk[e].to.pose !== 'lie');
	const all = () => Array.from(query(game.ecs, [Folk]));
	const belt = (e: number): Vector3 => {
		const { at, figure } = Enemy[e];
		const side = new Vector3(Math.cos(figure.rotation.y), 0, -Math.sin(figure.rotation.y));
		const to = new Vector3(feet.x - at.x, 0, feet.z - at.z).normalize();
		return new Vector3(at.x, at.y + 0.98, at.z).addScaledVector(side, 0.13 * Math.sign(side.dot(new Vector3().crossVectors(look, new Vector3(0, 1, 0))) || 1)).addScaledVector(to, 0.13);
	};

	const faced = (): number | null => {
		if (!game.outside || !game.fray?.calm) return null;
		return all().find((e) => {
			if (!stands(e) || away(e) > REACH || before(e) > BEHIND || (thefts.emptied.get(Folk[e].who.id) ?? -Infinity) > game.hours) return false;
			const to = new Vector3(Enemy[e].at.x - eye.x, 0, Enemy[e].at.z - eye.z).normalize();
			return to.dot(new Vector3(look.x, 0, look.z).normalize()) > 0.8 && seen(game, new Vector3(Enemy[e].at.x, Enemy[e].at.y + 1.45, Enemy[e].at.z));
		}) ?? null;
	};

	/** Whoever else has the player in view. */
	const witness = (e: number): number | null =>
		all().find((o) => {
			if (o === e || !stands(o) || away(o) > WITNESS.far || before(o) < WITNESS.ahead) return false;
			const from = Enemy[o].middle.setY(Enemy[o].at.y + 1.6);
			return !game.ground.struck(from, eye);
		}) ?? null;

	function leave(): void {
		if (!job || job.leaving) return;
		job.leaving = true;
		hand.leave();
	}

	function caught(by: number): void {
		const { e } = job!;
		for (const one of [e, by]) thefts.wary.set(Folk[one].who.id, game.hours + SULKS);
		pack.news.push(words(by === e ? 'pocket.felt' : 'pocket.watched', { name: nameOf(Folk[by].who) }));
		game.desk.caught = away(by) < PARTS ? by : e;
		game.jolt.x += 0.01;
		leave();
	}

	function reaches(dt: number, holds: boolean): void {
		if (!job || job.leaving) return;
		const { e, work: w, a } = job;
		const foe = Enemy[e];
		if (!stands(e) || away(e) > PARTS) return leave();
		hand.over = belt(e);
		if (!hand.ready) return;
		if (!Folk[e].walk && Folk[e].to.pose === 'stand') {
			// They half turn as they stir, and look over their shoulder after.
			const round = job.yaw + (w.does === 'looks' ? 1.9 : w.does === 'stirs' ? 0.3 : 0);
			foe.face(new Vector3(foe.at.x + Math.sin(round) * 3, foe.at.y, foe.at.z + Math.cos(round) * 3));
		}
		w.step(dt, holds);
		hand.to = belt(e).addScaledVector(look, -0.16 * (1 - w.in));
		if (w.seen || was.pace > HEARD) return caught(e);
		if (holds) {
			const by = witness(e);
			if (by !== null) return caught(by);
		}
		if (!w.finished) return;
		thefts.emptied.set(Folk[e].who.id, game.hours + FILLS);
		if (w.spotless) pack.news.push(words('pocket.clean'));
		pays(game, 'thievery', a, w.spotless);
		leave();
	}

	return (dt) => {
		const pressed = asked(trades);
		const ends = job !== null && pressed.asks;
		camera.getWorldPosition(eye);
		camera.getWorldDirection(look);
		if (dt) was.pace += (Math.hypot(feet.x - was.x, feet.z - was.z) / dt - was.pace) * Math.min(1, dt * 8);
		[was.x, was.z] = [feet.x, feet.z];
		const e = !job && calm(game) ? faced() : null;
		trades.at = e !== null;
		const a = e === null ? null : mark(Folk[e].who);
		const low = !!a && skills.level('thievery') < a.required_level;
		if (e !== null && a && pressed.asks && free(game)) {
			if (low) pack.news.push(barred(a));
			else {
				job = { e, a: pocket(a), work: new Reaching(a, skills.level('thievery')), yaw: Enemy[e].figure.rotation.y, leaving: false };
				hand.begin('fingers', belt(e));
			}
		}
		if (job && !job.leaving && (ends || game.life.dead !== null || game.rides || !game.outside)) leave();
		reaches(dt, pressed.holds);
		hand.update(dt);
		if (job?.leaving && !hand.out) {
			// Back to what they were looking at.
			const foe = Enemy[job.e];
			if (foe && !job.work.seen && stands(job.e) && !Folk[job.e].walk && Folk[job.e].to.pose === 'stand') foe.face(new Vector3(foe.at.x + Math.sin(job.yaw) * 3, foe.at.y, foe.at.z + Math.cos(job.yaw) * 3));
			job = null;
		}
		trades.out = job !== null;
		const w = job && !job.leaving ? job.work : null;
		trades.gauge = w && { heat: w.wary, band: { low: 0, high: 0.5 }, done: w.in, flaws: w.flaws, shades: ['#5a5650', '#7a8a58', w.does === 'looks' ? '#e03020' : '#f0a030'] };
		trades.says = job
			? job.leaving ? [] : [[words('keys.hold', { key: words('keys.mouse') }), words('pocket.slip')], ['E', words('prompts.smith_leave')]]
			: a ? [['E', low ? barred(a) : gloss(a.name)]] : [];
	};
}

/** What someone says to a thief they have caught. */
export const scolds = (who: (typeof FOLK)[number]): string => words(ANGRY[FOLK.indexOf(who) % ANGRY.length]);
