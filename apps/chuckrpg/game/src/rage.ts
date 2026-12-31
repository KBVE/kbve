/** What a blow that lands adds, and all of the player's health taken at once, as shares of the whole. */
const LANDED = 0.07;
const TAKEN = 1.6;
/** How long it stays when nothing happens, in seconds, and how much of it goes each second after that. */
const HOLDS = 6;
const GOES = 0.05;

/** The player's rage, 0 to 1: it comes of fighting, and all of it is spent at once. */
export class Rage {
	now = 0;
	private calm = 0;
	/** How long what was spent burns, and still does, in seconds. */
	private lasts = 0;
	private burns = 0;

	get full(): boolean {
		return this.now >= 1 && this.burns <= 0;
	}

	/** Adds so much. Returns whether that made it full. */
	adds(much: number): boolean {
		if (this.burns > 0 || much <= 0) return false;
		this.calm = 0;
		const was = this.now;
		this.now = Math.min(1, was + much);
		return was < 1 && this.now === 1;
	}

	lands(): boolean {
		return this.adds(LANDED);
	}

	/** So much harm was done to one who has `most` health. */
	smarts(harm: number, most: number): boolean {
		return this.adds((harm / most) * TAKEN);
	}

	/** Spends all of it over `lasts` seconds. */
	spends(lasts: number): void {
		[this.lasts, this.burns] = [lasts, lasts];
	}

	ends(): void {
		this.now = this.burns = this.calm = 0;
	}

	update(dt: number): void {
		if (this.burns > 0) {
			this.burns = Math.max(0, this.burns - dt);
			this.now = this.burns / this.lasts;
		} else if ((this.calm += dt) > HOLDS) this.now = Math.max(0, this.now - GOES * dt);
	}
}
