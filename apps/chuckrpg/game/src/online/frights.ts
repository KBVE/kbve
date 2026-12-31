import type { Scene } from 'three';
import { Body, Enemy, Folk, type Game } from '../game';
import { footing } from '../valley';
import { Fellow } from './fellow';
import { Track, type Seen } from './track';
import { Turn } from './turn';

/** How the zone names those of the village, before their place in `FOLK`, and their kind. */
const NAMED = 'folk ';
export const KIND = 'villager';

type By = 'own' | 'other' | null;

interface Known {
	turn: Turn;
	/** The body that follows its track, while another page moves it. */
	of: Fellow | null;
	/** Their blows as others count them, and as the body here had them. */
	blows: number;
	struck: number;
}

/** Those of the village who run from foes or fight them. As with foes the page of the nearest player moves each, and the rest follow it. */
export class Frights {
	private readonly tracks = new Map<number, { track: Track; seen: Seen; by: By }>();
	private readonly here = new Map<number, Known>();
	private now = 0;
	private real = 0;

	constructor(
		private readonly game: Game,
		private readonly scene: Pick<Scene, 'add'>,
	) {}

	/** Takes in all those a snapshot has. */
	hear(tick: number, all: readonly { id: string; seen: Seen; by: By }[]): void {
		const there = new Set<number>();
		for (const { id, seen, by } of all) {
			const n = Number(id.slice(NAMED.length));
			const track = this.tracks.get(n)?.track ?? new Track();
			track.hear(tick, seen);
			this.tracks.set(n, { track, seen, by });
			there.add(n);
		}
		for (const n of this.tracks.keys()) if (!there.has(n)) this.tracks.delete(n);
	}

	/** Whether another page moves one, so that they neither think nor strike here. */
	follows(e: number): boolean {
		return !!this.here.get(e)?.of;
	}

	/** One frame. `folk` are all of the village, in the order of `FOLK`, and `far` how far off this player and the nearest other are. */
	run(dt: number, now: number, folk: readonly number[], far: (at: { x: number; z: number }) => [own: number, other: number]): void {
		[this.now, this.real] = [now, dt];
		folk.forEach((e, n) => {
			const foe = Enemy[e];
			const at = this.tracks.get(n);
			if (!foe || foe.fallen || this.game.astride.has(e) || (!at && !Folk[e].fear)) {
				this.lose(e);
				this.here.delete(e);
				return;
			}
			const known = this.here.get(e) ?? { turn: new Turn(), of: null, blows: 0, struck: foe.struck };
			this.here.set(e, known);
			const mine = known.turn.take(dt, at?.by ?? null, ...far(foe.at));
			if (!mine && at?.by === 'other') known.of ??= new Fellow(this.game, this.scene, `${NAMED}${n}`, '', at.seen, { kind: foe.kind, gone: foe.gone, worn: [], held: '' }, () => {}, false, { who: { id: `${NAMED}${n}`, kind: foe.kind, at: foe.at, yaw: 0, gone: 0 }, foe, body: Body[e], outline: null! });
			else if (known.of) {
				Object.assign(known, { blows: at?.seen.blows ?? known.blows, struck: foe.struck });
				this.lose(e);
			}
		});
	}

	/** Moves one as whoever has them tells, and returns whether they fight or run; null if nobody else has them. */
	moves(e: number, n: number): 'fights' | 'runs' | null {
		const known = this.here.get(e);
		const at = this.tracks.get(n);
		if (!known?.of || !at) return null;
		Enemy[e].stow(at.seen.sheathed);
		known.of.update(this.real, at.track.at(this.now), [this.game.stage.camera.position, ...this.game.eyes]);
		return at.seen.sheathed ? 'runs' : 'fights';
	}

	/** Those this page moves, as `ZoneClient.lead` is told of them. */
	told(folk: readonly number[]): { name: string; at: number[] }[] {
		return folk.flatMap((e, n) => {
			const [known, foe, fear] = [this.here.get(e), Enemy[e], Folk[e].fear];
			if (!known?.turn.mine || !foe || foe.fallen || !fear) return [];
			known.blows += Math.max(0, foe.struck - known.struck);
			known.struck = foe.struck;
			return [{ name: `${NAMED}${n}\t${KIND}`, at: [foe.at.x, foe.at.y, foe.at.z, foe.figure.rotation.y, 0, known.blows, foe.step, Number(fear.fights), 0, 0, 0, 0] }];
		});
	}

	/** Has one stand on their own feet here again. */
	private lose(e: number): void {
		const known = this.here.get(e);
		if (!known?.of) return;
		known.of = null;
		if (!Enemy[e]) return;
		Enemy[e].level = footing;
		Enemy[e].glances = false;
	}

	clear(): void {
		for (const e of this.here.keys()) this.lose(e);
		this.here.clear();
		this.tracks.clear();
	}
}
