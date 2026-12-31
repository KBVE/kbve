import { addComponent } from 'bitecs';
import { Vector3, type ShaderMaterial } from 'three';
import type { Glow } from '../brands';
import { part } from '../figures';
import { GIRTH, type Foe } from '../foe';
import { Body, Carries, Enemy, Side, bodies, seen, those, type Game, type System } from '../game';
import { NAMES } from '../limbs';
import { Haul, poseOf } from '../haul';
import { PROPS, fronts, type Prop } from '../props';
import { PALE, stands } from '../risen';
import { bodyOf, first, lain, lord, rises, rival, roused, theirs } from '../rival';
import { Tile } from '../room';
import { BLOOD, Motes, SHADOW } from '../sorcery';
import { Spears } from '../spears';
import { Rod, heart } from '../staff';
import { casts } from '../shadow';
import { COMES } from '../swing';
import { words } from '../words';
import { batter } from '../wreck';
import { dwells, enlist, home, muster } from './foes';
import { wounds } from './shot';

const STAFF = 'ember-staff';
/** How near someone comes before one wakes, and how long the lid shakes before it is off, in metres and seconds. */
const WAKES = 6;
const SHAKES = 2.2;
/** How often it is knocked at in that time, and how far that has it lean, in radians. */
const KNOCKS = 5;
const LEANS = 0.035;
/** How long one takes to step out of a coffin, in seconds, and how fast, in metres a second. */
const STEPS = 1.1;
const PACE = 0.95;
/** How far off a body or a coffin can be to be raised, in metres, how many come up at once, and how many there may be. */
const REACH = 9;
const EACH = 2;
const MOST = 3;
/** How long each chant is, how long until the first, from one to the next, and after one that was broken off, in seconds. */
const CHANTS = { raise: 1.8, drain: 1.4, burst: 0.75 };
const WAITS = { first: 1.2, next: 8, broken: 4 };
/** How much of its health blows must take to break a chant off. */
const BREAKS = 0.12;
/** How near someone stands to be thrown back, how far that reaches, in metres, how often it is done, in seconds, how fast a player is thrown, what it does to them, and how long it dazes. */
const BURST = { near: 2.2, far: 3.4, next: 8, fast: 7, harm: 8, dazes: 1.3 };
/** How badly hurt it is, as what is left of it, before it drains one of its own, what that gives back, and how long until it does again, in seconds. */
const HURT = 0.55;
const MENDS = 0.35;
const DRAINS = 11;
/** How long what is drained is seen to run across, in seconds, and how high it arcs, in metres. */
const RUNS = 0.8;
const ARCS = 0.6;
const any = () => Math.random() - 0.5;
const UP = new Vector3(0, 1, 0);
/** The light of its staff. */
const GREEN = new Vector3(0.3, 0.95, 0.68);

/** Someone on their way up or out, who does nothing else until they are. */
export interface Entrance {
	readonly done: boolean;
	/** Before and after it is posed. */
	before(foe: Foe): void;
	after(dt: number): void;
}

/** Up off the floor, from how a body lay. */
class Up implements Entrance {
	private readonly haul: Haul;
	constructor(foe: Foe, was: Foe) {
		this.haul = new Haul(foe.figure, poseOf(was.figure));
	}
	get done(): boolean {
		return this.haul.done;
	}
	before(): void {
		this.haul.rest();
	}
	after(dt: number): void {
		this.haul.bend(dt);
	}
}

/** Out of a coffin, along `way`. */
class Out implements Entrance {
	private t = 0;
	constructor(private readonly way: Vector3) {}
	get done(): boolean {
		return this.t >= STEPS;
	}
	before(foe: Foe): void {
		foe.walk(this.way, PACE);
	}
	after(dt: number): void {
		this.t += dt;
	}
}

/** Where the crystal of its staff is, or its hand without one. */
export function tip({ figure, item }: Foe): Vector3 {
	if (item) return heart(STAFF).clone().applyMatrix4(item.mesh.matrixWorld);
	return figure.getObjectByName('hand_r')!.getWorldPosition(new Vector3());
}

/** Which way out into the room a coffin faces. */
const out = (p: Prop) => new Vector3(p.turned ? fronts(p) : 0, 0, p.turned ? 0 : fronts(p));

/** What one is at. */
interface Mind {
	next: number;
	drains: number;
	bursts: number;
	chant: { does: keyof typeof CHANTS; t: number; left: number; at: () => Vector3[] } | null;
}

/** Necromancers: each lies in a coffin until someone comes near, and has the dead about them fight. */
export function rivals(game: Game): System {
	const { chambers, entrances, feet, shards, stage, warren } = game;
	const spears = (game.spears = new Spears(game));
	const motes = new Motes();
	stage.world.add(...spears.meshes, motes.mesh);
	game.later.push(...spears.meshes, motes.mesh);
	const rattles = new Map<string, { p: Prop; t: number }>();
	const settled = new Map<number, Foe>();
	const staffs = new Map<Foe, Rod>();
	const lamps = new Map<Foe, { glow: Glow }>();
	const minds = new Map<Foe, Mind>();
	const thrown = new Vector3();
	const runs: { from: Foe; to: Foe; t: number }[] = [];
	const all = () => [...those(game, 'dungeon'), ...those(game, 'valley')].filter((e) => Side[e] === 'foe');
	const free = (id: string) => !game.haunts!.fell(id) && !game.haunts!.left(id) && !game.host?.known.has(id);

	/** Has the lid off a coffin, and whoever `id` is step out of it. */
	function opens(p: Prop, id: string, kind: Foe['kind']): void {
		const way = out(p);
		const at = new Vector3(p.x, PROPS.coffin.h * 0.6, p.z);
		for (let n = 0; n < PROPS.coffin.blows && warren.standing(p); n++) batter(game, p, at, way.clone().multiplyScalar(2.2));
		const e = dwells(game, { id, kind, at: { x: p.x + way.x * 0.05, z: p.z + way.z * 0.05 }, yaw: Math.atan2(way.x, way.z), gone: 0 });
		entrances.set(Enemy[e], new Out(way));
		for (let i = 0; i < 40; i++) motes.add(new Vector3(p.x + any() * 0.6, Math.random() * 1.9, p.z + any() * 0.6), way.clone().multiplyScalar(0.5 + Math.random()).add(new Vector3(any(), any(), any())), 0.6 + Math.random() * 0.6, 0.012 + Math.random() * 0.016, SHADOW[1 + (i % 2)]);
	}

	/** Shakes the coffins of those who are waking, and lets them out. */
	function wakes(dt: number, there: ReadonlySet<string>): void {
		const awake = game.awake && game.life.dead === null && !game.realm.in;
		if (awake && !game.outside)
			for (const { bx, bz } of warren.near(feet, WAKES)) {
				const { props, tomb } = warren.block(bx, bz);
				const p = tomb && props.find(({ id }) => id === tomb);
				const id = lord(bx, bz);
				if (!p || rattles.has(id) || there.has(id) || !free(id) || Math.hypot(p.x - feet.x, p.z - feet.z) > WAKES) continue;
				const before = new Vector3(p.x, 1.4, p.z).addScaledVector(out(p), PROPS.coffin.w);
				if (seen(game, before)) rattles.set(id, { p, t: 0 });
			}
		for (const [id, r] of rattles) {
			const { p } = r;
			const was = r.t;
			r.t += dt / SHAKES;
			if (there.has(id) || !free(id)) {
				rattles.delete(id);
				continue;
			}
			const [mesh] = chambers.drawn(p);
			const knock = (r.t * KNOCKS) % 1;
			if (mesh) mesh.rotation.z = LEANS * r.t * Math.sin(knock * 26) * Math.exp(-knock * 5);
			if (Math.floor(was * KNOCKS) !== Math.floor(r.t * KNOCKS)) shards.burst(new Vector3(p.x, 0.6 + Math.random(), p.z).addScaledVector(out(p), PROPS.coffin.w / 2), out(p), 5, Tile.wood, 0.7);
			if (r.t < 1 && warren.standing(p)) continue;
			if (mesh) mesh.rotation.z = 0;
			rattles.delete(id);
			opens(p, id, 'bandit');
			game.pack.news.push(words('news.rival'));
		}
	}

	/** Gives one who has just come what is theirs: a necromancer their staff, and one who was raised the look of the dead and the way they lay. */
	function settles(e: number, there: number[]): void {
		const [foe, id] = [Enemy[e], home(e)];
		const { value } = (part(foe.figure, 'body').material as ShaderMaterial).uniforms.uTint;
		if (rival(id)) {
			value.setRGB(...PALE);
			if (foe.fallen || !foe.armed) return;
			const rod = new Rod(STAFF, game.arrows.mesh.material as ShaderMaterial);
			casts(rod.wood);
			foe.hold({ mesh: rod.group, pole: true }, game.bearing.held);
			staffs.set(foe, rod);
			return;
		}
		if (!theirs(id)) return;
		value.setRGB(...PALE);
		const was = bodyOf(id);
		const b = was === null ? undefined : there.find((o) => home(o) === was && Enemy[o].fallen);
		if (b === undefined) return;
		entrances.set(foe, new Up(foe, Enemy[b]));
		foe.blood.become(Enemy[b].blood);
		Body[e].lose(Body[b].shed);
		if (Carries[b]) {
			addComponent(game.ecs, e, Carries);
			Carries[e] = Carries[b];
		}
		game.claims.push(b);
	}

	const clear = (from: Vector3, to: Vector3) => !game.ground.struck(from.clone().setY(from.y + 1.4), to.clone().setY(to.y + 0.35));
	const near = (foe: Foe) => (at: { x: number; z: number }) => Math.hypot(at.x - foe.at.x, at.z - foe.at.z);
	/** The bodies about one that will get up again. */
	const lying = (foe: Foe) => bodies(game).filter((e) => Side[e] === 'foe' && Enemy[e].fallen && rises(home(e)) && stands(Enemy[e].gone) && near(foe)(Enemy[e].middle) < REACH && clear(foe.at, Enemy[e].middle)).sort((a, b) => near(foe)(Enemy[a].middle) - near(foe)(Enemy[b].middle));
	const standing = (foe: Foe) => bodies(game).filter((e) => theirs(home(e)) && !Enemy[e].fallen && near(foe)(Enemy[e].at) < REACH * 1.5);
	const coffins = (foe: Foe) => warren.props(foe.at, REACH).filter((p) => p.kind === 'coffin' && near(foe)(p) < REACH && free(lain(p.id)) && clear(foe.at, new Vector3(p.x, 1, p.z).addScaledVector(out(p), PROPS.coffin.w))).sort((a, b) => near(foe)(a) - near(foe)(b));

	function raises(foe: Foe): void {
		const room = Math.min(EACH, MOST - standing(foe).length);
		const all = lying(foe).slice(0, room);
		for (const b of all) {
			const was = Enemy[b];
			const { middle } = was;
			const made = muster(game, { id: roused(home(b)), kind: was.kind, at: { x: middle.x, z: middle.z }, yaw: Math.atan2(feet.x - middle.x, feet.z - middle.z), gone: was.gone }, 'foe', Carries[b] ? [Carries[b]] : undefined);
			made.foe.at.y = was.level.ground(made.foe.at, 0.2, middle.y + 0.3);
			enlist(game, made);
		}
		if (!all.length) for (const p of coffins(foe).slice(0, room)) opens(p, lain(p.id), 'skeleton');
	}

	function drains(foe: Foe): void {
		const [e] = standing(foe).filter((e) => !entrances.has(Enemy[e]));
		if (e === undefined) return;
		const from = Enemy[e];
		const chest = from.limbs.find((l) => l.name === 'chest');
		if (!chest) return;
		runs.push({ from, to: foe, t: 0 });
		from.cut(chest, 99, new Vector3(any(), 0, any()).normalize(), true, true);
		foe.heal(MENDS);
		foe.told?.(NAMES[0], -MENDS, foe.gone, new Vector3(), 0);
	}

	const sides = () => those(game, 'dungeon').filter((e) => Side[e] === 'ally' && !Enemy[e].fallen);
	const exposed = () => game.awake && !game.outside && game.life.dead === null && !game.life.slips;
	/** Whether anyone who fights it is so near. */
	const about = (foe: Foe, far: number) => (exposed() && near(foe)(feet) < far) || sides().some((e) => near(foe)(Enemy[e].at) < far) || game.minions.some(({ at }) => near(foe)(at) < far);

	/** Throws back whoever crowds one. */
	function bursts(foe: Foe): void {
		const from = (at: { x: number; z: number }) => new Vector3(at.x - foe.at.x, 0, at.z - foe.at.z).normalize();
		for (const e of sides()) {
			const ally = Enemy[e];
			if (near(foe)(ally.at) > BURST.far) continue;
			ally.hit(from(ally.at), 3, ally.middle, null);
			ally.reel(BURST.dazes);
			game.fray?.turn(e, BURST.dazes);
		}
		for (const minion of [...game.minions]) if (near(foe)(minion.at) < BURST.far) minion.hurt(BURST.harm, from(minion.at));
		if (exposed() && near(foe)(feet) < BURST.far) {
			const met = wounds(game, from(feet), BURST.harm, 0);
			thrown.copy(from(feet)).multiplyScalar(met ? BURST.fast / 2 : BURST.fast);
		}
		for (let i = 0; i < 130; i++) {
			const a = (i / 130) * Math.PI * 2;
			const way = new Vector3(Math.cos(a), 0, Math.sin(a));
			motes.add(foe.at.clone().addScaledVector(way, 0.4).setY(foe.at.y + 0.15 + Math.random() * 0.9), way.multiplyScalar(6 + Math.random() * 3), 0.35 + Math.random() * 0.25, 0.016 + Math.random() * 0.018, SHADOW[i % 3 ? 1 : 0]);
		}
	}

	/** Has one chant, if this page moves them. A blow breaks it off. */
	function thinks(dt: number, e: number): void {
		const foe = Enemy[e];
		const mind = minds.get(foe) ?? { next: WAITS.first, drains: 0, bursts: 0, chant: null };
		minds.set(foe, mind);
		const { fray } = game;
		if (entrances.has(foe) || (fray?.mind(e)?.on ?? null) === null) return void (mind.chant = null);
		mind.next -= dt;
		mind.drains -= dt;
		mind.bursts -= dt;
		const { chant } = mind;
		if (chant && ((chant.does !== 'burst' && chant.left - foe.left > BREAKS) || foe.stopped > 0 || !foe.armed)) {
			[mind.chant, mind.next] = [null, WAITS.broken];
			for (let i = 0; i < 24; i++) motes.add(tip(foe), new Vector3(any(), any(), any()).multiplyScalar(3), 0.4, 0.014, SHADOW[1], 5);
			return;
		}
		if (chant) {
			chant.t += dt / CHANTS[chant.does];
			fray?.turn(e, 0.15);
			foe.face(new Vector3(feet.x, feet.y, feet.z));
			foe.shoot(Math.min(COMES, chant.t));
			for (const at of dt ? chant.at() : []) {
				if (Math.random() > dt * 60) continue;
				const a = Math.random() * Math.PI * 2;
				motes.add(new Vector3(at.x + Math.cos(a) * 0.6, at.y, at.z + Math.sin(a) * 0.6), new Vector3(-Math.cos(a) * 0.5, 0.6 + Math.random(), -Math.sin(a) * 0.5), 0.7, 0.014 + Math.random() * 0.014, SHADOW[Math.random() < 0.3 ? 0 : 1]);
			}
			if (chant.t < 1) return;
			mind.chant = null;
			if (chant.does === 'burst') {
				if (exposed() && near(foe)(feet) < REACH && clear(foe.at, new Vector3(feet.x, feet.y + 1, feet.z))) fray?.seeks(e);
				return bursts(foe);
			}
			mind.next = WAITS.next;
			if (chant.does === 'raise') return raises(foe);
			mind.drains = DRAINS;
			return drains(foe);
		}
		if (mind.bursts <= 0 && foe.armed && about(foe, BURST.near)) {
			mind.bursts = BURST.next;
			mind.chant = { does: 'burst', t: 0, left: foe.left, at: () => [foe.at] };
			return;
		}
		if (mind.next > 0 || !foe.armed || fray?.mind(e)?.state === undefined) return;
		const own = standing(foe).filter((o) => !entrances.has(Enemy[o]));
		if (foe.left < HURT && mind.drains <= 0 && own.length) {
			const victim = Enemy[own[0]];
			mind.chant = { does: 'drain', t: 0, left: foe.left, at: () => [victim.middle] };
			return;
		}
		if (standing(foe).length >= MOST) return;
		const bodies = lying(foe).slice(0, EACH).map((b) => Enemy[b]);
		const lids = bodies.length ? [] : coffins(foe).slice(0, EACH);
		if (bodies.length || lids.length) mind.chant = { does: 'raise', t: 0, left: foe.left, at: () => [...bodies.map((b) => b.middle), ...lids.map((p) => new Vector3(p.x, 0.4, p.z).addScaledVector(out(p), 0.4))] };
	}

	/** What is drained runs over in an arc, from red to the green of the dead. */
	function flows(dt: number): void {
		for (const r of [...runs]) {
			if ((r.t += dt / RUNS) >= 1 || r.to.fallen) {
				runs.splice(runs.indexOf(r), 1);
				continue;
			}
			const [from, to] = [r.from.middle, r.to.middle];
			for (let i = 0; i < dt * 150; i++) {
				const k = Math.min(1, r.t * (0.5 + Math.random() * 0.6));
				const at = from.clone().lerp(to, k).addScaledVector(UP, Math.sin(k * Math.PI) * ARCS);
				motes.add(at.add(new Vector3(any(), any(), any()).multiplyScalar(0.18)), to.clone().sub(from).multiplyScalar(0.6), 0.4, 0.016 + Math.random() * 0.014, k < 0.5 ? BLOOD[1] : SHADOW[1]);
			}
		}
	}

	return (dt) => {
		const { renderer, canvas } = stage;
		const high = renderer.getRenderTarget()?.height ?? canvas.height;
		wakes(dt, new Set(all().map(home)));
		for (const [e, foe] of settled) if (Enemy[e] !== foe) settled.delete(e);
		for (const e of all()) if (!game.host?.follows(e) && !game.outside && rival(home(e)) && !Enemy[e].fallen && settled.has(e)) thinks(dt, e);
		// Those raised just now come after the rest, and are seen as they lay from the first.
		const now = all();
		for (const e of now)
			if (settled.get(e) !== Enemy[e]) {
				settled.set(e, Enemy[e]);
				settles(e, now);
			}
		const live = new Set(now.map((e) => Enemy[e]));
		for (const [foe, enters] of entrances) {
			if (live.has(foe) && !foe.fallen && !enters.done) continue;
			enters.before(foe);
			entrances.delete(foe);
			// It knows who woke it.
			if (live.has(foe) && !foe.fallen) foe.hits++;
		}
		for (const foe of minds.keys()) if (!live.has(foe)) minds.delete(foe);
		for (const [foe, rod] of staffs) {
			if (!live.has(foe)) {
				rod.dispose();
				staffs.delete(foe);
				lamps.delete(foe);
				continue;
			}
			const draws = foe.fallen ? 0 : (foe.draws ?? 0);
			const { glow } = lamps.get(foe) ?? lamps.set(foe, { glow: { at: new Vector3(), lit: 0, tint: GREEN } }).get(foe)!;
			glow.at.copy(tip(foe));
			glow.lit = foe.fallen || !foe.item ? 0 : 0.35 + 0.45 * Math.min(1, draws / COMES);
			if (glow.lit) game.fires.push(glow);
			rod.update(dt, foe.fallen ? null : 'raise-dead', foe.fallen ? 0 : 0.35 + 0.65 * Math.min(1, draws / COMES));
			if (draws > 0 && draws < COMES && dt && Math.random() < dt * 50) motes.add(tip(foe).add(new Vector3(any(), any(), any()).multiplyScalar(0.35)), new Vector3(0, 0.3, 0), 0.4, 0.01 + Math.random() * 0.01, SHADOW[1]);
		}
		if (dt && thrown.lengthSq() > 0.01) {
			feet.x += thrown.x * dt;
			feet.z += thrown.z * dt;
			game.ground.collide(feet, GIRTH, feet.y);
			thrown.multiplyScalar(game.outside || game.life.dead !== null ? 0 : Math.exp(-dt * 4));
		}
		flows(dt);
		spears.update(dt, high, [...staffs.keys()].filter((foe) => !foe.fallen && !minds.get(foe)?.chant));
		motes.update(dt, high);
	};
}
