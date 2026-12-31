import { addComponent, addEntity, query, removeComponent } from 'bitecs';
import { Frustum, Matrix4, Sphere, Vector3, type Material, type Scene } from 'three';
import { shown } from '../belongings';
import { ABOUT } from '../day';
import type { Spot } from '../dungeon';
import { FOLK, INN, LANE, RIDES, Walk, apart, door, flees, hitch, later, nameOf, onward, post, refuge, says, seekOutdoors, seekRoute, struckDown, task, type Post } from '../folk';
import { GIRTH, type Foe } from '../foe';
import { Body, Bulk, Enemy, Folk, In, Rider, Struck, foes, seen, targets, type Game, type System } from '../game';
import { NOTICE } from '../fray';
import { show } from '../resting';
import { npcdb } from '../rows';
import { HAMLET, floor, footing, ground, indoors } from '../valley';
import { Wolf } from '../wolf';
import { words } from '../words';
import { arm, muster } from './foes';
import { scolds } from './thieving';
import { toggle } from '../menu';
import { turns } from '../search';
import { HORSE, shopOf, stock, type Keeper } from '../shop';
import { renew } from '../horse';
import { wanting } from '../saddle';

/** How near someone has a body, and how far off they lose it again, in metres. */
const COMES = 75;
const GOES = 90;
/** Beyond how far off a body moves only every third frame, in metres. */
const NEAR = 30;
const EVERY = 3;
/** How long someone's shadow gets with the sun at its lowest, in metres. */
const LONGEST = 16;
/** How near one must be to be spoken to, how far off they have been left, in metres, and how near the middle of the view they must be, as a cosine. */
const SPEAKS = 2.3;
const PARTS = 3.4;
const FACED = 0.9;
/** How long sitting down and getting up take, in seconds, and how high hips are on their feet, in metres. */
const SITS = 0.7;
const HIPS = 0.95;
/** How long the innkeeper's hand takes to a candle, in seconds. */
const REACHES = 0.4;
/** Further than this in hours between two frames, nobody saw the time go by, and all are where they would be. */
const SKIPS = 0.25;
/** How near their horse one has to be to be put in its saddle, in metres. */
const MOUNTS = 3.5;
/** How wide what is looked for in the view is about a body, in metres. */
const SIZE = 1.5;

/** Nothing holds up one who sits, lies or is let through. */
const loose = (y: () => number): Foe['level'] => ({ collide: () => {}, ground: y, struck: () => null });

/** How near danger has to come, in metres, how much further off it still counts, how long after it is gone they stay on their guard, in seconds, and how fast they run from it. */
const ALARM = 18;
const LASTS = 1.4;
const CALMS = 10;
/** How long they keep to the way they first ran, in seconds. */
const KEEPS = 0.8;
const RUNS = 3.9;
/** How badly hurt one who fights gives it up, and how long until they are whole again if nobody strikes them down, in seconds. */
const YIELDS = 0.6;
const HEALS = 240;
/** How long one who was struck down lies where they fell at least, before they are brought home unseen, in seconds. */
const LIES = 15;
/** How long one who fell here waits for the zone to say so before they are up again, in seconds. */
const TRUSTS = 3;
/** From how near a wolf bites, in metres, and how hard it throws them. */
const JAWS = 3;
const SHAKES = 1.4;
/** The least anyone on their feet shows they have left. */
const FAINT = 0.05;

const folk = (game: Game): number[] => Array.from(query(game.ecs, [Folk]));

const within = ({ x, z }: { x: number; z: number }) => HAMLET.some((_, i) => indoors(i, x, z));
/** Those of the village a foe could get at, by number. */
export const exposed = (game: Game): number[] => folk(game).filter((e) => Enemy[e] && !Enemy[e].fallen && Folk[e].house === undefined && !Bulk[e].under && !game.astride.has(e) && !within(Enemy[e].at));
/** Where all that they fear is. */
export const threats = (game: Game): Vector3[] => [...foes(game).map((e) => Enemy[e]), ...targets(game).map((e) => Struck[e]).filter((s) => s instanceof Wolf)].filter((s) => !s.fallen).map((s) => s.at);
export const defends = (e: number): boolean => !!Folk[e].fear?.fights;

/** Whoever of the village the player looks at and could speak to. */
export function met(game: Game): number | null {
	if (!game.outside || !game.fray?.calm || game.carries || game.hands.gathers || game.rides) return null;
	const { camera } = game.stage;
	const look = camera.getWorldDirection(new Vector3()).setY(0).normalize();
	const at = new Vector3();
	return folk(game).find((e) => {
		const foe = Enemy[e];
		if (!foe || foe.fallen || Folk[e].fear || game.astride.has(e)) return false;
		foe.figure.getObjectByName('head')!.getWorldPosition(at);
		const to = at.clone().sub(camera.position);
		return to.length() < SPEAKS && to.setY(0).normalize().dot(look) > FACED && seen(game, at);
	}) ?? null;
}

/** Those who live in the valley: each goes about their day, on foot or on their own horse, has a body while the player is near, and can be spoken to. */
export function villagers(game: Game, scene: Scene): System {
	const { desk, feet, figures } = game;
	const { camera } = game.stage;
	let last: number | null = null;
	let ticks = 0;
	let on: number | null = null;
	/** How far the innkeeper's hand is out to a candle, 0 to 1, and to which. */
	const reach = { out: 0, to: new Vector3() };
	const swords = new Map<number, ReturnType<typeof arm>>();
	/** What each body had left when last looked at, 0 to 1. */
	const had = new Map<number, number>();
	/** Those whom another player's page moves. */
	const follows = new Set<number>();
	const [view, sphere, seen] = [new Frustum(), new Sphere(new Vector3(), SIZE), new Matrix4()];

	for (const who of FOLK) {
		const e = addEntity(game.ecs);
		addComponent(game.ecs, e, Folk);
		addComponent(game.ecs, e, In);
		In[e] = 'valley';
		const to = post(who, game.hours);
		Folk[e] = { who, at: { x: to.x, z: to.z }, to, house: to.house, walk: null, down: 0, owed: 0 };
		if (who.horse === undefined) continue;
		addComponent(game.ecs, e, Rider);
		Rider[e] = { horse: who.id, up: false, way: [], nearest: Infinity, stuck: 0 };
	}

	/** Has someone shown if they are in view. */
	const sees = (e: number, near = true) => {
		const { figure, middle } = Enemy[e];
		sphere.center.copy(middle);
		show(figure, near && view.intersectsSphere(sphere), apart(middle, feet) > ABOUT + LONGEST, Body[e].shadow);
	};

	const horseOf = (e: number) => (Rider[e] ? game.herd.find((h) => h.keeper === Rider[e].horse && h.down === undefined) : undefined);

	function embody(e: number): void {
		const { who, at, house } = Folk[e];
		const made = muster(game, { id: who.id, kind: 'bandit', at, yaw: Folk[e].to.yaw, gone: 0 }, 'foe', [], game.looks.get(who.id));
		const { foe, body, outline } = made;
		scene.add(foe.figure, outline);
		const wears = figures.clothe(body.body, shown(who.wears), foe.blood, body.look);
		body.dress(wears.worn, wears.covers);
		foe.level = footing;
		foe.at.set(at.x, house === undefined ? ground(at) : floor(house) + 0.02, at.z);
		foe.astride(figures.clip(who.horse === undefined ? 'sit' : 'saddle'), figures.clip('mount'));
		foe.figure.rotation.order = 'YXZ';
		for (const part of [Enemy, Struck, Body, Bulk]) addComponent(game.ecs, e, part);
		[Enemy[e], Body[e]] = [foe, body];
		Struck[e] = foe;
		Bulk[e] = { at: foe.at, r: GIRTH, weight: 1 };
		if (!who.fights) return;
		swords.set(e, arm(game, foe));
		foe.stow(true);
	}

	function fade(e: number): void {
		for (const { gore } of Object.values(game.lies)) gore.forget(Enemy[e]);
		had.delete(e);
		const [blood, sword] = swords.get(e) ?? [];
		swords.delete(e);
		blood?.dispose();
		if (sword) {
			sword.removeFromParent();
			(sword.material as Material).dispose();
		}
		Body[e].dispose();
		Enemy[e].dispose();
		for (const part of [Enemy, Struck, Body, Bulk]) removeComponent(game.ecs, e, part);
		delete Folk[e].fear;
		delete Enemy[e];
		delete Struck[e];
		delete Body[e];
		delete Bulk[e];
	}

	/** Where someone is to be: in bed until they are well, out of danger, or as the hour has them. */
	function bound(e: number): Post {
		const v = Folk[e];
		// Where the valley is shared the zone says when.
		if (v.hurt && !game.flock && game.hours >= v.hurt.until) delete v.hurt;
		return v.hurt?.to ?? v.fear?.to ?? tends(e)?.by ?? post(v.who, game.hours);
	}

	/** Whether someone is the innkeeper whose hours these are. */
	const keeps = (e: number) => Folk[e].who.row === 'innkeeper' && task(Folk[e].who, game.hours) === 'work';

	/** The candle the innkeeper is to see to before all else her day asks, while she is at the inn. */
	const tends = (e: number) => (keeps(e) && Folk[e].house === INN ? game.tapers.due(game.hours) : null);

	/** Has the innkeeper light or put out the candle she has come to, or see that the rest are. */
	function tend(e: number, dt: number): void {
		const v = Folk[e];
		const due = tends(e);
		const at = due && !v.walk && v.to === due.by && on !== e;
		if (at) {
			game.tapers.tend(dt, game.hours);
			reach.to.copy(due.at);
		} else if (!due && !v.fear && !v.hurt) game.tapers.follow(dt, game.hours);
		reach.out = Math.min(1, Math.max(0, reach.out + (at ? dt : -dt) / REACHES));
		const foe = Enemy[e] as Foe | undefined;
		if (!foe || !reach.out) return;
		if (at) foe.face(new Vector3(due.at.x, foe.at.y, due.at.z));
		foe.grab(reach.to, reach.out);
	}

	/** Has one who is near danger draw or run, and go back to their day once it is past. */
	function heed(e: number, dt: number, danger: Vector3[]): void {
		const v = Folk[e];
		const foe = Enemy[e] as Foe | undefined;
		if (!foe || foe.fallen || game.astride.has(e)) return;
		const from = v.fear?.fights ? v.fear.stood : v.at;
		const by = [...danger].sort((a, b) => apart(a, from) - apart(b, from))[0];
		if (by && apart(by, from) < ALARM * (v.fear ? LASTS : 1)) {
			const fights = !!v.who.fights && foe.armed && foe.hurt < YIELDS && (v.fear ? v.fear.fights : v.house === undefined);
			if (v.fear?.fights === fights) {
				v.fear.left = CALMS;
				// On guard while it is too far off to be fought.
				if (fights && apart(by, v.at) > NOTICE) foe.face(by);
				return;
			}
			const rider = Rider[e];
			if (rider) [rider.way, rider.up] = [[], false];
			if (fights) v.walk = null;
			// One who is within stays there.
			const to = fights || (v.house !== undefined && !v.walk) ? v.to : v.house !== undefined ? refuge(v.who, door(v.house).inside, by) : refuge(v.who, v.at, by);
			v.fear = { fights, stood: { ...v.at }, to, left: CALMS };
			foe.stow(!fights);
			return;
		}
		if (!v.fear) {
			if (!game.flock) foe.heal(dt / HEALS);
			return;
		}
		v.fear.left -= dt;
		if (v.fear.left > 0) return;
		const { fights } = v.fear;
		delete v.fear;
		foe.stow(true);
		if (fights) leave(e, bound(e));
	}

	/** Has one in danger go as another player's page moves them, and go on from there as they were after. Whether one does. */
	function led(e: number, i: number, dt: number, danger: Vector3[]): boolean {
		const v = Folk[e];
		const foe = Enemy[e] as Foe | undefined;
		const does = foe && !foe.fallen ? game.host?.frights.moves(e, i) : null;
		if (does && foe) {
			if (!follows.has(e)) {
				if (!v.walk && v.to.pose !== 'stand') rise(e);
				follows.add(e);
				[v.walk, v.house] = [null, undefined];
				if (Rider[e]) Object.assign(Rider[e], { way: [], up: false });
			}
			[v.at.x, v.at.z] = [foe.at.x, foe.at.z];
			// Or each page would frighten the other again as it lets go.
			const near = danger.some((at) => apart(at, v.at) < ALARM * LASTS);
			v.fear = { fights: does === 'fights', stood: { ...v.at }, to: v.to, left: near ? CALMS : Math.max(0, (v.fear?.left ?? 0) - dt) };
			sees(e);
			return true;
		}
		if (!follows.delete(e) || !foe || foe.fallen) return false;
		const at = HAMLET.findIndex((_, h) => indoors(h, v.at.x, v.at.z));
		v.house = at < 0 ? undefined : at;
		if (v.fear && v.fear.left <= dt) {
			delete v.fear;
			foe.stow(true);
			leave(e, bound(e));
		}
		if (!v.fear || v.fear.fights) return false;
		const [by] = [...danger].sort((a, b) => apart(a, v.at) - apart(b, v.at));
		v.fear.to = v.house === undefined ? refuge(v.who, v.at, by ?? v.at) : { ...v.at, yaw: foe.figure.rotation.y, house: v.house, pose: 'stand' };
		return false;
	}

	/** One who was struck down lies there until nobody looks, and is in their bed after that. */
	function lies(e: number, dt: number): void {
		const v = Folk[e];
		const foe = Enemy[e];
		if (!v.hurt) {
			v.hurt = struckDown(v.who, game.hours);
			delete v.fear;
			[v.walk, v.house] = [null, undefined];
		}
		foe.update(dt, camera.position);
		sees(e);
		v.hurt.lain += dt;
		if (foe.figure.visible || v.hurt.lain < LIES) return;
		puts(e, v.hurt.to);
	}

	/** Has someone somewhere at once, with no body until the next is made. */
	function puts(e: number, to: Post): void {
		const v = Folk[e];
		if (Enemy[e]) fade(e);
		delete v.fear;
		Object.assign(v, { at: { x: to.x, z: to.z }, to, house: to.house, walk: null, down: 0 });
		if (Rider[e]) Object.assign(Rider[e], { way: [], up: false });
	}

	/** Has someone as hurt as they are for all who share the valley, and tells of what the foes here did to them. */
	function ails(e: number, i: number, dt: number): void {
		const v = Folk[e];
		const foe = Enemy[e] as Foe | undefined;
		const [now, was] = [foe?.vigour ?? 1, had.get(e) ?? 1];
		if (foe) had.set(e, now);
		const herd = game.flock?.of;
		if (!herd?.folk) return;
		if (now < was - 1e-3) herd.harm(i, now ? was - now : 1);
		if (game.astride.has(e)) return;
		const told = herd.folk.get(i);
		if (told?.down) {
			if (v.hurt || foe?.fallen) return;
			if (foe && !told.abed) return foe.die(new Vector3(-Math.sin(foe.figure.rotation.y), 0, -Math.cos(foe.figure.rotation.y))), void had.set(e, 0);
			v.hurt = struckDown(v.who, game.hours);
			puts(e, v.hurt.to);
		} else if (foe?.fallen) {
			if (!v.hurt || v.hurt.lain < TRUSTS) return;
			delete v.hurt;
			puts(e, bound(e));
		} else {
			delete v.hurt;
			if (!foe) return;
			const left = told?.left ?? 1;
			if (now > Math.max(left, FAINT)) {
				const by = targets(game).find((w) => Struck[w] instanceof Wolf && Struck[w].hunting && apart(Struck[w].at, foe.at) < JAWS);
				if (by !== undefined && !game.host?.frights.follows(e)) foe.hit(foe.at.clone().sub(Struck[by].at).setY(0).normalize(), SHAKES, foe.middle, by);
				foe.weaken(left);
			}
			else if (now < left) foe.heal(Math.min(dt / HEALS, left - now));
			had.set(e, foe.vigour);
		}
	}

	/** Puts everyone where the hour has them, and their horses by them. */
	function settle(): void {
		game.tapers.settle(game.hours);
		for (const e of folk(game)) {
			if (game.astride.has(e)) continue;
			const v = Folk[e];
			delete v.fear;
			const to = bound(e);
			Object.assign(v, { at: { x: to.x, z: to.z }, to, house: to.house, walk: null, down: 0 });
			const horse = horseOf(e);
			if (horse) horse.sent = hitch(to);
			if (Enemy[e]) fade(e);
		}
	}

	/** Sets out for where they are to be next: by horse when it is far and they have one. */
	function leave(e: number, to: Post): void {
		const v = Folk[e];
		const [from, horse] = [v.house, horseOf(e)];
		v.to = to;
		if (game.astride.has(e)) return void (Rider[e].way = later(seekOutdoors({ ...v.at }, hitch(to), LANE.horse), [hitch(to)]));
		const rides = horse && apart(v.at, to) > RIDES;
		const by = rides && { x: horse.x, z: horse.z };
		v.walk = new Walk(later(seekRoute({ ...v.at }, from, by ? { ...by, yaw: 0, pose: 'stand' } : to)));
		if (by) Rider[e].way = later(seekOutdoors(by, hitch(to), LANE.horse), [hitch(to)]);
	}

	/** Gets on their horse once they are by it, and walks on from it once they are down. Whether the horse has them. */
	function mounts(e: number): boolean {
		const rider = Rider[e];
		if (!rider) return false;
		const v = Folk[e];
		const horse = horseOf(e);
		const aboard = game.astride.has(e);
		if (aboard) {
			v.house = undefined;
			v.walk = null;
			return true;
		}
		if (rider.up && !rider.way.length) {
			// Down again, and the rest of it on foot.
			rider.up = false;
			v.walk = new Walk(later(seekRoute({ ...v.at }, undefined, v.to)));
		} else if (rider.way.length && !horse) {
			[rider.way, rider.up] = [[], false];
			v.walk = new Walk(later(seekRoute({ ...v.at }, v.house, v.to)));
		} else if (rider.way.length && horse && apart(horse, v.at) < MOUNTS && v.house === undefined) rider.up = true;
		return false;
	}

	/** Sits, lies or stands as their place has it, `down` of the way. */
	function rest(e: number, dt: number): void {
		const v = Folk[e];
		const foe = Enemy[e];
		const { on, pose, yaw } = v.to;
		v.down = Math.min(1, v.down + dt / SITS);
		if (pose === 'stand' || !on) {
			if (Math.abs(Math.sin((foe.figure.rotation.y - yaw) / 2)) > 0.02 && v.down < 1) foe.face(new Vector3(foe.at.x + Math.sin(yaw), foe.at.y, foe.at.z + Math.cos(yaw)));
			return;
		}
		Bulk[e].under = true;
		if (pose === 'sit' && !Rider[e]) {
			foe.level = loose(() => foe.at.y);
			const stood = new Vector3(v.at.x, floor(v.house!) + HIPS, v.at.z);
			foe.seat = { hips: stood.lerp(new Vector3(on.x, on.y, on.z), v.down), yaw: on.yaw, much: v.down };
		}
	}

	/** Lays them on their back: nothing of them moves until they are up. */
	function lie(e: number): void {
		const foe = Enemy[e];
		const { on } = Folk[e].to;
		foe.level = loose(() => foe.at.y);
		foe.figure.rotation.set(-Math.PI / 2, on!.yaw, 0, 'YXZ');
		foe.at.set(on!.x, on!.y, on!.z);
		foe.figure.updateMatrixWorld(true);
	}

	function rise(e: number): void {
		const v = Folk[e];
		const foe = Enemy[e];
		v.down = 0;
		if (!foe) return;
		foe.seat = null;
		foe.figure.rotation.x = 0;
		foe.level = footing;
		foe.at.set(v.at.x, v.house === undefined ? ground(v.at) : floor(v.house) + 0.02, v.at.z);
		Bulk[e].under = false;
	}

	/** Which way one who is afraid goes while the way to their refuge is looked for. */
	function runs(e: number, dt: number, danger: Vector3[]): { x: number; z: number; through: boolean } | null {
		const { at, fear, house, walk } = Folk[e];
		if (!fear || fear.fights || !walk?.seeks) return null;
		if (house === undefined) {
			if (!danger.length) return null;
			const from = [...danger].sort((a, b) => apart(a, at) - apart(b, at));
			if (!fear.out || (fear.out.keeps -= dt) <= 0 || !onward(at, from, fear.out)) {
				const way = flees(at, from, fear.out ?? { x: fear.to.x - at.x, z: fear.to.z - at.z });
				fear.out = way ? { ...way, keeps: KEEPS } : undefined;
			}
			return fear.out ? { x: fear.out.x, z: fear.out.z, through: false } : null;
		}
		const to = fear.to.house === house ? fear.to : door(house).outside;
		const far = apart(to, at);
		return far > 0.1 ? { x: (to.x - at.x) / far, z: (to.z - at.z) / far, through: false } : null;
	}

	/** The way one ran, for another frame, where the one that was found for them turns them back and there is a better refuge from here. */
	function back(e: number, found: Spot, danger: Vector3[]): { x: number; z: number; through: boolean } | null {
		const { at, fear, who } = Folk[e];
		const out = fear?.out;
		if (!fear || !out) return null;
		delete fear.out;
		if (fear.turned) return null;
		if (found.x * out.x + found.z * out.z >= 0 || !danger.length) return null;
		const to = refuge(who, at, danger.reduce((a, b) => (apart(b, at) < apart(a, at) ? b : a)), out);
		if (to.house === fear.to.house) return null;
		[fear.to, fear.out, fear.turned] = [to, out, true];
		return { x: out.x, z: out.z, through: false };
	}

	function go(e: number, dt: number, danger: Vector3[]): void {
		const v = Folk[e];
		const foe = Enemy[e] as Foe | undefined;
		const speaks = on === e;
		const found = v.walk && !speaks ? v.walk.step(v.at, foe?.at.y ?? 0, dt, turns, !!v.fear, !foe) : null;
		const step = (found && back(e, found, danger)) ?? found ?? runs(e, dt, danger);
		if (v.walk && !step && !speaks && !v.walk.seeks) {
			v.walk = null;
			v.house = v.to.house;
			if (Rider[e]?.way.length) v.house = undefined;
		}
		const pace = v.fear ? RUNS : npcdb[v.who.row].routine.walk_speed;
		if (!foe) {
			if (step) Object.assign(v.at, { x: v.at.x + step.x * pace * dt, z: v.at.z + step.z * pace * dt });
			return;
		}
		if (step) {
			// Out of the house once they are past its door, for whoever is to find them there.
			if (v.house !== undefined && apart(v.at, door(v.house).outside) < 1) v.house = undefined;
			foe.level = step.through ? { ...footing, collide: () => {} } : footing;
			foe.walk(new Vector3(step.x, 0, step.z), pace);
		} else if (!v.walk && !Rider[e]?.way.length) rest(e, dt);
		if (speaks) foe.face(new Vector3(feet.x, feet.y, feet.z));
	}

	function talk(): void {
		const { asks, answers } = desk;
		[desk.asks, desk.answers] = [false, null];
		const offers = desk.talk?.choices.some(([key]) => key === String(answers));
		const leaves = () => void ([on, desk.talk] = [null, null]);
		const wary = (e: number) => (game.thefts.wary.get(Folk[e].who.id) ?? -Infinity) > game.hours;
		const another = (e: number) => (Folk[e].who.row === 'herder' ? wanting(game.pack.kept, game.herd, game.feet) : null);
		const say = (e: number, line: string, more = true) =>
			(desk.talk = { name: nameOf(Folk[e].who), line, choices: [...(more ? [['1', words('talk.folk.news')] as [string, string]] : []), ...(more && Folk[e].who.sells ? [['2', words('talk.folk.trade')] as [string, string]] : []), ...(more && another(e) ? [['2', words('talk.folk.horse', { price: HORSE })] as [string, string]] : []), ['E', words('talk.leave')]] });
		if (desk.caught !== null) {
			on = desk.caught;
			desk.caught = null;
			say(on, scolds(Folk[on].who), false);
		} else if (on !== null) {
			const head = Enemy[on] && Folk[on].to.on && !Folk[on].walk ? Folk[on].to.on! : Folk[on].at;
			if (asks || !Enemy[on] || Enemy[on].fallen || Folk[on].fear || !game.fray?.calm || game.life.dead !== null || game.rides || apart(head, feet) > PARTS) leaves();
			else if (answers === 1 && desk.talk && desk.talk.choices.length > 1) say(on, says(Folk[on].who, 'chatter', Math.random()));
			else if (offers && answers === 2 && !Folk[on].who.sells) {
				const horse = another(on);
				if (!horse) return leaves();
				const paid = game.pack.pay(HORSE);
				if (paid) renew(horse, hitch({ ...Folk[on].to, x: feet.x, z: feet.z, house: Folk[on].house }));
				say(on, words(paid ? 'talk.folk.horse_sold' : 'talk.folk.horse_dear', { price: HORSE }));
			} else if (offers && answers === 2) {
				const shop = shopOf(Folk[on].who.row as Keeper);
				leaves();
				toggle(game, { pack: stock(shop), name: shop.title, e: -1, shop });
			}
		} else if (asks) {
			const e = met(game);
			if (e === null) return;
			on = e;
			const sleeps = Folk[e].to.pose === 'lie' && !Folk[e].walk;
			if (!sleeps && wary(e)) return say(e, scolds(Folk[e].who), false), undefined;
			say(e, says(Folk[e].who, sleeps ? 'asleep' : 'greet', Math.random()), !sleeps);
		}
	}

	return (dt) => {
		ticks++;
		const skipped = last === null || Math.abs(game.hours - last) > SKIPS;
		last = game.hours;
		if (skipped) settle();
		talk();
		view.setFromProjectionMatrix(seen.multiplyMatrices(camera.projectionMatrix, camera.matrixWorldInverse));
		let made = false;
		const danger = threats(game);
		// Those who are afraid look for their ways first, then those who are seen.
		const turn = (e: number) => (Folk[e].fear ? 0 : Enemy[e] ? 1 : 2);
		for (const [i, e] of [...folk(game).entries()].sort(([, a], [, b]) => turn(a) - turn(b))) {
			const v = Folk[e];
			ails(e, i, dt);
			if (Enemy[e]?.fallen) {
				lies(e, dt);
				continue;
			}
			if (led(e, i, dt, danger)) continue;
			heed(e, dt, danger);
			if (defends(e)) {
				const foe = Enemy[e];
				foe.update(dt, camera.position);
				[v.at.x, v.at.z] = [foe.at.x, foe.at.z];
				sees(e);
				continue;
			}
			// A far trip waits for the horses to be there.
			if (on !== e && (!Rider[e] || game.loans)) {
				const to = bound(e);
				if (to !== v.to) {
					const [was, before] = [v.to, v.walk];
					if (!before && was.pose !== 'stand') rise(e);
					leave(e, to);
				}
			}
			const far = apart(v.at, feet);
			if (!Enemy[e] && !made && (far < COMES || Rider[e]?.up)) {
				embody(e);
				made = true;
			} else if (Enemy[e] && far > GOES && !game.astride.has(e) && !Rider[e]?.up) fade(e);
			const foe = Enemy[e] as Foe | undefined;
			const ridden = mounts(e);
			if (!ridden) go(e, dt, danger);
			if (keeps(e)) tend(e, dt);
			if (!foe) continue;
			const abed = !ridden && !v.walk && v.to.pose === 'lie' && !Rider[e]?.way.length;
			v.owed += dt;
			if (abed) {
				if (foe.figure.rotation.x === 0) {
					foe.update(0, camera.position);
					foe.straighten();
				}
				lie(e);
			} else if (dt && (far < NEAR || v.walk || ridden || (ticks + e) % EVERY === 0)) {
				foe.update(v.owed, foe.whom([camera.position, ...game.eyes]));
				v.owed = 0;
			}
			const horse = ridden && horseOf(e);
			if (horse) [v.at.x, v.at.z] = [horse.x, horse.z];
			else if (v.walk || (!abed && v.to.pose === 'stand')) [v.at.x, v.at.z] = [foe.at.x, foe.at.z];
			sees(e, far < COMES + 10);
		}
	};
}
