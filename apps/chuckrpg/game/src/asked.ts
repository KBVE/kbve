/** What was asked of the zone's houses and has no answer yet. */
import { catalogue } from './catalogue';
import { putId, type Ask, type Diff, type Ledger } from './ledger';
import type { Pack, Ref } from './pack';
import { lays, tally } from './tally';

/** What was asked, and what is taken or put by that. */
export interface Asking {
	change: Ask;
	ref: Ref;
}

const idOf = ({ change }: Asking): string => `${change.house} ${'take' in change ? change.take : putId(change.put)}`;

/** Whether houses that are told of anew have it done: what was to be taken is not there, or what was put down is. */
function done({ taken, placed }: Diff, { change, ref }: Asking): boolean {
	const there = placed[change.house] ?? [];
	if ('put' in change) return there.some((p) => putId(p) === putId(change.put) && p.ref === ref);
	// What was put down leaves nothing behind when it is taken.
	return catalogue().get(change.house)?.things.has(change.take) ? (taken[change.house] ?? []).includes(change.take) : !there.some((p) => putId(p) === change.take);
}

/** Moves things between the pack and the houses. What is put down leaves the pack as it is asked, and what is taken comes in with the answer. */
export class Asked {
	private readonly open = new Map<number, Asking>();
	/** What the tally waits for, which sees to it itself however long that takes. */
	private readonly told = new Set<string>();
	/** Food put down that has no answer yet, so that no more is put than there is. */
	readonly aside = new Map<Ref, number>();

	/** `lost` is what an earlier line, or an earlier page, never had an answer to. */
	constructor(
		private readonly pack: Pack,
		private lost: Asking[] = [],
	) {}

	/** What is to be kept with the save. */
	get kept(): Asking[] {
		return structuredClone([...this.lost, ...this.open.values()]);
	}

	ask(ledger: Ledger, change: Ask, ref: Ref): void {
		const one = { change, ref };
		const id = idOf(one);
		if (this.told.has(id) || [...this.open.values()].some((o) => idOf(o) === id)) return;
		if (tally.counts) {
			const puts = 'put' in change;
			const asks = tally.shelves(change, ref, () => {
				this.told.delete(id);
				if (puts) this.holds(ref, -1);
			});
			if (!asks) return;
			this.told.add(id);
			if (puts) this.holds(ref, 1);
			return;
		}
		if ('put' in change) {
			if (!lays(() => this.pack.take(ref))) return;
			this.holds(ref, 1);
		}
		this.open.set(ledger.ask(change), one);
	}

	hears(ledger: Ledger): void {
		for (const { no, made } of ledger.answers()) {
			const one = this.open.get(no);
			if (!one) continue;
			this.open.delete(no);
			if ('put' in one.change) this.holds(one.ref, -1);
			this.ends(one, made);
		}
	}

	/** The ledger that would have answered is gone. */
	parts(): void {
		this.lost.push(...this.open.values());
		this.open.clear();
		this.aside.clear();
	}

	/** Settles what had no answer by how the houses are, or with null has none of it done. */
	settles(diff: Diff | null): void {
		for (const one of this.lost.splice(0)) this.ends(one, diff !== null && done(diff, one));
	}

	private holds(ref: Ref, by: number): void {
		this.aside.set(ref, Math.max(0, (this.aside.get(ref) ?? 0) + by));
	}

	private ends({ change, ref }: Asking, made: boolean): void {
		if ('take' in change === made && this.pack.add(ref, 1)) this.pack.thrown.push({ ref, count: 1 });
	}
}
