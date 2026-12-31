import { Group, Mesh, Vector3 } from 'three';
import { CELL, type Spot, SPAN } from '../dungeon';
import { GIRTH } from '../foe';
import { Enemy, Side, bodies, type Game, type System } from '../game';
import { FLOORS } from '../floors';
import { aboard, cage, callOf, doorsOf, leaf, LEAF, leverOf, middle, Ride, stationOf, walls } from '../lift';
import { knownOn, settled } from '../clerk';
import { casts } from '../shadow';
import { APART, levelOf } from '../stairs';
import { dialOf, pointer, points } from '../station';
import { heed, type Told } from '../online/cage';
import { SIGHT } from '../warren';
import { allied } from './foes';
import { bring } from './stairs';
import { words } from '../words';

/** Where in the cage those who were not in it yet come to stand, from its middle, in metres. */
const PLACES = [{ x: 1.4, z: 0.9 }, { x: -1.4, z: 0.4 }, { x: 1.5, z: -0.6 }, { x: 0.3, z: 1.4 }];

/** How long its dial takes from one floor to the next where others have it go too, in seconds. */
const TURNS = 2;

/** Runs the lift between the levels, with whoever goes with the player. */
export function lift(game: Game): System {
	const { feet, pack, stage, stuff, warren } = game;
	const ride = new Ride();
	let seen: { all: Group; shaft: Group; leaves: Mesh[]; hand: Mesh; level: number } | null = null;
	let level = 0;
	/** The floor the cage is at when it is not here. */
	let rests = FLOORS.length - 1;

	function show(at: Spot): void {
		if (!seen) {
			const [all, shaft] = [new Group(), new Group()];
			const leaves = [1, -1].map((side) => {
				const mesh = new Mesh(leaf(), stuff);
				mesh.rotation.y = side < 0 ? Math.PI : 0;
				return mesh;
			});
			shaft.add(new Mesh(walls(), stuff), ...leaves);
			all.add(shaft, casts(new Mesh(cage(), stuff)));
			const hand = new Mesh(pointer(), stuff);
			all.add(hand);
			seen = { all, shaft, leaves, hand, level };
			stage.world.add(all);
		}
		seen.level = level;
		seen.all.visible = true;
		seen.all.position.set(at.x, 0, at.z);
	}

	/** The floor its dial shows, where others have the cage go too. */
	let shows: number | null = null;
	/** Whether its doors are open here by others' doing. */
	let lent = false;

	/** It is not here, and nobody is on their way. */
	function leave(): void {
		game.stops = null;
		if (ride.step !== 'away') rests = level;
		ride.leave();
		warren.next = null;
	}

	const inside = (at: Spot, on = level) => aboard(warren.shaft!, on, at);
	/** Whether a place is between the doors. */
	const between = (at: Spot) => {
		const m = middle(warren.shaft!, level);
		return Math.abs(at.x - m.x - LEAF.x) < CELL / 2 && Math.abs(at.z - m.z - LEAF.z) < GIRTH + 0.15;
	};
	const up = () => bodies(game).filter((e) => !Enemy[e].fallen);

	/** Has those who go with the player in the cage, out of the way of where they look. */
	function gather(): void {
		const m = middle(warren.shaft!, level);
		const ahead = { x: -Math.sin(game.me.yaw), z: -Math.cos(game.me.yaw) };
		const behind = PLACES.map((p) => ({ x: m.x + p.x, z: m.z + p.z })).sort((a, b) => (a.x - b.x) * ahead.x + (a.z - b.z) * ahead.z);
		allied(game).filter((e) => !Enemy[e].fallen && !inside(Enemy[e].at)).forEach((e, n) => {
			const { x, z } = behind[n % behind.length];
			Enemy[e].at.set(x, 0, z);
		});
	}

	function levers(): void {
		const { shaft, worked } = warren;
		if (worked.delete(callOf(shaft!, level)) && ride.step === 'away') {
			if (settled(worked, level)) calls();
			pack.news.push(words(settled(worked, level) ? 'news.cage_stirs' : 'news.cage_unpaid'));
		}
		// One pulled while the doors still open is answered once they have.
		if (ride.step === 'opens') return;
		FLOORS.forEach((_, to) => {
			if (!worked.delete(leverOf(shaft!, level, to)) || ride.step !== 'still' || !inside(feet)) return;
			if (!worked.has(knownOn(to))) pack.news.push(words('news.cage_barred'));
			else if (up().some((e) => Side[e] === 'foe' && (inside(Enemy[e].at) || between(Enemy[e].at)))) pack.news.push(words('news.cage_company'));
			else if (!game.cage) goes(to);
			else if (game.cage.now?.step === 'open' && game.cage.now.floor === level) game.cage.pull(leverOf(shaft!, level, to));
			// The one all share is elsewhere: it has to come first.
			else {
				calls();
				pack.news.push(words('news.cage_stirs'));
			}
		});
	}

	function calls(): void {
		if (game.cage) game.cage.pull(callOf(warren.shaft!, level));
		else ride.call();
	}

	function goes(to: number): void {
		ride.go(level, to);
		warren.next = middle(warren.shaft!, to);
	}

	/** Has it do as the zone has it do. Returns false when it is elsewhere. */
	function told(now: Told, dt: number): boolean {
		// It was called here before the zone was there to hear of it.
		if (shows === null && ride.step === 'called') calls();
		const target = now.step === 'comes' || now.step === 'goes' ? now.to : now.floor;
		shows = shows === null ? target : shows + Math.max(-dt / TURNS, Math.min(dt / TURNS, target - shows));
		const stays = heed(ride, now, level, inside(feet));
		if (!ride.goes) warren.next = ride.step === 'shuts' && inside(feet) ? middle(warren.shaft!, ride.to) : null;
		return stays;
	}

	function over(): void {
		const by = new Vector3((ride.to - level) * APART * SPAN, 0, 0);
		const from = level;
		bring(game, (at) => inside(at, from), by, () => null);
		// They were put in their places for this frame already.
		for (const at of game.fellows) if (inside(at, from)) at.add(by);
		game.crossed = true;
		level = ride.to;
		warren.next = null;
		pack.news.push(words(FLOORS[level].name));
	}

	return (dt) => {
		const { shaft } = warren;
		if (!shaft) return;
		const now = levelOf(Math.floor(feet.x / SPAN));
		if (now !== level) {
			// They went some other way.
			leave();
			level = now;
		}
		const m = middle(shaft, level);
		const doors = doorsOf(shaft, level);
		if (Math.hypot(feet.x - m.x, feet.z - m.z) > SIGHT + 8) {
			if (ride.step !== 'away') leave();
			warren.moving.delete(doors);
			if (seen) seen.all.visible = false;
			return;
		}
		// Whoever dies on the way wakes up elsewhere, and it goes on without them.
		if (ride.goes && !inside(feet)) leave();
		levers();
		// Nobody is ever shut in.
		if (ride.step === 'away' && inside(feet)) ride.step = 'opens';
		const all = game.cage?.now ?? null;
		const stays = !all || told(all, dt);
		if (!all) shows = null;
		if (!stays && ride.step !== 'away') ride.parts(dt);
		const clear = () => !between(feet) && !up().some((e) => between(Enemy[e].at));
		const come = stays ? ride.update(dt, () => (all ? all.step !== 'held' : clear()), () => game.chambers.whole(middle(shaft, ride.to)), () => all?.step === 'shuts') : null;
		if (come === 'shut') {
			if (inside(feet)) {
				gather();
				game.stops = [level, ride.to];
				warren.next = middle(shaft, ride.to);
			}
			else leave();
		} else if (come === 'over') over();
		// Others in it may be a little later than the player.
		const late = all?.step === 'goes' && all.to === level;
		if (ride.step === 'away' || (ride.step === 'still' && !late)) game.stops = null;
		lent = ride.step !== 'away' && (lent || !!all);
		if (ride.open === 1 && (!lent || inside(feet))) warren.worked.add(knownOn(level));
		const here = doorsOf(shaft, level);
		if (ride.open) warren.moving.set(here, ride.open);
		else warren.moving.delete(here);
		show(middle(shaft, level));
		const pin = dialOf(stationOf(shaft, level));
		seen!.hand.position.copy(pin).sub(seen!.all.position);
		seen!.hand.rotation.z = -points(shows ?? rests + (level - rests) * ride.comes, FLOORS.length);
		seen!.shaft.position.y = ride.sunk;
		seen!.leaves.forEach((leaf, i) => leaf.position.set(LEAF.x + (i ? -1 : 1) * ride.open * LEAF.goes, 0, LEAF.z));
	};
}
