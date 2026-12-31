import { addComponent, addEntity, removeEntity } from 'bitecs';
import { Vector3 } from 'three';
import { barred, shutOut } from '../closing';
import { Bulk, In, Side, Struck, here, targets, type Game } from '../game';
import { Hound } from '../hound';
import { suffers } from '../hurts';
import type { Limb } from '../limbs';
import { learnsDead, practised } from '../practice';
import { RISEN, pall } from '../risen';
import { wound } from '../strike';
import type { Target } from '../target';
import { PEELS, Van } from '../van';
import { BITES, LEAPS, LUNGE, SNAP, type Does, type Wolf } from '../wolf';
import { met, tells } from './steel';
import { comes, hurries, picks } from './summon-minion';

/** What a bite is worth, in sword blows, and how much more one it leaps for is. */
const WORTH = 0.6;
const LEAPT = 1.6;
/** How long it waits between bites, in seconds: longer than one that lives. */
const RESTS = [0.7, 1.3] as const;
/** How far off its caster is when it has lost them, in metres, and how long it is held up before it has too, in seconds. */
const LOST = 16;
const STUCK = 3;
/** How fast it turns, in radians a second. */
const TURNS = 5;
/** How far before the player it goes and how far to their left, the golem being on their right; how much further on each after the first is; and its most to be there, in metres and metres a second. */
const BEFORE = 3;
const BESIDE = -1.7;
const NEXT = 1.3;
const RACES = 6;
const GIRTH = 0.3;
const HIGH = 0.5;
/** Further than this in one frame it did not walk, in metres. */
const SHOVED = 1;
/** How far over and under that its jaws reach, in metres. */
const JAWS = 0.35;
/** From how fast it runs and does not walk, in metres a second. */
const RUNS = 1.6;
const round = (a: number) => Math.atan2(Math.sin(a), Math.cos(a));

/** The limb it goes back for: the worst hurt of those its jaws reach, that is still of use. */
export function worried<T extends Pick<Limb, 'a' | 'b' | 'r' | 'health' | 'hurt'>>(limbs: T[], high: number): T | undefined {
	const near = (l: T) => l.health > 0 && l.hurt > 0 && Math.min(l.a.y, l.b.y) - l.r < high + JAWS && Math.max(l.a.y, l.b.y) + l.r > high - JAWS;
	return limbs.filter(near).sort((a, b) => b.hurt - a.hurt)[0];
}

/** A wolf the player has raised: it goes with them, and for whoever they fight. */
export class RaisedWolf {
	readonly hound: Hound;
	readonly at: Vector3;
	readonly e: number;
	readonly guards = true;
	private readonly van: Van;
	/** How often it has bitten, and whether it leapt for the last. */
	bites = 0;
	leapt = false;
	private does: Does = 'idle';
	private begun = 0;
	private coming = false;
	/** Whether it was going before them. */
	private led = false;
	private rests = 0;
	private stuck = 0;
	private bit = false;
	private howled = false;
	private yaw: number;
	/** Where it was when it last went anywhere. */
	private readonly was = new Vector3(NaN);

	constructor(
		private readonly game: Game,
		readonly wolf: Wolf,
		private readonly strong: number,
	) {
		this.hound = new Hound(game, game.wolves!.takes(wolf));
		pall(this.hound, this.hound.husk.coat);
		this.at = this.hound.at;
		this.yaw = this.hound.yaw;
		const e = (this.e = addEntity(game.ecs));
		for (const part of [Side, In, Bulk]) addComponent(game.ecs, e, part);
		[Side[e], In[e], Bulk[e]] = ['ally', here(game), { at: this.at, r: GIRTH, long: 0.45, yaw: this.yaw, weight: 1.6 }];
		this.van = new Van(game, BEFORE + NEXT * game.hounds.length, BESIDE);
		game.minions.push(this);
		game.hounds.push(this);
	}

	/** What a blow of `harm` does to it. */
	hurt(harm: number, way: Vector3): void {
		const { hound } = this;
		if (hound.fallen || !hound.up) return;
		suffers(this, harm, hound.middle);
		hound.health = Math.max(0, hound.health - harm);
		if (!hound.health) return this.falls();
		this.at.addScaledVector(way, 0.05);
		if (!/bite|leap/.test(this.does)) this.begins('shaken');
	}

	falls(): void {
		if (this.hound.fallen) return;
		this.hound.fallen = true;
		this.begins('die');
	}

	private begins(does: Does): void {
		[this.does, this.bit] = [does, false];
		this.begun++;
	}

	/** Goes on with something it may be at already. */
	private keeps(does: Does): void {
		if (this.does !== does) this.begins(does);
	}

	private quarry(): { e: number; of: Target; far: number; to: Vector3 } | null {
		const { at, game } = this;
		const near = (of: Target) => (of.size < 2 ? [of.at] : of.limbs.map((l) => l.follow().a.clone().lerp(l.b, 0.5))).map((to) => ({ to, far: Math.hypot(to.x - at.x, to.z - at.z) })).reduce((a, b) => (b.far < a.far ? b : a));
		const eye = at.clone().setY(at.y + HIGH);
		const all = targets(game).filter((e) => !Struck[e].fallen && Struck[e].limbs.length && Math.abs(Struck[e].at.y - at.y) < 1.5).map((e) => ({ of: e, far: near(Struck[e]).far * (game.fray?.mind(e)?.on === 'player' ? PEELS : 1), from: Math.hypot(Struck[e].at.x - game.feet.x, Struck[e].at.z - game.feet.z) }));
		const e = picks(all, this.after).find((e) => !game.ground.struck(eye, Struck[e].middle, true));
		this.after = e ?? null;
		return e === undefined ? null : { e, of: Struck[e], ...near(Struck[e]) };
	}
	private after: number | null = null;

	private lands({ e, of }: { e: number; of: Target }): void {
		const { at, game, hound } = this;
		const away = new Vector3(of.at.x - at.x, 0, of.at.z - at.z).normalize();
		const all = of.limbs.map((l) => l.follow());
		const limb = worried(all, at.y + HIGH) ?? met(all, at.y + HIGH, Math.random());
		if (!limb) return;
		const on = limb.a.clone().lerp(limb.b, 0.5).addScaledVector(away, -limb.r);
		const worth = WORTH * (this.leapt ? LEAPT : 1) * this.strong * practised(game, 'necromancy');
		of.hit(away, 0.7, on, this.e);
		wound(game, of, limb, on, new Vector3(0, -1, 0), hound.middle, 0.6);
		if (of.bleeds) game.spray.shed(on, away, 0.8, 2e-5);
		tells(game, e, limb, on, new Vector3(0, -1, 0), away, worth);
		learnsDead(game, worth);
	}

	/** Is beside the player again, whom it had lost. */
	private joins(): void {
		const { at, e, game } = this;
		const { feet, me, stage } = game;
		at.set(feet.x + Math.sin(me.yaw) * 1.4, feet.y, feet.z + Math.cos(me.yaw) * 1.4);
		// Not behind a door that is shut to it.
		if (game.outside && shutOut(feet, at, game.hours)) at.set(2 * feet.x - at.x, feet.y, 2 * feet.z - at.z);
		game.ground.collide(at, GIRTH, feet.y);
		at.y = game.ground.ground(at, GIRTH / 2, feet.y + 0.5);
		this.was.copy(at);
		In[e] = here(game);
		(game.outside ? game.wolves!.scene : stage.world).add(this.hound.figure);
		[this.stuck, this.after] = [0, null];
		this.begins('idle');
	}

	update(dt: number): void {
		const { at, game, hound } = this;
		const { feet, ground } = game;
		let pace = 0;
		if (hound.up && !hound.fallen) {
			const from = Math.hypot(feet.x - at.x, feet.z - at.z);
			const lost = from > LOST || Math.abs(feet.y - at.y) > 4 || this.stuck > STUCK;
			if (game.crossed || In[this.e] !== here(game) || (lost && !(game.outside && shutOut(at, feet, game.hours)))) this.joins();
			const foe = this.quarry();
			const van = this.van.place(dt, new Vector3(feet.x, feet.y, feet.z));
			this.rests -= dt;
			const turns = (to: { x: number; z: number }) => {
				const off = round(Math.atan2(to.x - at.x, to.z - at.z) - this.yaw);
				this.yaw += Math.max(-TURNS * dt, Math.min(TURNS * dt, off));
				return Math.abs(off);
			};
			const [x, z] = [at.x, at.z];
			let wants = 0;
			if (this.does === 'bite' || this.does === 'leap') {
				const k = hound.does === this.does ? hound.through : 0;
				const [opens, shuts] = SNAP[this.does];
				if (foe && k < opens) turns(foe.to);
				if (this.does === 'leap' && k > 0 && k < shuts && (!foe || foe.far > 0.8)) at.addScaledVector(hound.ahead, LUNGE * 1.6 * dt);
				if (!this.bit && k >= opens && k <= shuts && foe && foe.far < BITES + 0.35) {
					this.bit = true;
					this.lands(foe);
				}
				if (k > 0 && hound.done) {
					this.rests = RESTS[0] + Math.random() * (RESTS[1] - RESTS[0]);
					this.begins('hunt');
				}
			} else if (this.does === 'shaken') {
				if (hound.does === 'shaken' && hound.done) this.begins('hunt');
			} else if (foe) {
				this.howled = true;
				const off = turns(foe.to);
				if (this.rests <= 0 && off < 0.6 && foe.far < BITES * 0.85) this.bitesNow(false);
				else if (this.rests <= 0 && off < 0.25 && foe.far > LEAPS[0] && foe.far < LEAPS[1] && Math.random() < dt * 1.5) this.bitesNow(true);
				else if (foe.far > BITES * 0.75) wants = this.heads(dt, foe.to, hurries(foe.far + 1.5));
				this.gait(wants && Math.max(RUNS, wants), true);
			} else if (!this.howled) {
				this.keeps('howl');
				if (hound.does === 'howl' && hound.done) this.howled = true;
			} else {
				const goes = van ? this.van.keeps(at, van, this.coming) : 0;
				this.coming = van ? goes > 0 : comes(this.coming && !this.led, from);
				this.led = !!van;
				if (this.coming) wants = this.heads(dt, van ?? feet, van ? Math.min(RACES, goes) : hurries(from));
				this.gait(wants, false);
			}
			ground.collide(at, GIRTH, at.y);
			if (game.outside && this.was.distanceTo(at) < SHOVED) barred(this.was, at, GIRTH, game.hours, game.ajar);
			this.was.copy(at);
			const went = Math.hypot(at.x - x, at.z - z);
			pace = dt ? went / dt : 0;
			this.stuck = wants && went < wants * dt * 0.25 ? this.stuck + dt : 0;
		}
		hound.goes(dt, { x: at.x, z: at.z, yaw: this.yaw, does: this.does, begun: this.begun, pace });
		if (Bulk[this.e]) Bulk[this.e].yaw = this.yaw;
	}

	private bitesNow(leaps: boolean): void {
		this.leapt = leaps;
		this.bites++;
		this.begins(leaps ? 'leap' : 'bite');
	}

	/** Whether a shut door keeps it from somewhere. */
	private shut(to: { x: number; z: number }): boolean {
		return this.game.outside && shutOut(this.at, to, this.game.hours, this.game.ajar);
	}

	/** Goes toward somewhere, round what is in the way. Returns how fast. */
	private heads(dt: number, to: { x: number; y: number; z: number }, pace: number): number {
		const { at, game } = this;
		if (this.shut(to)) return 0;
		const way = game.route?.(this, dt, at, new Vector3(to.x, to.y, to.z)) ?? new Vector3(to.x - at.x, 0, to.z - at.z).normalize();
		const off = round(Math.atan2(way.x, way.z) - this.yaw);
		this.yaw += Math.max(-TURNS * dt, Math.min(TURNS * dt, off));
		at.addScaledVector(way, pace * dt * Math.max(0.35, 1 - Math.abs(off) / 2));
		return pace;
	}

	private gait(pace: number, fights: boolean): void {
		if (/bite|leap/.test(this.does)) return;
		this.keeps(fights || pace > RUNS ? 'hunt' : pace > 0 ? 'walk' : 'idle');
	}

	dispose(): void {
		const { e, game, hound } = this;
		RISEN.delete(hound);
		for (const { gore } of Object.values(game.lies)) gore.forget(hound);
		game.minions.splice(game.minions.indexOf(this), 1);
		game.hounds.splice(game.hounds.indexOf(this), 1);
		removeEntity(game.ecs, e);
		for (const c of [Side, In, Bulk]) delete c[e];
		hound.dispose();
	}
}
