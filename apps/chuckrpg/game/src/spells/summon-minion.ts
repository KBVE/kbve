import { suffers } from '../hurts';
import { addComponent, addEntity, removeEntity } from 'bitecs';
import { Mesh, Vector3, type BufferGeometry, type ShaderMaterial } from 'three';
import type { Caster, Look, Page, Shine } from '../book';
import { lasts } from '../clock';
import { barred, shutOut } from '../closing';
import { dice } from '../dungeon';
import { Bulk, In, Side, Struck, here, targets, type Game } from '../game';
import { GIRTH, Golem, LANDS, block, type Made } from '../golem';
import { surface } from '../psx';
import { Builder, Tile } from '../room';
import { spelldb } from '../rows';
import { BLOW, EARTH, Motes, Orb } from '../sorcery';
import { wound } from '../strike';
import type { Target } from '../target';
import { PEELS, Van } from '../van';
import { words } from '../words';
import { met, tells, yawOf } from './steel';

const { duration_ms, power } = spelldb['summon-minion'];
/** How long it stays, in seconds, and how much harm it takes, as the player's health has it. */
export const STAYS = lasts(duration_ms);
const HEALTH = 200;
/** How far before whoever calls it it comes up, and how far off the floor of a wall is looked for, in metres. */
const AHEAD = 2.1;
const BREAST = 0.7;
/** How long it takes to sink back when it is not called to the end, to stand once it is, and to come up again beside someone it had lost, in seconds. */
const SINKS = 0.7;
const STANDS = 0.4;
const AGAIN = 1.4;
/** How far off they are when it has lost them, in metres, and how long it is held up before it has too, in seconds. */
const LOST = 13;
const STUCK = 3;
/** Where it walks: how near them it stops, how far off it sets out, and the nearest it ever is, in metres. */
const NEAR = 2.4;
const SETS_OUT = 3.8;
const ROOM = 0.95;
/** Its place while they walk: before them and to their right, in metres. */
const BEFORE = 2.6;
const BESIDE = 1.8;
/** How fast it goes, and at most to catch up, in metres a second. */
const PACE = 2.1;
const RUNS = 4.7;
/** Further than this in one frame it did not walk, in metres. */
const SHOVED = 1;
/** Under this it walks, and at its pace it runs, in metres a second. */
const WALKS = 1.2;
/** How far off it sees foes, and how far from the player it goes for one, in metres. */
const SIGHT = 8;
const LEASH = 9;
/** How far from the middle of someone it strikes, how much further they may have gone by the time it lands, in metres, and how long a blow and the rest after it take, in seconds. */
const REACH = 0.95;
const SLIPS = 0.35;
const LONG = 1.05;
const RESTS = 0.35;
/** How often it looks for someone nearer, in seconds. */
const LOOKS = 0.5;
/** How far up it strikes, in metres. */
const HIGH = 0.8;
/** How far in its coming up the floor gives, and it stands. */
const HEAVES = [0.06, 0.22, 0.62] as const;
const any = () => Math.random() - 0.5;
const toward = (from: number, to: number, much: number) => from + Math.atan2(Math.sin(to - from), Math.cos(to - from)) * much;

/** Whether it goes after whoever called it, who is `far` off, in metres. */
export const comes = (coming: boolean, far: number): boolean => far > (coming ? NEAR : SETS_OUT);
/** How fast it goes to someone that far off, in metres a second. */
export const hurries = (far: number): number => Math.min(RUNS, PACE + Math.max(0, far - 2.7) * 1.2);

/** Which of those it could go for it goes for: the nearest of them, but the one it is at unless another is much nearer. */
export function picks<T>(all: { of: T; far: number; from: number }[], at: T | null): T[] {
	return all.filter(({ far, from }) => far < SIGHT && from < LEASH).sort((a, b) => a.far * (a.of === at ? 0.6 : 1) - b.far * (b.of === at ? 0.6 : 1)).map(({ of }) => of);
}

/** What a watcher makes of whether it is up, having `heard` before that it was, and with it standing there or not. */
export const stands = (up: boolean, heard: boolean, there: boolean): 'comes' | 'falls' | null => (up && !there ? 'comes' : !up && heard && there ? 'falls' : null);

/** How much paler it is than the walls it stands before. */
const PALE = [1.2, 1.15, 1.05] as const;

let heaps: Record<Made, BufferGeometry> | null = null;
/** What it breaks out of the floor. */
function broken(): Record<Made, BufferGeometry> {
	const made = (tile: (typeof Tile)[keyof typeof Tile]) => {
		const [b, roll] = [new Builder(), dice(tile + 7)];
		for (let i = 0; i < 11; i++) {
			const [a, r, s] = [((i + roll(60) / 100) / 11) * Math.PI * 2, 0.4 + roll(20) / 100, 0.1 + roll(12) / 100];
			block(b, roll, tile, [Math.sin(a) * r, 0.02 + s * 0.1, Math.cos(a) * r], [s * 1.3, s * 0.8, s], 0.25);
		}
		return b.build();
	};
	return (heaps ??= { hewn: made(Tile.stone), rock: made(Tile.rock) });
}

/** The golem, whoever's it is: it comes up out of the floor, goes with them and fights beside them. Only the player's own does any harm. */
class Raised implements Look {
	readonly meshes;
	private readonly look: ShaderMaterial;
	private readonly golem: Golem;
	private readonly heap: Mesh<BufferGeometry, ShaderMaterial>;
	private readonly motes = new Motes();
	private readonly orb = new Orb(EARTH);
	private readonly at = new Vector3();
	/** Where it was when it last went anywhere. */
	private readonly was = new Vector3(NaN);
	private yaw = 0;
	/** How far out of the floor it is, 0 to 1, and whether it has been called to the end. */
	private out = 0;
	private whole = false;
	/** How long it takes to be all out from here, in seconds. */
	private slow = STANDS;
	/** How much longer it stays, in seconds, and how much harm it still takes. */
	private left = 0;
	private health = HEALTH;
	private strong = 1;
	private gone = 0;
	private walks = 0;
	/** How much of its going is at a run, 0 to 1. */
	private fast = 0;
	private coming = false;
	private readonly van: Van;
	/** Whether it was going before them. */
	private led = false;
	private stuck = 0;
	private foe: { e: number; of: Target } | null = null;
	private looks = 0;
	private blow: number | null = null;
	private rests = 0;
	/** Whether its caster's page has said that it is up: then only that page has it fall. */
	private heard = false;
	private hand = false;
	/** How much of what it broke out of the floor lies there, 0 to 1, and how high that floor is, in metres. */
	private strewn = 0;
	private floor = 0;
	/** Its number among all there are, if it is the player's own. */
	private e: number | null = null;
	private self: Game['minions'][number] | null = null;

	constructor(private readonly game: Game) {
		this.van = new Van(game, BEFORE, BESIDE);
		const { uDeepest, uRelief } = game.stuff.uniforms;
		this.look = surface({ map: game.walls, relief: { map: uRelief.value, deepest: uDeepest.value } });
		this.look.uniforms.uTint.value.setRGB(...PALE);
		this.golem = new Golem(this.look, game.figures);
		this.heap = new Mesh(broken().hewn, this.look);
		this.heap.visible = false;
		this.meshes = [this.golem.group, this.heap, this.motes.mesh, this.orb.mesh];
	}

	/** Whether there is one, on its feet. */
	get stands(): boolean {
		return this.whole;
	}

	/** Finds it a place on the floor that way from someone. */
	private place(foot: Vector3, way: Vector3): void {
		const { at, game } = this;
		const flat = way.clone().setY(0).normalize();
		const from = foot.clone().setY(foot.y + BREAST);
		const wall = game.ground.struck(from, from.clone().addScaledVector(flat, AHEAD + GIRTH));
		at.copy(foot).addScaledVector(flat, wall ? Math.max(0.5, wall.at.distanceTo(from) - GIRTH) : AHEAD);
		// Not behind a door that is shut to it.
		if (game.outside && shutOut(foot, at, game.hours)) at.set(2 * foot.x - at.x, at.y, 2 * foot.z - at.z);
		game.ground.collide(at, GIRTH, foot.y);
		at.y = game.ground.ground(at, GIRTH / 2, foot.y + 0.5);
		this.was.copy(at);
		const made: Made = game.outside ? 'rock' : 'hewn';
		this.golem.hewn(made);
		this.heap.geometry = broken()[made];
		this.heap.position.copy(at);
		this.floor = at.y;
		this.heap.rotation.y = Math.random() * 6;
	}

	private dust(n: number, fast: number): void {
		const { at, motes } = this;
		for (let i = 0; i < n; i++) motes.add(new Vector3(at.x + any() * 0.8, at.y + 0.05, at.z + any() * 0.8), new Vector3(any() * fast, (0.5 + Math.random()) * fast * 0.9, any() * fast), 0.4 + Math.random() * 0.5, 0.01 + Math.random() * 0.016, EARTH[Math.random() < 0.4 ? 1 : 2], 6);
	}

	/** Comes up as far as it is called. */
	private rises(to: number, by: Caster): void {
		const was = this.out;
		this.out = to;
		for (const k of HEAVES)
			if (was < k && to >= k) {
				this.dust(16, 2.2);
				if (by.own) this.game.jolt.x -= 0.012;
			}
	}

	looses(by: Caster): void {
		if (!this.out) this.place(by.foot, by.way);
		Object.assign(this, { whole: true, heard: false, slow: STANDS, left: STAYS, health: HEALTH * by.power, strong: by.power, blow: null, foe: null, stuck: 0, coming: false });
		this.dust(26, 2.6);
		if (!by.own) return;
		this.joins();
	}

	stays(up: boolean, by: Caster): void {
		const now = stands(up, this.heard, this.whole);
		if (now === 'comes') {
			this.looses(by);
			this.slow = AGAIN;
		} else if (now === 'falls') this.falls();
		this.heard = up;
	}

	/** The player's own is seen and struck by their foes. */
	private joins(): void {
		const { at, game } = this;
		const e = (this.e = addEntity(game.ecs));
		for (const part of [Side, In, Bulk]) addComponent(game.ecs, e, part);
		[Side[e], In[e], Bulk[e]] = ['ally', here(game), { at, r: GIRTH, weight: 2 }];
		game.minions.push((this.self = { e, at, guards: true, hurt: (harm, way) => this.hurt(harm, way) }));
		game.golem = { at, left: () => Math.max(0, this.health / (HEALTH * this.strong)), stays: () => Math.max(0, this.left / STAYS), falls: () => this.falls() };
	}

	private hurt(harm: number, way: Vector3): void {
		if (!this.whole) return;
		this.health -= harm;
		if (this.self) suffers(this.self, harm, this.at.clone().setY(this.at.y + BREAST));
		this.at.addScaledVector(way, 0.06);
		const { at, motes } = this;
		for (let i = 0; i < 9; i++) motes.add(new Vector3(at.x, at.y + 0.5 + Math.random() * 0.4, at.z), new Vector3(any() * 2, Math.random() * 1.5, any() * 2).addScaledVector(way, 1), 0.3 + Math.random() * 0.4, 0.01 + Math.random() * 0.014, EARTH[Math.random() < 0.4 ? 0 : 1], 7);
		if (this.health <= 0) this.falls(way);
	}

	/** Falls apart where it stands. */
	falls(way = new Vector3()): void {
		if (!this.whole) return;
		const { e, game, golem } = this;
		Object.assign(this, { whole: false, out: 0 });
		golem.crumble(way, ({ x, y, z }) => game.ground.ground({ x, z }, 0.05, y + 0.2));
		this.dust(30, 2.4);
		if (e === null) return;
		removeEntity(game.ecs, e);
		for (const c of [Side, In, Bulk]) delete c[e];
		game.minions = game.minions.filter((m) => m !== this.self);
		game.golem = null;
		this.e = this.self = null;
		game.pack.news.push(words('news.golem_falls'));
	}

	/** Whom it goes for, and how far off they are. */
	private quarry(dt: number, foot: Vector3): { e: number; of: Target; far: number; to: Vector3 } | null {
		const { at, game } = this;
		const near = (of: Target): { far: number; to: Vector3 } => {
			// Of something great, whichever part is nearest.
			const spots = of.size < 2 ? [of.at] : of.limbs.map((l) => l.follow().a.clone().lerp(l.b, 0.5));
			return spots.map((to) => ({ to, far: Math.hypot(to.x - at.x, to.z - at.z) })).reduce((a, b) => (b.far < a.far ? b : a), { to: of.at, far: Infinity });
		};
		const had = this.foe && Struck[this.foe.e] === this.foe.of && !this.foe.of.fallen ? this.foe : null;
		if ((this.looks -= dt) <= 0 || !had) {
			this.looks = LOOKS;
			const all = targets(game).filter((e) => !Struck[e].fallen && Math.abs(Struck[e].at.y - at.y) < 1.5);
			const eye = at.clone().setY(at.y + BREAST);
			const e = picks(all.map((e) => ({ of: e, far: near(Struck[e]).far * (game.fray?.mind(e)?.on === 'player' ? PEELS : 1), from: Math.hypot(Struck[e].at.x - foot.x, Struck[e].at.z - foot.z) })), had?.e ?? null).find((e) => !game.ground.struck(eye, Struck[e].middle, true));
			this.foe = e === undefined ? null : { e, of: Struck[e] };
		} else this.foe = had;
		return this.foe && { ...this.foe, ...near(this.foe.of) };
	}

	/** Brings its fist down on someone. */
	private strikes({ e, of }: { e: number; of: Target }): void {
		const { at, game } = this;
		const away = new Vector3(of.at.x - at.x, 0, of.at.z - at.z).normalize();
		const limb = met(of.limbs.map((l) => l.follow()), at.y + HIGH, Math.random());
		if (!limb) return;
		const on = limb.a.clone().lerp(limb.b, 0.5).addScaledVector(away, -limb.r);
		of.hit(away, 0.8, on, this.e);
		wound(game, of, limb, on, new Vector3(0, -1, 0), at.clone().setY(at.y + HIGH), 0.5);
		tells(game, e, limb, on, away, away, (power / BLOW) * this.strong);
	}

	/** Whether a shut door keeps it from somewhere. */
	private shut(to: { x: number; z: number }): boolean {
		return this.game.outside && shutOut(this.at, to, this.game.hours, this.game.ajar);
	}

	private lives(dt: number, by: Caster): void {
		const { at, game } = this;
		const { foot } = by;
		const { ground } = game;
		const from = Math.hypot(foot.x - at.x, foot.z - at.z);
		if (((this.left -= dt) <= 0 && !this.heard) || (by.own && game.life.dead !== null)) return this.falls();
		if ((by.own && (game.crossed || (this.e !== null && In[this.e] !== here(game)))) || ((from > LOST || Math.abs(foot.y - at.y) > 4 || this.stuck > STUCK) && !(game.outside && shutOut(at, foot, game.hours)))) {
			this.place(foot, by.way);
			Object.assign(this, { out: 0, slow: AGAIN, stuck: 0, blow: null, foe: null, walks: 0 });
			if (this.e !== null) In[this.e] = here(game);
		}
		if (this.out < 1) return this.rises(Math.min(1, this.out + dt / this.slow), by);
		const van = this.van.place(dt, foot);
		const foe = this.quarry(dt, foot);
		this.rests -= dt;
		let [to, pace]: [Vector3 | null, number] = [null, 0];
		if (this.blow !== null) {
			const was = this.blow;
			this.blow += dt / LONG;
			if (was < LANDS && this.blow >= LANDS) {
				const fist = this.golem.fist(this.hand);
				for (let i = 0; i < 8; i++) this.motes.add(fist, new Vector3(any() * 2.4, Math.random() * 1.6, any() * 2.4), 0.25 + Math.random() * 0.3, 0.008 + Math.random() * 0.012, EARTH[1], 7);
				if (by.own && foe && foe.far < REACH + SLIPS) this.strikes(foe);
			}
			if (this.blow >= 1) [this.blow, this.rests, this.hand] = [null, RESTS, !this.hand];
		} else if (foe && foe.far < REACH) {
			if (this.rests <= 0) this.blow = 0;
		} else if (foe) [to, pace] = [foe.to, hurries(foe.far)];
		else if (van) {
			const goes = this.van.keeps(at, van, this.coming);
			this.coming = goes > 0;
			if (this.coming) [to, pace] = [van, Math.min(RUNS, goes)];
		} else if ((this.coming = comes(this.coming && !this.led, from))) [to, pace] = [foot, hurries(from)];
		this.led = !!van;
		const way = to && !this.shut(to) ? (game.route?.(this, dt, at, to) ?? new Vector3(to.x - at.x, 0, to.z - at.z).normalize()) : null;
		const [x, z] = [at.x, at.z];
		if (way) at.addScaledVector(way, pace * dt);
		else if (from < ROOM && from > 1e-3) at.add(new Vector3(x - foot.x, 0, z - foot.z).setLength((ROOM - from) * Math.min(1, dt * 5)));
		ground.collide(at, GIRTH, at.y);
		if (game.outside && this.was.distanceTo(at) < SHOVED) barred(this.was, at, GIRTH, game.hours, game.ajar);
		this.was.copy(at);
		const floor = ground.ground(at, GIRTH / 2, at.y + 0.45);
		at.y = floor > at.y ? Math.min(floor, at.y + dt * 4) : Math.max(floor, at.y - dt * 6);
		const went = Math.hypot(at.x - x, at.z - z);
		this.gone += went;
		this.stuck = way && went < pace * dt * 0.25 ? this.stuck + dt : 0;
		this.walks += ((dt ? Math.min(1, went / dt / PACE) : 0) - this.walks) * (1 - Math.exp(-dt * 9));
		if (dt) this.fast += (Math.min(1, Math.max(0, (went / dt - WALKS) / (PACE - WALKS))) - this.fast) * (1 - Math.exp(-dt * 7));
		const face = foe && foe.far < REACH * 1.6 ? Math.atan2(foe.to.x - at.x, foe.to.z - at.z) : way ? Math.atan2(way.x, way.z) : null;
		if (face !== null) this.yaw = toward(this.yaw, face, 1 - Math.exp(-dt * 8));
	}

	show(dt: number, now: number, by: Caster, much: number, high: number): Shine | null {
		const { at, golem, heap, motes, orb } = this;
		const { foot, hand } = by;
		orb.at(hand, 0.05 * much * (1 + 0.08 * Math.sin(now * 21)), new Vector3(0, -0.8, 0));
		const calls = much > 0 && !(this.whole && by.own);
		if (calls) {
			// Another's that had one still standing has it come up anew.
			if (!this.out || this.whole) {
				Object.assign(this, { whole: false, out: 1e-3 });
				this.place(foot, by.way);
				this.yaw = yawOf(by.way);
			}
			this.rises(Math.max(1e-3, much * 0.94), by);
			if (dt && Math.random() < dt * 24) this.dust(1, 1.3);
			if (dt && Math.random() < dt * 30) {
				const from = new Vector3(foot.x + any() * 1.4, foot.y + 0.05, foot.z + any() * 1.4);
				motes.add(from, hand.clone().sub(from).multiplyScalar(1.7), 0.55, 0.005 + Math.random() * 0.007, EARTH[Math.random() < 0.5 ? 0 : 1]);
			}
		} else if (this.whole) {
			if (dt) this.lives(dt, by);
		} else if (this.out > 0) this.out = Math.max(0, this.out - dt / SINKS);
		this.strewn = Math.max(0, Math.min(1, this.strewn + (this.out > 0.03 && this.out < 1 ? dt * 3 : -dt * 0.35)));
		heap.visible = this.strewn > 0;
		heap.position.y = this.floor - 0.2 * (1 - this.strewn);
		if (golem.lies && !this.out) golem.update(dt);
		else golem.stand(at, this.yaw, { out: this.out, gone: this.gone, walks: this.walks, fast: this.fast, blow: this.blow, left: this.hand, now });
		motes.update(dt, high);
		return calls ? { at: at.clone().setY(at.y + 0.5), reach: 5, tint: EARTH[1], much: 0.35 + 0.5 * much + 0.1 * Math.sin(now * 19) } : null;
	}

	dispose(): void {
		this.golem.dispose();
		this.look.dispose();
		for (const { geometry, material } of [this.motes.mesh, this.orb.mesh]) {
			geometry.dispose();
			material.dispose();
		}
	}
}

export const summonMinion: Page<Raised> = {
	fills: true,
	stands: false,
	look: (game) => new Raised(game),
	does: (_game, look) => ({
		no: () => (look.stands ? 'news.golem_stands' : null),
		looses() {},
	}),
};
