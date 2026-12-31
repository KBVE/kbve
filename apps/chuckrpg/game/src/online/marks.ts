import { type Mark, type MarkKind, type Warren } from '../warren';
import { CAGE, type Cage } from './cage';
import { PICK, VEIN } from '../claims';
import { ZoneMarkKind } from '../rows';
import { tally } from '../tally';
import type { Zone } from './zone';

const KINDS = new Map<number, MarkKind>(Object.entries(ZoneMarkKind).flatMap(([kind, no]) => (kind === 'unspecified' ? [] : [[no, kind as MarkKind]])));
/** How many are told of at once: the zone takes so many a tick. */
const MOST = 4;

const key = ({ kind, id }: Pick<Mark, 'kind' | 'id'>) => `${ZoneMarkKind[kind]} ${id}`;
const parted = (key: string) => ({ no: Number(key[0]), id: key.slice(2) });

/** What is not as it was laid out in the dungeon, which is the same for all who are in it. */
export class Marks {
	/** What this page and the zone last agreed on, by kind and id. What is otherwise was done here. */
	private readonly was: Map<string, number>;

	constructor(
		private readonly warren: Pick<Warren, 'marks' | 'mark'>,
		private readonly zone: Pick<Zone, 'mark' | 'marks'>,
		private readonly send: (frame: Uint8Array) => void,
		/** What a save had, which the zone may know better by now. */
		had: Mark[] = [],
		private readonly cage: Pick<Cage, 'hear'> | null = null,
	) {
		this.was = new Map(had.map((m) => [key(m), m.value]));
	}

	private get now(): Map<string, Mark> {
		return new Map(this.warren.marks().map((m) => [key(m), m]));
	}

	/** Tells the zone of what was done here. */
	tell(): void {
		const { now, was } = this;
		let left = MOST;
		const say = (of: string, value: number, at?: Mark['at']) => {
			if (value) was.set(of, value);
			else was.delete(of);
			left--;
			const { no, id } = parted(of);
			this.send(this.zone.mark(id, no, value, Float32Array.from(at ? [at.x, at.y, at.z] : [])));
		};
		for (const [of, { value, at }] of now) if (left > 0 && was.get(of) !== value) say(of, value, at);
		for (const of of [...was.keys()]) if (left > 0 && !now.has(of)) say(of, 0);
	}

	/** Has the dungeon as the zone tells of it, but for what was done here that it has yet to be told of. */
	hear(): void {
		const lines = this.zone.marks();
		if (!lines.length) return;
		const { now, was } = this;
		const done = new Set([...now.keys(), ...was.keys()].filter((of) => now.get(of)?.value !== was.get(of)));
		const make = (of: string, value: number, at?: Mark['at']) => {
			const { no, id } = parted(of);
			const kind = KINDS.get(no);
			if (!kind) return;
			// The warren only sees it mended where it is laid out.
			if ((kind === 'blows' || kind === 'worked') && !value) tally.renews('prop', id.split(',', 2).join());
			if (value) was.set(of, value);
			else was.delete(of);
			// Blows add up, so the most there were is what there are.
			if (!done.has(of) || (kind === 'blows' && value > (now.get(of)?.value ?? 0))) this.warren.mark({ kind, id, value, ...(at && { at }) });
		};
		const anew = lines.includes('anew') ? new Set(was.keys()) : null;
		for (const line of lines) {
			if (line === 'anew') continue;
			const [no, value, id, x, y, z] = line.split('\t');
			if (id === CAGE) {
				this.cage?.hear(Number(value));
				continue;
			}
			if (id.startsWith(VEIN) || id.startsWith(PICK)) continue;
			const of = `${no} ${id}`;
			anew?.delete(of);
			make(of, Number(value), x === undefined ? undefined : { x: Number(x), y: Number(y), z: Number(z) });
		}
		for (const of of anew ?? []) make(of, 0);
	}
}
