/** How much nearer another has to be before a foe is left to them, in metres, and how long it is kept at least, in seconds. */
const NEARER = 2;
const KEEPS = 1.5;
/** How long one whom nobody moves waits for whoever is nearest, in seconds. */
const WAITS = 1;

/** Whether this page moves a foe, or follows whoever does. */
export class Turn {
	mine = false;
	/** For how long it has been as it is, and for how long nobody has moved it, in seconds. */
	private since = 0;
	private free = 0;

	/** Lets go of it. */
	leave(): boolean {
		if (this.mine) this.since = 0;
		return (this.mine = false);
	}

	/** `by` is whose page moves it: this one's, another's, or nobody's; `own` and `other` are how far off this player and the nearest other are. */
	take(dt: number, by: 'own' | 'other' | null, own: number, other: number): boolean {
		this.since += dt;
		this.free = by === null ? this.free + dt : 0;
		const was = this.mine;
		if (by === 'other') this.mine = false;
		else if (this.mine) this.mine = !(other < own - NEARER && this.since > KEEPS);
		else if (by === null) this.mine = own <= other || this.free > WAITS;
		if (was !== this.mine) this.since = 0;
		return this.mine;
	}
}
