import { ease } from './craft';
import { Work, long } from './hide';
import { action, type Action } from './skill';

export const PANS = action('mining', 'pan-gravel');
/** Where the tarn has laid gravel down that is worth washing, and how long one takes to have more, in seconds. */
export const BARS: readonly { x: number; z: number }[] = [{ x: -59.9, z: -577.2 }, { x: -75.7, z: -576.7 }, { x: -83, z: -602.3 }];
export const REFILLS = PANS.regrow_seconds!;

/** How fast a pan has to go round to wash and how fast it slops over, in turns a second, how far from its middle the water has to be led, in metres, and for how long it may slop, in seconds. */
const ROUND = { low: 0.42, high: 1.25, more: 0.25 };
const FROM = 0.035;
const SLOPS = 0.35;
/** The end of the gauge, in turns a second, and how quickly that follows the hand, per second. */
const FULL = 1.8;
const FEELS = 5;

/** A pan of gravel: led round and round, not so slowly that nothing leaves it and not so fast that all does. */
export class Panning extends Work {
	/** How fast it goes round, in turns a second, and how far it is washed. */
	rate = 0;
	private washed = 0;
	private last: number | null = null;
	private over = 0;
	private readonly lasts: number;
	private readonly high: number;

	constructor(a: Action, level: number) {
		super();
		this.lasts = long(a, level);
		this.high = ROUND.high + ROUND.more * ease(a, level);
	}

	get done(): number {
		return this.washed;
	}

	/** Where the hand is and has to be, as shares of the gauge. */
	get heat(): number {
		return Math.min(1, this.rate / FULL);
	}
	get band(): { low: number; high: number } {
		return { low: ROUND.low / FULL, high: this.high / FULL };
	}

	/** `p` is where the water is led, from the middle of the pan, in metres, or null if it is let stand. Says so if it slopped over. */
	step(dt: number, p: { x: number; y: number } | null): 'slops' | null {
		if (this.finished || this.spoiled || !dt) return null;
		const at = p && Math.hypot(p.x, p.y) > FROM ? Math.atan2(p.y, p.x) : null;
		const by = at === null || this.last === null ? 0 : Math.atan2(Math.sin(at - this.last), Math.cos(at - this.last));
		this.last = at;
		this.rate += (Math.abs(by) / (Math.PI * 2) / dt - this.rate) * (1 - Math.exp(-dt * FEELS));
		if (this.rate > this.high) {
			this.over += dt;
			if (this.over < SLOPS) return null;
			[this.over, this.rate] = [0, ROUND.low];
			this.flaws++;
			return 'slops';
		}
		this.over = Math.max(0, this.over - dt);
		if (this.rate >= ROUND.low) this.washed = Math.min(1, this.washed + dt / this.lasts);
		return null;
	}
}
