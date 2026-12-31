import type { AnimationAction, AnimationClip, AnimationMixer } from 'three';

/** When in a blow the arm comes down, when it is straight ahead, when it is past, and when the next may follow, of the whole. */
export const COMES = 0.55;
export const LANDS = 0.65;
export const PAST = 0.75;
export const CHAIN = 0.9;
/** How high a blow that is jumped into goes, in metres: the clip's feet leave the floor, but its hips do not go up. */
const HOP = 0.2;
/** How high that is `k` of the way through the jump. */
export const hop = (k: number) => (k > 0 && k < 1 ? HOP * 4 * k * (1 - k) : 0);
/** How long after it the feet are on the floor again, in seconds. */
const SETTLES = 0.08;
/** When in picking something up the hand is at it. */
export const PICKS = 0.4;

/** A blow's clip, with the seconds in it at which the arm is furthest back, straight ahead, and past whoever it strikes. */
export interface Blow {
	clip: AnimationClip;
	back: number;
	lands: number;
	past: number;
	/** When in the clip both feet leave the floor and are back, in seconds, of one that is jumped into. */
	up?: [leaves: number, back: number];
	/** Whether it is struck with the left hand. */
	left?: boolean;
}

/** How a body fights: how it stands with a sword before someone, and its blows with one and without, each of which goes on from the one before. */
export interface Style {
	guard: AnimationClip;
	sword: Blow[];
	bare: Blow[];
	/** Drawing a bow and loosing it. */
	bow?: Blow;
	/** Its steps to every side but ahead, and how fast each goes, in metres a second. */
	steps?: Record<Aside, Gait>;
	/** How it goes when it hurries. */
	jog?: Gait;
	/** Kneeling to pick something up. */
	pick?: AnimationClip;
}

interface Gait {
	clip: AnimationClip;
	stride: number;
}

export type Aside = 'back' | 'left' | 'right';

/** The clips of bake/fights.mjs. */
export const style = (clip: (name: string) => AnimationClip): Style => ({
	guard: clip('guard'),
	sword: [
		{ clip: clip('sword_a'), back: 0.17, lands: 0.235, past: 0.3 },
		{ clip: clip('sword_b'), back: 0.18, lands: 0.245, past: 0.31 },
		{ clip: clip('sword_c'), back: 0.61, lands: 0.685, past: 0.75, up: [0.3, 0.64] },
	],
	bare: [
		{ clip: clip('punch_a'), back: 0.13, lands: 0.19, past: 0.25, left: true },
		{ clip: clip('punch_b'), back: 0.15, lands: 0.23, past: 0.31 },
	],
	bow: { clip: clip('bow'), back: 1.36, lands: 1.43, past: 1.55 },
	steps: { back: { clip: clip('step_back'), stride: 1.07 }, left: { clip: clip('step_left'), stride: 0.64 }, right: { clip: clip('step_right'), stride: 0.64 } },
	jog: { clip: clip('jog'), stride: 4.09 },
	pick: clip('pick'),
});

/** Where in a blow's clip its body is at `t` of the blow, 0 to 1: it winds up slowly, to be seen coming, and is slowed where it strikes: at its own speed an arm is past in a frame or two. After that the clip goes at its own. */
export function moment({ back, lands, past }: Blow, t: number): number {
	if (t < COMES) return (t / COMES) * back;
	if (t < LANDS) return back + ((t - COMES) / (LANDS - COMES)) * (lands - back);
	return lands + Math.min(1, (t - LANDS) / (PAST - LANDS)) * (past - lands);
}

interface Part {
	blow: Blow;
	action: AnimationAction;
	share: number;
}

const toward = (from: number, to: number, dt: number, rate: number) => from + (to - from) * (1 - Math.exp(-dt * rate));

/** The whole body's part in its blows, over whatever else its clips have it doing. */
export class Swing {
	private now: Part | null = null;
	/** The blow before, as it fades. */
	private was: Part | null = null;
	private t = 0;
	/** Whether a blow is still asked for. */
	private live = false;
	private step = 0;
	/** How many blows there have been. */
	count = 0;
	private readonly stance: AnimationAction;
	private guard = 0;

	constructor(
		private readonly mixer: AnimationMixer,
		private readonly style: Style,
	) {
		this.stance = mixer.clipAction(style.guard).setEffectiveWeight(0).play();
	}

	/** How much of the body is in a blow, 0 to 1. */
	get much(): number {
		const now = this.now?.share ?? 0;
		return now + (1 - now) * (this.was?.share ?? 0);
	}

	/** How far off the floor the blow has the body, in metres. */
	get rises(): number {
		const { action, blow, share } = this.now ?? {};
		if (!blow?.up || !action) return 0;
		const [leaves, back] = blow.up;
		return hop((action.time - leaves) / (back - leaves)) * share!;
	}

	/** How far it is down again from a blow that was jumped into, 0 to 1: the clip's feet come down short of the floor. */
	get landed(): number {
		const { action, blow, share } = this.now ?? {};
		if (!blow?.up || !action) return 0;
		return Math.min(1, Math.max(0, (action.time - blow.up[1]) / SETTLES)) * share!;
	}

	/** Whether the arms are anywhere but at rest. */
	get out(): boolean {
		return this.much > 0.05;
	}

	/** The blow that is coming down, or null. */
	get cuts(): Blow | null {
		return this.now && this.live && this.t >= COMES && this.t <= PAST + 0.04 ? this.now.blow : null;
	}

	private begin(sword: boolean, left: boolean, bow: boolean): void {
		const blows = bow && this.style.bow ? [this.style.bow] : sword ? this.style.sword : this.style.bare.filter((b) => left || !b.left);
		const blow = blows[this.step % blows.length];
		this.count++;
		this.was?.action.stop();
		this.was = this.now;
		// The same blow again has only the one action, which cannot fade into itself.
		const share = this.was?.blow === blow ? this.was.share : 0;
		if (share) this.was = null;
		this.now = { blow, action: this.mixer.clipAction(blow.clip).play(), share };
		this.now.action.timeScale = 0;
	}

	/**
	 * Call it before the mixer runs. `t` is how far the blow has got, or null for none, and `step` which it is in a row; `sword` and `left` say whether there
	 * is a sword and a left arm to strike with, `bow` whether it is an arrow that it looses, `ready` whether someone stands before the body, and `walks` how much of it is
	 * walking. Returns the share of the body left to the clips of standing and walking.
	 */
	update(dt: number, t: number | null, step: number, sword: boolean, left: boolean, ready: boolean, walks: number, bow = false): number {
		const fresh = t !== null && (!this.live || t < this.t);
		this.live = t !== null;
		if (fresh) {
			this.step = step;
			this.begin(sword, left, bow);
		}
		const { now, was } = this;
		if (now) {
			if (t !== null) this.t = t;
			const { action, blow } = now;
			const end = blow.clip.duration - 1e-3;
			const landed = this.t >= PAST;
			action.time = Math.min(end, landed ? Math.max(blow.past, action.time) + dt : moment(blow, this.t));
			// Let go before it lands, it was knocked out of them.
			const over = t === null && (!landed || walks > 0.2 || action.time >= end - 0.2);
			now.share = toward(now.share, over ? 0 : 1, dt, over ? 8 : 11);
		}
		if (was) was.share = toward(was.share, 0, dt, 11);
		this.guard = toward(this.guard, sword && (ready || this.out) ? 1 : 0, dt, 7);
		const first = now?.share ?? 0;
		now?.action.setEffectiveWeight(first);
		was?.action.setEffectiveWeight((1 - first) * was.share);
		const rest = 1 - this.much;
		this.stance.setEffectiveWeight(rest * this.guard * (1 - walks));
		for (const p of [now, was])
			if (p && p.share < 1e-3 && t === null) {
				p.action.stop();
				if (p === now) this.now = null;
				else this.was = null;
			}
		return rest;
	}

	/** How much of standing still is done on guard, 0 to 1. */
	get ready(): number {
		return this.guard;
	}
}
