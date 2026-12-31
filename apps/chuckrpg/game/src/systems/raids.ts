import { Vector3, type Scene } from 'three';
import type { Spot } from '../dungeon';
import { GIRTH } from '../foe';
import { Enemy, Hunts, In, foes, type Game, type System } from '../game';
import { LEAVES, SIGHT, type Dweller } from '../haunts';
import { ahead, clear, clearance, seekPath } from '../horse';
import { TAKES } from '../online/foes';
import { joins } from '../online/online';
import { Round } from '../search';
import { lost } from '../sever';
import { HOME, bound, due, musters, raids as raider } from '../raid';
import { ground } from '../valley';
import { words } from '../words';
import { arm, dwells, home, remove, send } from './foes';

/** How fast they go along the road, and for whoever struck them from afar, in metres a second, for how long, in seconds, and how near is there, in metres. */
const WALKS = 1.9;
const RUNS = 3.4;
const SEEKS = 12;
const THERE = 2.5;
/** How often a way round is looked for again, in seconds. */
const REROUTES = 1;

/** For how long the shared valley is waited for, in seconds. */
const JOINS = 10;

/** One on the road: with a body once the player is near enough to see it. */
interface Marcher {
	who: Dweller;
	aside: number;
	e: number | null;
	hits: number;
	after: { to: Spot; left: number } | null;
	round: Round;
}

/** Raids for a player who has the valley to themself; where it is shared the zone sets them out. */
export function raids(game: Game, scene: Scene): System {
	const { feet, marches } = game;
	const night = () => Math.floor(game.hours / 24);
	/** The last night there was one. Whatever a save was left in the middle of is over. */
	let had = due(game.hours) ? night() : -1;
	let all: Marcher[] = [];
	const far = (at: Spot) => Math.hypot(at.x - feet.x, at.z - feet.z);

	function setOut(): void {
		if (had === night() || !due(game.hours)) return;
		const from = musters(feet);
		if (!from) return;
		had = night();
		// Any of the last raid who are still about were left standing while the player was away.
		for (const m of all) if (m.e !== null && Enemy[m.e] && home(m.e) === m.who.id && In[m.e] === 'valley') remove(game, m.e);
		marches.clear();
		all = from.map(({ x, z, aside }, n) => ({ who: { id: `raid ${had} ${n}`, kind: 'bandit', at: { x, z }, yaw: 0, gone: 0 }, aside, e: null, hits: 0, after: null, round: new Round(seekPath, REROUTES) }));
	}

	let warned = -1;
	let waited = 0;
	function appear(m: Marcher): void {
		const e = dwells(game, m.who);
		send(game, e, game.stage.world, scene, 'valley');
		const foe = Enemy[e];
		foe.at.set(m.who.at.x, ground(m.who.at), m.who.at.z);
		if (!lost(m.who.gone, 'hand_r')) arm(game, foe);
		if (warned !== had) game.pack.news.push(words('news.raid'));
		warned = had;
		[m.e, m.hits] = [e, foe.hits];
	}

	/** Where to head for `to`: straight at it, or along a way round. */
	function steer(m: Marcher, at: Spot, to: Spot, dt: number): Spot {
		if (clear(at, to)) {
			m.round.drop();
			return to;
		}
		m.round.look(at, to, dt);
		const { way } = m.round;
		// Unseen it has no walls to stop it, and stands until it knows its way.
		if (!way) return m.e === null ? at : to;
		while (way.length && Math.hypot(way[0].x - at.x, way[0].z - at.z) < 0.1) way.shift();
		return way.length ? ahead(at, way) : to;
	}

	/** Has one go on along the road, or for whoever struck it. Returns whether it has got home. */
	function march(m: Marcher, dt: number): boolean {
		const foe = m.e === null ? null : Enemy[m.e];
		const at = foe?.at ?? m.who.at;
		if (foe && foe.hits !== m.hits) {
			m.hits = foe.hits;
			const { x, z } = foe.by === null ? feet : (Enemy[foe.by]?.at ?? feet);
			m.after = { to: { x, z }, left: SEEKS };
		}
		if (m.after && ((m.after.left -= dt) <= 0 || Math.hypot(m.after.to.x - at.x, m.after.to.z - at.z) < THERE)) m.after = null;
		const along = m.after ? null : bound(at, game.hours);
		const goal = m.after?.to ?? (along && { x: along.x + m.aside, z: along.z });
		foe?.raise(null);
		if (!goal) {
			foe?.walk(null, 0);
			const hour = game.hours % 24;
			return hour >= HOME[0] && hour < HOME[1];
		}
		const to = steer(m, at, goal, dt);
		const way = new Vector3(to.x - at.x, 0, to.z - at.z);
		const left = way.length();
		if (left > 1e-3) way.divideScalar(left);
		const pace = m.after ? RUNS : WALKS;
		if (foe) foe.walk(way, pace);
		else {
			at.x += way.x * Math.min(left, pace * dt);
			at.z += way.z * Math.min(left, pace * dt);
			m.who.yaw = Math.atan2(way.x, way.z);
		}
		return false;
	}

	return (dt) => {
		// From the zone's welcome on, which is before `game.host` is set.
		if (game.arbiter) {
			had = night();
			all = [];
			return marches.clear();
		}
		// The zone may yet be there in a moment, with raiders of its own.
		if (joins() && waited < JOINS) waited += dt;
		else setOut();
		for (const e of foes(game)) if (raider(home(e)) && Enemy[e].fallen && far(Enemy[e].at) > LEAVES && !game.gore.near(Enemy[e], feet, LEAVES)) remove(game, e);
		let made = false;
		for (const m of [...all]) {
			const gone = m.e !== null && (!Enemy[m.e] || home(m.e) !== m.who.id || !!Enemy[m.e].fallen);
			if (gone) {
				marches.delete(m.e!);
				all.splice(all.indexOf(m), 1);
				continue;
			}
			// One who went after the player through a doorway is nowhere on the road.
			if (m.e !== null && In[m.e] !== 'valley') {
				marches.delete(m.e);
				continue;
			}
			const off = far(m.e === null ? m.who.at : Enemy[m.e].at);
			if (m.e === null && !made && off < SIGHT && clearance(m.who.at) > GIRTH) {
				appear(m);
				made = true;
			} else if (m.e !== null && off > LEAVES && !Hunts[m.e]) {
				marches.delete(m.e);
				[m.who, m.e] = [remove(game, m.e), null];
			}
			if (m.e !== null && off <= TAKES[Number(!marches.has(m.e))]) {
				marches.delete(m.e);
				[m.hits, m.after] = [Enemy[m.e].hits, null];
				continue;
			}
			if (m.e !== null) marches.add(m.e);
			if (!dt || !march(m, dt)) continue;
			if (m.e !== null) {
				marches.delete(m.e);
				remove(game, m.e);
			}
			all.splice(all.indexOf(m), 1);
		}
	};
}
