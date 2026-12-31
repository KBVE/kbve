import { Vector3 } from 'three';
import { drop, type Arrow } from '../arrows';
import { Beast } from '../beast';
import { Wolf, quarry } from '../wolf';
import type { Brand } from '../brands';
import { barring, inside, shutter } from '../closing';
import { CELL, type Spot } from '../dungeon';
import { GIRTH, TALL, type Blade, type Foe } from '../foe';
import { Fray, hostile, type Prize } from '../fray';
import { Enemy, Side, Struck, bodies, sideOf, targets, In, type Game, type System } from '../game';
import { COSTS } from '../guard';
import { TALL as SMALL, GIRTH as WIDE } from '../golem';
import { harm } from '../harm';
import { swept } from '../limbs';
import type { Item } from '../loot';
import { bound, raids } from '../raid';
import { strike } from '../strike';
import type { Flame, Prop } from '../props';
import { GATES, standing as built } from '../valley';
import { Ways, type Solid } from '../ways';
import { obstacles } from './crowd';
import { fits, gather, gatherable } from './allies';
import { SCORCHES } from './brands';
import { defends, exposed } from './folk';
import { home } from './foes';
import { ward } from './guard';
import { tip } from './rival';
import { dents } from './wear';

/** How high someone looks from, and the part of another they look for. */
const EYES = 1.55;
const CHEST = 1.3;
/** How far a blow throws the player's view back, and one they block, in radians. */
const JOLT = 0.1;
const BLOCKED = 0.03;
/** How many sword blows of push there are in having one turned, and how long that puts someone off, in seconds. */
const TURNED = 0.9;
const DAZES = 1.4;
/** How long a blow is held up by what it strikes, in seconds. */
const STOPS = 0.07;
/** Nobody further off than this is struck, in metres, from the middle of what they are. */
const REACH = 2.4;
/** How fast a torch is thrown at someone, in metres a second, and how far off it may go, in metres. */
const THROWN = 9;
const MISSES = 0.22;
/** How hard a foe draws a bow, 0 to 1, and how far off the mark an arrow may go for each metre of its way, in metres. */
const PULL = 0.35;
const STRAYS = 0.045;
/** How long an ally's hand is on its way to a door, in seconds, and how high up one it is pushed, in metres. */
const PUSHES = 0.35;
const LEAF = 1.3;
/** How far from it they stand to do that, in metres. */
const ARM = 0.74;
/** How near someone is whom they go right at where no ways are known, in metres. */
const CLOSE = 5;
/** How near a door they come to before they open it, where no ways are known, in metres. */
const AT_DOOR = 1.4;

/** How a beast is met: by its ribs and not its horns, and not where it is about to strike. */
function prize(beast: Beast): Prize {
	const along = (at: { x: number; z: number }) => (at.x - beast.at.x) * beast.ahead.x + (at.z - beast.at.z) * beast.ahead.z;
	return {
		near: (from) => {
			const over = Math.max(0, along(from) - 0.5);
			return beast.near({ x: from.x - beast.ahead.x * over, z: from.z - beast.ahead.z * over });
		},
		danger: (at) => {
			const { ahead, does } = beast;
			const far = along(at);
			const aside = (at.x - beast.at.x) * ahead.z - (at.z - beast.at.z) * ahead.x;
			const charges = (does === 'brace' || does === 'charge') && far > 0 && far < 12 && Math.abs(aside) < 1.5;
			const tosses = does === 'toss' && beast.t < 0.8 && far > 0 && far < 3.8 && Math.abs(aside) < 1.4;
			if (charges || tosses) return new Vector3(ahead.z, 0, -ahead.x).multiplyScalar(Math.sign(aside) || 1);
			if (does === 'sweep' && beast.t < 0.9 && far < 0 && Math.hypot(far, aside) < 3.4) return at.clone().sub(beast.at).setY(0).normalize();
			return null;
		},
	};
}

/** How far over the head of something small a blow of theirs still tells, in metres: they do not stoop. */
const STOOPS = 0.45;
/** How far off anyone can be seen at all, in metres: someone may be a level away. */
const SIGHT = 60;
/** From how near the player the shut doors of houses are known to those who go with them, in metres: further than ways are. */
const SHUTS = 20;

/** Has everyone who stands fight, or follow the player. A blow lands where what it is struck with meets someone. */
export function attack(game: Game, place: (typeof In)[number] = 'dungeon'): System {
	const { feet, life, me, pack, warren } = game;
	const { brands, ground } = game.lies[place] ?? game;
	const valley = place === 'valley';
	// Out there it is open as far as anyone is seen, with the barrows' doors in it.
	const ways = new Ways(valley ? { open: (x, z) => Math.hypot((x + 0.5) * CELL - feet.x, (z + 0.5) * CELL - feet.z) < SIGHT * 2, props: (at, r) => GATES.filter((g) => Math.hypot(g.x - at.x, g.z - at.z) < r), swung: (p) => warren.swung(p) } : warren);
	const [from, to] = [new Vector3(), new Vector3()];
	const sees = (a: Vector3, b: Vector3, sight = true) => a.distanceToSquared(b) < SIGHT ** 2 && !ground.struck(from.set(a.x, a.y + EYES, a.z), to.set(b.x, b.y + CHEST, b.z), sight);
	type Found = { at: Vector3; hangs?: Vector3; of: Brand | Flame | Arrow | Item; suits?: (e: number) => boolean };
	let lures: Found[] = [];
	/** How long each ally has had a hand on the door before them, in seconds. */
	const pushes = new Map<Foe, number>();
	/** The houses about that are shut. */
	let closes: number[] = [];
	/** Finds a way from `a` for one of the player's own: no shut door lets them in, though it lets them out. */
	const kept = <T>(a: Spot, does: () => T): T => (closes.some((i) => inside(i, a)) ? does() : ways.barred(does));
	/** The way to somewhere. Allies open the doors on theirs, and foes are kept out by them. */
	function go(who: object, dt: number, a: Spot, b: Spot, own = allies.has(who as Foe)): Vector3 | null {
		const ally = allies.has(who as Foe) ? (who as Foe) : null;
		const find = () => ways.way(who, dt, a, b, !!ally);
		const way = own ? kept(a, find) : find();
		if (!way) return ways.knows(a) ? null : straight(who as Foe, b);
		if (!ally) return way;
		return opens(ally, dt, way, ways.door(ally, ally.at));
	}
	/** Where no ways are known those who fight go right at what is near them and seen. */
	function straight({ at }: Foe, { x, z }: Spot): Vector3 | null {
		const way = new Vector3(x - at.x, 0, z - at.z);
		const long = way.length();
		return !valley && long > 0.02 && long < CLOSE && sees(at, new Vector3(x, at.y, z), false) ? way.divideScalar(long) : null;
	}
	/** Has an ally open the door on their way first, if there is one before them. */
	function opens(ally: Foe, dt: number, way: Vector3, door: Prop | null): Vector3 {
		if (!door) {
			pushes.delete(ally);
			return way;
		}
		const t = (pushes.get(ally) ?? 0) + dt;
		pushes.set(ally, t);
		const on = warren.facing(door, ally.at);
		ally.grab(new Vector3(on.x, ally.at.y + LEAF, on.z), Math.min(1, t / PUSHES));
		if (t >= PUSHES) warren.push(door, ally.at);
		const off = Math.abs(door.turned ? ally.at.x - door.x : ally.at.z - door.z);
		return way.multiplyScalar(Math.min(1, Math.max(0.02, (off - ARM) * 2)));
	}
	/** Puts one off the floor in someone's fist, which is then no more where the zone has it. */
	function hands(brand: Brand, e: number): void {
		if (brand.of && !game.lying.leaves(brand.of)) return;
		delete brand.of;
		brands.give(brand, Enemy[e]);
	}
	let allies = new Set<Foe>();
	/** The way on for one too far off for any to be known: where the player went, by the doors there, or right to them where they are seen. */
	const track = (who: object, dt: number, at: Vector3): Vector3 | null => {
		const to = game.after?.(at) ?? (sees(at, new Vector3(feet.x, feet.y, feet.z), false) ? feet : null);
		const way = to && new Vector3(to.x - at.x, 0, to.z - at.z);
		if (!way || way.lengthSq() < 0.01) return null;
		const before = (p: Prop) => p.kind === 'door' && !warren.swung(p) && Math.hypot(p.x - at.x, p.z - at.z) < AT_DOOR && (p.x - at.x) * way.x + (p.z - at.z) * way.z > 0;
		return opens(who as Foe, dt, way.normalize(), warren.props(at, CELL).find(before) ?? null);
	};
	const route: Game['route'] = (who, dt, a, b) => go(who, dt, a, b, true);
	const fray = new Fray(sideOf, {
		sees: (a, b) => sees(a, b), way: (who, dt, a, b) => go(who, dt, a, b), ...(!valley && { track }), free: (a, b) => kept(a, () => ways.free(a, b)), ahead: (at, yaw, most) => kept(at, () => ways.ahead(at, yaw, most)),
		lures: () => lures,
		fires: () => game.blazes,
		bound: (e) => (valley && Side[e] === 'foe' && raids(home(e)) ? bound(Enemy[e].at, game.hours) : null),
		take: (e, lure) => {
			const { hangs, of, suits } = lure as Found;
			if (suits) return gather(game, e, of as Arrow | Item);
			if (!hangs) return hands(of as Brand, e);
			if (!warren.burns(of as Flame)) return;
			warren.pull(of as Flame);
			brands.give(brands.toss(hangs, new Vector3(0, 1, 0), new Vector3()), Enemy[e]);
		},
		hurl: (e, to) => {
			// They aim where the chest is, and not well.
			const off = () => (Math.random() - 0.5) * 2 * MISSES;
			brands.hurl(Enemy[e], new Vector3(to.x + off(), to.y + CHEST + off() / 2, to.z + off()), e, THROWN);
		},
		shoot: (e, to) => {
			const foe = Enemy[e];
			const { bow } = foe;
			if (!bow && !foe.hexes) return;
			const from = bow ? bow.mesh.getWorldPosition(new Vector3()) : tip(foe);
			const aim = new Vector3(to.x, to.y + CHEST, to.z);
			const far = aim.distanceTo(from);
			const off = () => (Math.random() - 0.5) * 2 * STRAYS * far;
			aim.add(new Vector3(off(), off() / 2 + (bow ? drop(far, PULL) : 0), off()));
			foe.shots++;
			foe.aimed = Math.atan2(aim.y - from.y, Math.hypot(aim.x - from.x, aim.z - from.z));
			if (!bow) return void (valley || game.spears?.throws(from, aim, e));
			game.arrows.loose(from.addScaledVector(aim.clone().sub(from).normalize(), 0.3), aim, PULL, e);
		},
	});
	if (!valley) game.fray = fray;
	else game.route = route;
	const at = new Vector3();
	/** The blow each is at: where it was last frame, and whom it has struck. */
	const blows = new Map<number, { count: number; edge: Blade; met: Set<number | 'player'> }>();

	function land(e: number, standing: number[], awake: boolean): void {
		const body = Enemy[e];
		const edge = body.edge();
		if (!edge) return void blows.delete(e);
		const was = blows.get(e);
		if (was?.count !== body.struck) return void blows.set(e, { count: body.struck, edge, met: new Set() });
		const { met } = was;
		for (const on of standing) {
			const hit = Struck[on];
			if (!hostile(sideOf(on), sideOf(e)) || hit.fallen || met.has(on) || Math.hypot(hit.at.x - body.at.x, hit.at.z - body.at.z) > REACH + (hit.post ? 0 : hit.size)) continue;
			const limbs = body.item ? hit.limbs : hit.limbs.filter((l) => l.health > 0);
			const meets = swept(was.edge, edge, edge.r, limbs.map((l) => l.follow()));
			if (!meets || !sees(body.at, hit.at, false)) continue;
			met.add(on);
			body.stopped = STOPS;
			strike(game, e, on, meets.limb, meets.at, edge.tip.clone().sub(was.edge.tip).normalize());
		}
		if (Side[e] === 'foe' && awake && !life.slips && !met.has('player')) {
			const post = { a: new Vector3(feet.x, feet.y + GIRTH, feet.z), b: new Vector3(feet.x, feet.y + TALL - GIRTH, feet.z), r: GIRTH };
			if (swept(was.edge, edge, edge.r, [post]) && sees(body.at, at.set(feet.x, feet.y, feet.z), false)) {
				met.add('player');
				body.stopped = STOPS;
				const way = new Vector3(feet.x - body.at.x, 0, feet.z - body.at.z);
				const warded = ward(game, way, COSTS[body.torch ? 'torch' : body.item ? 'sword' : 'fist']);
				if (warded) {
					if (warded !== 'breaks') game.jolt.x = BLOCKED;
					if (warded === 'turns') {
						body.hit(way.negate(), TURNED);
						body.reel(DAZES);
						fray.turn(e, DAZES);
					} else fray.turn(e);
				} else if (life.hurt(pack.soften(harm(body)))) {
					dents(game);
					game.jolt.x = JOLT;
					if (body.torch) game.scorch = SCORCHES;
				}
			}
		}
		for (const minion of Side[e] === 'foe' ? game.minions : []) {
			if (In[minion.e] !== place || met.has(minion.e)) continue;
			const { x, y, z } = minion.at;
			if (swept(was.edge, edge, edge.r, [{ a: new Vector3(x, y + WIDE, z), b: new Vector3(x, y + SMALL + STOOPS - WIDE, z), r: WIDE }])) {
				met.add(minion.e);
				body.stopped = STOPS;
				minion.hurt(harm(body), new Vector3(x - body.at.x, 0, z - body.at.z).normalize());
			}
		}
		was.edge = edge;
	}

	return (dt) => {
		[game.fray, game.route] = [fray, route];
		const about = valley ? exposed(game) : [];
		const follows = (e: number) => game.marches.has(e) || !!game.host?.follows(e);
		const fights = (e: number) => defends(e) && !game.host?.frights.follows(e);
		const all = [...bodies(game).filter((e) => !Enemy[e].fallen && !game.astride.has(e) && !follows(e) && !game.entrances.has(Enemy[e])), ...about.filter(fights)];
		// Those another page moves are fought here, but do not fight back, nor do those on the road.
		const led = bodies(game).filter((e) => !Enemy[e].fallen && follows(e));
		const struck = [...new Set([...all, ...about, ...targets(game)])];
		const awake = life.dead === null && game.awake;
		if (game.crossed) blows.clear();
		for (const e of blows.keys()) if (!Enemy[e]) blows.delete(e);
		if (dt) for (const e of all) if (!Enemy[e].fallen) land(e, struck, awake);

		const beasts = targets(game).flatMap((e): [number, Beast][] => (Struck[e] instanceof Beast ? [[e, Struck[e]]] : []));
		const solids: Solid[] = beasts.flatMap(([, b]) => b.bars.map((l) => l.follow()).filter((l) => Math.min(l.a.y, l.b.y) - l.r < TALL));
		const standing = new Map(all.filter((e) => !Enemy[e].fallen).map((e) => [e, Enemy[e]]));
		allies = new Set([...standing].filter(([e]) => Side[e] === 'ally').map(([, b]) => b));
		for (const b of pushes.keys()) if (!allies.has(b)) pushes.delete(b);
		// The same one is the same lure from frame to frame.
		const same = (of: Found['of']) => lures.find((l) => l.of === of);
		const hung = valley ? [] : warren.torches(feet).filter((t) => !t.altar && !t.hangs && !t.wax);
		lures = [
			...brands.lying().filter(({ of }) => !of || game.lying.near(of, feet)).map((of) => same(of) ?? { at: of.body!.points[0].at, of }),
			...hung.map((of) => same(of) ?? { at: new Vector3(of.x, feet.y, of.z), hangs: new Vector3(of.x, of.y, of.z), of }),
			...(fray.calm ? gatherable(game).map((g) => same(g.of) ?? { ...g, suits: (e: number) => fits(game, e, g.of) }) : []),
		];
		ways.update(dt, feet, () => [...solids, ...(valley ? built(feet, feet.y) : []), ...obstacles(game, about)], [feet, ...[...standing.values()].map((b) => b.at)], () => {
			const all = valley ? barring(feet, SHUTS, game.hours, game.ajar) : [];
			closes = [...new Set(all.map((l) => l.at))];
			return all.map(shutter);
		});
		fray.update(dt, standing, { at: at.set(feet.x, feet.y, feet.z), yaw: me.yaw, dead: !awake }, new Map([...beasts.filter(([, b]) => b.awake).map(([e, b]): [number, Prize] => [e, prize(b)]), ...targets(game).flatMap((e): [number, Prize][] => (Struck[e] instanceof Wolf && Struck[e].hunting && !Struck[e].fallen ? [[e, quarry(Struck[e])]] : [])), ...game.minions.filter((m) => In[m.e] === place).map((m): [number, Prize] => [m.e, { near: () => m.at, low: true, guards: m.guards }]), ...[...led, ...about.filter((e) => !fights(e))].map((e): [number, Prize] => [e, { near: () => Enemy[e].at }])]));
	};
}
