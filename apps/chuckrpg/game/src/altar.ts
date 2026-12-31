import type { Talk } from './keeper';
import type { Paid } from './save';
import type { Own } from './tally';
import { words } from './words';

/** What an altar below takes for the way out, in coins, and what the zone knows such a deed by. */
export const FEE = 50;
export const ALTAR = 'altar';
/** For how long after a blow or a hurt the page takes someone to be in a fight, in seconds: the zone's `FIGHTS`, and a little for the way there. */
export const FIGHTS = 6.5;

const says = (line: string, choices: Talk['choices'] = []): Talk => ({ name: words('chart.altar'), line, choices: [...choices, ['E', words('talk.altar.stay')]] });

/** What an altar has to say about the way out to someone with so many coins, or who has `paid` for it already. */
export const offer = (purse: number, paid = false): Talk =>
	paid ? says(words('talk.altar.owed'), [['1', words('talk.altar.go')]]) : purse < FEE ? says(words('talk.altar.poor', { count: FEE, purse })) : says(words('talk.altar.offer', { count: FEE }), [['1', words('talk.altar.pay', { count: FEE })]]);
export const soon = (): Talk => says(words('talk.altar.soon'));
export const waits = (): Talk => says(words('talk.altar.waits'));

/** A way out that was paid for, until the zone has said whether they may go: then the coins are gone on its disk, or are back. */
export class Due {
	paid: Pick<Paid, 'page' | 'seq'> | null = null;
	/** What the zone said, or null. */
	lets: boolean | null = null;
	/** Whether the way out is still theirs, who had left by themselves when the zone let them go. */
	owed = false;
	/** Whether a sheet came on this line, and what this line said of the deed. */
	private sure = false;
	private ack = 0;
	private kept = 0;

	/** Goes on from a save. */
	begins(paid: Paid | undefined): void {
		this.clears();
		if (!paid) return;
		this.pays(paid.page, paid.seq);
		this.owed = !!paid.owed;
	}

	pays(page: number, seq: number): void {
		[this.paid, this.lets, this.ack, this.kept] = [{ page, seq }, null, 0, 0];
	}

	clears(): void {
		[this.paid, this.lets, this.owed] = [null, null, false];
	}

	/** Keeps the way out for another time. */
	owes(): void {
		[this.lets, this.owed] = [null, true];
	}

	/** There is another line. */
	line(): void {
		[this.sure, this.ack, this.kept] = [false, 0, 0];
	}

	/** Hears an answer of the zone's, which names a refused way out anew on each line. `sent` is whether the zone is told of the deed until it has an answer. */
	hears({ page, ack, refused, kept, sheet }: Pick<Own, 'page' | 'ack' | 'refused' | 'kept' | 'sheet'>, sent: (paid: { page: number; seq: number }) => boolean): void {
		if (sheet) this.sure = true;
		const { paid } = this;
		if (!paid || this.lets !== null || this.owed) return;
		if (page === paid.page) {
			if (refused.includes(paid.seq)) return void (this.lets = false);
			[this.ack, this.kept] = [ack, kept];
		}
		if (!this.sure) return;
		if (this.kept >= paid.seq) this.lets = true;
		else if (this.ack < paid.seq && !sent(paid)) this.clears();
	}
}
