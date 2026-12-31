/** What the player spends and gets back over time: energy for running and jumping, mana for magic. */
export class Store {
	now: number;
	/** Seconds since any was spent. */
	private since = Infinity;

	/** The most it holds. */
	most: number;

	constructor(
		private readonly bare: number,
		/** How much comes back a second, once `waits` seconds have gone by without any spent. */
		private readonly back: number,
		private readonly waits: number,
	) {
		this.now = this.most = bare;
	}

	/** Has it hold so much more than it does of itself. */
	bolster(more: number): void {
		this.most = this.bare + more;
		this.now = Math.min(this.now, this.most);
	}

	/** Takes up to `much`, and returns whether there was any to take. */
	spend(much: number): boolean {
		if (much <= 0) return true;
		this.since = 0;
		if (this.now <= 0) return false;
		this.now = Math.max(0, this.now - much);
		return true;
	}

	/** Gives back up to `much`, and returns whether any was missing. */
	fill(much: number): boolean {
		if (much <= 0 || this.now >= this.most) return false;
		this.now = Math.min(this.most, this.now + much);
		return true;
	}

	update(dt: number): void {
		this.since += dt;
		if (this.since >= this.waits) this.now = Math.min(this.most, this.now + this.back * dt);
	}
}
