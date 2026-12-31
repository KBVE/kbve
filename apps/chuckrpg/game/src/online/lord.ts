import { Vector3 } from 'three';
import { DOES, type Beast, type Led, type Left } from '../beast';
import type { Game } from '../game';
import { npcdb } from '../rows';
import { SHARED } from '../save';
import { maim, type Fate } from './foes';
import { Track, type Seen } from './track';
import { Turn } from './turn';
import { HZ } from './zone';

export const LORD = 'bone-triceratops';
const NAMED = 'beast ';
/** How long the zone may have one alive that lies dead here before it is made anew, in seconds. */
const STRAYS = 3;
/** For how long after it was given up here what is told of it may be older than what was seen here, in seconds. */
const STALE = 1;

/** The hall of the beast an id is of, if it is of one. */
export const hallOf = (id: string): string | null => (id.startsWith(NAMED) ? id.slice(NAMED.length) : null);

/** The beast of the great hall the player is by, the same for all: the nearest player's page has it think, and each page judges what it does to its own player and those with them. What became of every beast is kept in `game.lairs`. */
export class Lord {
	/** Goes up when the one that is here is not the zone's any more. */
	era = 0;
	/** Where the other players are, for it to go for. */
	others: readonly { x: number; z: number }[] = [];
	/** What the zone last said of each. */
	private readonly fates = new Map<string, { health: number; dead: boolean }>();
	/** Stands in for the lairs of a dungeon that is the player's own, which the zone knows nothing of. */
	private readonly aside = new Map<string, Left>();
	private readonly tracks = new Map<string, { track: Track; seen: Seen; by: 'own' | 'other' | null }>();
	private here: { hall: string; beast: Beast; e: number; turn: Turn; strays: number; since: number } | null = null;
	private now = 0;

	constructor(
		private readonly game: Pick<Game, 'lairs' | 'seed'>,
		private readonly blow: (id: string, harm: number, gone: number, way: Vector3, dazes: number) => void,
		private readonly cuts: (e: number, gone: number) => void = (e, gone) => maim(game as Game, e, gone),
	) {}

	private get lairs(): Map<string, Left> {
		return this.game.seed === SHARED ? this.game.lairs : this.aside;
	}

	/** Takes in a snapshot. */
	hear(tick: number, all: readonly { id: string; seen: Seen; by: 'own' | 'other' | null }[]): void {
		const there = new Set<string>();
		for (const { id, seen, by } of all) {
			const hall = hallOf(id)!;
			const track = this.tracks.get(hall)?.track ?? new Track();
			track.hear(tick, seen);
			this.tracks.set(hall, { track, seen, by });
			there.add(hall);
		}
		for (const hall of this.tracks.keys()) if (!there.has(hall)) this.tracks.delete(hall);
	}

	/** Joined anew: what this page had of them is not so here. */
	anew(): void {
		this.lairs.clear();
		this.fates.clear();
		this.tracks.clear();
		this.era++;
	}

	fated(hall: string, { gone, health, dead }: Pick<Fate, 'gone' | 'health' | 'dead'>): void {
		const was = this.lairs.get(hall);
		const seen = this.tracks.get(hall)?.seen;
		this.fates.set(hall, { health: health[0], dead });
		const [, x, z, yaw] = health;
		const at = dead ? { x, z } : seen ? { x: seen.x, z: seen.z } : was?.at;
		this.lairs.set(hall, { ...was, at, yaw: dead ? yaw : (seen?.yaw ?? was?.yaw ?? 0), gone, health: health[0], dead });
		if (this.here?.hall !== hall) return;
		const { beast, e } = this.here;
		this.quietly(() => {
			beast.heed(health[0], dead);
			this.cuts(e, gone);
		});
	}

	forgotten(hall: string): void {
		this.lairs.delete(hall);
		this.fates.delete(hall);
	}

	/** Shows another player's blow. */
	struck(hall: string, way: Vector3, dazes: number): void {
		if (this.here?.hall !== hall) return;
		const { beast, turn } = this.here;
		if (way.lengthSq() > 1e-6) this.quietly(() => beast.hit(way));
		if (dazes && turn.mine) beast.kneels();
	}

	private quietly(what: () => void): void {
		const { beast } = this.here!;
		const { told } = beast;
		beast.told = null;
		what();
		beast.told = told;
	}

	/** Where the one of a hall is now, if anyone moves it. */
	at(hall: string): Seen | null {
		return this.tracks.get(hall)?.seen ?? null;
	}

	/** There is one here from now on. */
	meets(hall: string, beast: Beast, e: number): void {
		this.here = { hall, beast, e, turn: new Turn(), strays: 0, since: STALE };
		beast.told = (harm, gone, way, dazes) => this.blow(NAMED + hall, harm, gone, way, dazes);
	}

	parts(): void {
		if (this.here) this.here.beast.told = null;
		this.here = null;
	}

	/** One frame: `far` gives how far off this player and the nearest other are. */
	run(dt: number, now: number, others: Lord['others'], far: (at: Vector3) => [own: number, other: number]): void {
		[this.now, this.others] = [now, others];
		if (!this.here) return;
		const { beast, hall, turn } = this.here;
		const at = this.tracks.get(hall);
		this.here.strays = beast.fallen && at && !this.fates.get(hall)?.dead ? this.here.strays + dt : 0;
		if (this.here.strays > STRAYS) this.era++;
		const [own, other] = far(beast.at);
		// It is not handed over in the middle of a blow.
		const was = turn.mine;
		// Whoever is dead or looks at something else does not take it up.
		if (was || own < Infinity) turn.take(dt, at?.by ?? null, own, was && beast.busy && own < Infinity ? Infinity : other);
		this.here.since = was && !turn.mine ? 0 : this.here.since + dt;
		if (!turn.mine && !beast.fallen && !beast.awake) beast.lies(this.fates.get(hall)?.health ?? npcdb[LORD].stats.hp);
	}

	/** How another page moves the one here, or null for this page to. */
	led(): Led | null {
		if (!this.here || this.here.turn.mine) return null;
		const { beast, hall } = this.here;
		const at = this.tracks.get(hall);
		// Nobody tells of it for the moment, or not yet of what it did here last: it stays as it is.
		if (!at || (this.here.since < STALE && at.track.at(this.now).seen.blows < beast.began)) return { x: beast.at.x, z: beast.at.z, yaw: beast.yaw, speed: 0, began: beast.began, step: beast.step };
		const { seen, vx, vz } = at.track.at(this.now);
		return { x: seen.x, z: seen.z, yaw: seen.yaw, speed: Math.hypot(vx, vz) * HZ, began: seen.blows, step: Math.min(seen.step, DOES.length - 1) };
	}

	/** What `ZoneClient.lead` is told of the one here. */
	told(): { name: string; at: number[] }[] {
		if (!this.here?.turn.mine || this.here.beast.fallen) return [];
		const { beast, hall } = this.here;
		return [{ name: `${NAMED}${hall}\t${LORD}`, at: [beast.at.x, 0, beast.at.z, beast.yaw, Number(beast.awake), beast.began, beast.step, 0, 0, 0, 0, 1] }];
	}
}
