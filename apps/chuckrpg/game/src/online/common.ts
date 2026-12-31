import { allows, apply, none, type Ask, type Change, type Ledger } from '../ledger';
import type { Claimed, Arbiter } from '../claims';
import type { Ref } from '../pack';
import type { Zone } from './zone';

/** A line of `ZoneClient.things` that tells of a change, or null for one that makes no sense. */
export function change(line: string): Change | null {
	const [what, house, a, slot, ref] = line.split('\t');
	if (what === 'anew') return { reset: none() };
	if (what === 'take') return { house, take: Number(a) };
	if (what === 'back') return { house, back: Number(a) };
	if (what === 'put') return { house, put: { into: Number(a), slot: Number(slot), ref: ref as Ref } };
	return null;
}

/** What is in the houses as the zone has it, which everyone in the valley shares. */
export class Common implements Ledger, Arbiter {
	readonly diff = none();
	private readonly news: Change[] = [];
	private told: { no: number; made: boolean }[] = [];
	private readonly waits = new Set<number>();
	private readonly claims = new Map<number, (how: Claimed) => void>();
	private next = 1;

	constructor(
		private readonly zone: Pick<Zone, 'take' | 'put' | 'things'>,
		private readonly send: (frame: Uint8Array) => void,
	) {}

	ask(ask: Ask): number {
		const no = this.next++;
		this.waits.add(no);
		this.send('take' in ask ? this.zone.take(no, ask.house, ask.take) : this.zone.put(no, ask.house, ask.put.into, ask.put.slot, ask.put.ref));
		return no;
	}

	/** Claims what is known by its name alone, not as one of a house's things. */
	claim(id: string, done: (how: Claimed) => void): void {
		const no = this.next++;
		this.claims.set(no, done);
		this.send(this.zone.take(no, id, 0));
	}

	/** The line is gone. What has no answer is not the player's, whoever else's it may be by now. */
	parts(): void {
		const open = [...this.claims.values()];
		this.claims.clear();
		for (const done of open) done('apart');
	}

	/** Takes in what the zone has told. */
	hear(): void {
		for (const line of this.zone.things()) {
			const [what, no] = line.split('\t');
			if (what === 'yes' || what === 'no') {
				const done = this.claims.get(Number(no));
				this.claims.delete(Number(no));
				done?.(what === 'yes' ? 'made' : 'taken');
				if (this.waits.delete(Number(no))) this.told.push({ no: Number(no), made: what === 'yes' });
				continue;
			}
			const made = change(line);
			if (!made || !allows(this.diff, made)) continue;
			apply(this.diff, made);
			this.news.push(made);
		}
	}

	answers(): { no: number; made: boolean }[] {
		return this.told.splice(0);
	}

	heard(): Change[] {
		return this.news.splice(0);
	}
}
