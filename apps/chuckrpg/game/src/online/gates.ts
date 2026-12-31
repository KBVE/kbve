import type { Prop } from '../props';
import type { Warren } from '../warren';
import type { Zone } from './zone';

/** The barrows' doors, which stand the same for everyone in the valley. */
export class Gates {
	/** How each stood when this page and the zone last agreed. What has changed since was done here, if only while away in a barrow. */
	private readonly was: number[];

	constructor(
		private readonly gates: readonly Prop[],
		private readonly warren: Pick<Warren, 'swung' | 'swing'>,
		private readonly zone: Pick<Zone, 'gate' | 'swung'>,
		private readonly send: (frame: Uint8Array) => void,
	) {
		this.was = gates.map(() => 0);
	}

	/** Tells the zone of those moved here. */
	tell(): void {
		this.gates.forEach((g, i) => {
			const now = this.warren.swung(g);
			if (now === this.was[i]) return;
			this.was[i] = now;
			this.send(this.zone.gate(i, now));
		});
	}

	/** Moves those the zone tells of, once it has been told of any moved here. */
	hear(): void {
		this.tell();
		this.gates.forEach((g, i) => {
			const now = this.zone.swung(i);
			if (now === this.was[i]) return;
			this.was[i] = now;
			this.warren.swing(g, now);
		});
	}
}
