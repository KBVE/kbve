import { Vector3 } from 'three';
import { Bolts } from '../bolt';
import type { Caster, Look, Page, Shine } from '../book';
import { Struck, type Game } from '../game';
import { spelldb } from '../rows';
import { Scorches } from '../scorch';
import { about, smite, trunk } from '../smite';
import { BLOW, Motes, STORM } from '../sorcery';

const ROW = spelldb['lightning-bolt'];
const REACH = ROW.radius;
const LASTS = ROW.duration_ms / 1000;
const WORTH = ROW.power / BLOW;
/** How many bolts there are in a storm, how many of them go for someone, and how many the same one feels. */
const { bolts: STRIKES, aimed: DRAWN, per_body: FEELS } = ROW.storm;
/** How far off one it goes for it may come down, how near the caster any does, and how far round one is felt, in metres. */
const STRAYS = 0.9;
const CLEAR = 2.2;
const { radius: FELT, edge: EDGE } = ROW.splash;
/** How high the sky is that they come from, how far off to the side, and how wide one's light is there and under a roof, in metres. */
const SKY = 18;
const ASIDE = 5;
const WIDE = [0.16, 0.075] as const;
/** How long the flash of one is seen, in seconds. */
const FLASHES = 0.28;
const BREAST = 0.9;
const any = () => Math.random() - 0.5;

type Spot = { x: number; z: number };

/** Where about `foot` the next comes down: near one of `those`, or anywhere it may. */
export function falls(foot: Spot, those: readonly Spot[], random = Math.random): Spot {
	const a = random() * Math.PI * 2;
	if (those.length && random() < DRAWN) {
		const { x, z } = those[Math.min(those.length - 1, Math.floor(random() * those.length))];
		const r = random() * STRAYS;
		return { x: x + Math.sin(a) * r, z: z + Math.cos(a) * r };
	}
	const r = Math.sqrt(CLEAR ** 2 + random() * (REACH ** 2 - CLEAR ** 2));
	return { x: foot.x + Math.sin(a) * r, z: foot.z + Math.cos(a) * r };
}

/** What one is worth to each who feels it, in blows, by how far off each is: the nearer the more, and it is one bolt that they share. */
export const shares = (fars: readonly number[]): number[] => fars.map((far) => (WORTH * (1 - (1 - EDGE) * Math.min(1, far / FELT))) / fars.length);

class Storm implements Look {
	readonly meshes;
	/** Told where each comes down. */
	strikes: ((at: Vector3) => void) | null = null;
	private readonly bolts = new Bolts();
	private readonly scorches = new Scorches();
	private readonly motes = new Motes();
	/** How much longer it lasts, and until the next, in seconds. */
	private left = 0;
	private next = 0;
	private crackles = 0;
	private flash: { at: Vector3; t: number } | null = null;

	constructor(private readonly game: Game) {
		this.meshes = [this.bolts.mesh, this.scorches.mesh, this.motes.mesh];
	}

	looses({ hand }: Caster): void {
		[this.left, this.next] = [LASTS, 0.12];
		this.bolts.strike(this.above(hand), hand, 0.05, false);
		this.flash = { at: hand.clone(), t: 0 };
		for (let i = 0; i < 16; i++) this.motes.add(hand, new Vector3(any(), any() + 0.5, any()).multiplyScalar(3), 0.2 + Math.random() * 0.3, 0.005 + Math.random() * 0.007, STORM[i % 2], 5);
	}

	/** Where the roof or the sky is over a place. */
	private above(at: Vector3): Vector3 {
		const to = new Vector3(at.x, at.y + SKY, at.z);
		if (this.game.outside) return to.add(new Vector3(any() * 2 * ASIDE, 0, any() * 2 * ASIDE));
		return this.game.ground.struck(at, to)?.at ?? to;
	}

	private strike(foot: Vector3, now: number): void {
		const { game, motes } = this;
		const breast = new Vector3(foot.x, foot.y + BREAST, foot.z);
		const { x, z } = falls(foot, about(game, foot, REACH).map((e) => Struck[e].at));
		const high = (x: number, z: number) => game.ground.ground({ x, z }, 0.1, foot.y + BREAST);
		const at = new Vector3(x, high(x, z) + BREAST, z);
		const wall = game.ground.struck(breast, at);
		// One behind a wall comes down on this side of it.
		if (wall) at.copy(wall.at).addScaledVector(breast.clone().sub(wall.at).setY(0).normalize(), 0.45);
		const from = this.above(at);
		at.y = high(at.x, at.z);
		this.bolts.strike(from, at, WIDE[game.outside ? 0 : 1]);
		this.scorches.add(at, now, high);
		this.flash = { at: at.clone().setY(at.y + 1.1), t: 0 };
		for (let i = 0; i < 22; i++) motes.add(at, new Vector3(any() * 5, 1 + Math.random() * 3.5, any() * 5), 0.25 + Math.random() * 0.45, 0.008 + Math.random() * 0.014, STORM[i % 3 ? 0 : 1], 11);
		if (!game.outside) game.blasts.push({ at: at.clone().setY(at.y + 0.3), normal: new Vector3(0, 1, 0), r: 0 });
		this.strikes?.(at);
	}

	show(dt: number, now: number, { foot, hand }: Caster, much: number, high: number): Shine | null {
		const { bolts, flash, motes, scorches } = this;
		if (this.left > 0) {
			this.left -= dt;
			if ((this.next -= dt) <= 0) {
				// Not on a beat: two may come as one, and then none for a while.
				this.next += (LASTS / STRIKES) * (0.4 + 1.2 * Math.random());
				this.strike(foot, now);
			}
		}
		if (much > 0 && much < 1 && (this.crackles -= dt) <= 0) {
			this.crackles = 0.045;
			const off = new Vector3(any(), any(), any()).setLength(0.05 + 0.11 * much);
			bolts.strike(hand.clone().sub(off), hand.clone().add(off), 0.012, false, 1);
		}
		if (flash && (flash.t += dt / FLASHES) >= 1) this.flash = null;
		bolts.update(dt, high);
		scorches.update(now);
		motes.update(dt, high);
		if (this.flash) return { at: this.flash.at, reach: 15, tint: STORM[1], much: (this.game.outside ? 3 : 5) * (1 - this.flash.t ** 2) * (Math.floor(this.flash.t * 6) % 2 ? 0.4 : 1) };
		return much > 0 && much < 1 ? { at: hand, reach: 5, tint: STORM[1], much: much * (0.4 + 0.6 * Math.random()) } : null;
	}

	dispose(): void {
		for (const { geometry, material } of [this.bolts.mesh, this.scorches.mesh, this.motes.mesh]) {
			geometry.dispose();
			material.dispose();
		}
	}
}

export const lightningBolt: Page<Storm> = {
	fills: true,
	stands: false,
	look: (game) => new Storm(game),
	does: (game, look) => {
		/** How many bolts of this storm each has felt. */
		const felt = new Map<number, number>();
		let strong = 1;
		look.strikes = (at) => {
			const all = about(game, at, FELT);
			const worths = shares(all.map((e) => Math.hypot(Struck[e].at.x - at.x, Struck[e].at.z - at.z)));
			game.jolt.x += 0.008;
			all.forEach((e, i) => {
				const limb = trunk(e);
				if (!limb || (felt.get(e) ?? 0) >= FEELS) return;
				felt.set(e, (felt.get(e) ?? 0) + 1);
				const { a, b } = limb.follow();
				const way = new Vector3(Struck[e].at.x - at.x, 0, Struck[e].at.z - at.z);
				smite(game, e, limb, a.clone().lerp(b, 0.5), way.lengthSq() > 1e-6 ? way.normalize() : way.set(0, 0, 1), worths[i] * strong);
			});
		};
		return {
			looses({ power }) {
				felt.clear();
				strong = power;
			},
		};
	},
};
