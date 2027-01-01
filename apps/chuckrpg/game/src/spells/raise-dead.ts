import { Vector3 } from 'three';
import type { Caster, Does, Look, Page, Shine } from '../book';
import { outfit } from '../belongings';
import { corpses, inView, towards } from '../corpse';
import { FULL } from '../draw';
import type { Foe } from '../foe';
import { Body, Carries, Enemy, In, Struck, here, type Game } from '../game';
import { Haul, poseOf } from '../haul';
import { Hound, rises } from '../hound';
import { STRANGERS, lookOf } from '../looks';
import { off } from '../loot';
import { own, type Pack, type Ref, type Some } from '../pack';
import { learnsDead, practised } from '../practice';
import { RISEN, holds, pall, stands } from '../risen';
import { spelldb } from '../rows';
import { lost } from '../sever';
import { BLOOD, Motes, SHADOW } from '../sorcery';
import { foe as laid } from '../sources';
import { RAISED, arm, enlist, faced, home, moves, muster, remove, shuts, type Made } from '../systems/foes';
import { carried, proves } from '../systems/spoils';
import type { Source } from '../tally';
import { Wolf } from '../wolf';
import { words } from '../words';
import { RaisedWolf } from './raised-wolf';

const { duration_ms, range } = spelldb['raise-dead'];
/** How long one stays up, in seconds. */
export const STAYS = duration_ms / 1000;
/** How much blood it takes to raise one, in cubic metres, from how far round it, in metres, and what all of that costs in health out of the caster. */
export const DRINKS = FULL * 0.5;
const POOLS = 2.2;
const PRICE = 9;
/** How long one lies once it has fallen again before it is gone, in seconds. */
const LIES = 1.6;
/** What raising one teaches, in sword blows. */
const TEACHES = 4;
/** How long the light stands over a body that is raised, in seconds. */
const STANDS = 1.6;
const any = () => Math.random() - 0.5;

/** The body most nearly looked at from `from` along `way`, whoever looks. */
const body = (game: Game, from: Vector3, way: Vector3, fit: (of: Foe | Wolf) => boolean = () => true): Foe | Wolf | null => towards(from, way, range, corpses(game, fit), (of) => of.middle);
const whole = (of: Foe | Wolf): boolean => (of instanceof Wolf ? rises(of.gone) : stands(of.gone));

/** The body the player looks at that can be raised. */
function aimed(game: Game): Foe | Wolf | null {
	const { camera } = game.stage;
	const look = camera.getWorldDirection(new Vector3());
	return body(game, camera.position, look, (of) => whole(of) && inView(game, of));
}

const fedAs = (of: Foe | Wolf) => (of instanceof Wolf ? '' : `${home(Enemy.indexOf(of))} fallen`);
/** What share of the blood it needs is not there for it, 0 to 1. */
function wants(game: Game, of: Foe | Wolf): number {
	const { blood, middle } = of;
	return Math.max(0, 1 - (blood.load + game.stains.about(middle, POOLS) + (game.fed.get(fedAs(of)) ?? 0)) / DRINKS);
}

/** Has a body drink what there is about it. Returns what share is still wanting. */
function drinks(game: Game, of: Foe | Wolf): number {
	const { blood, middle } = of;
	let left = DRINKS - (game.fed.get(fedAs(of)) ?? 0);
	game.fed.delete(fedAs(of));
	const taken = new Set<object>();
	while (left > 0) {
		const pool = game.stains.pool(middle, POOLS, taken, () => true);
		if (!pool) break;
		left -= pool.take(left);
	}
	if (left > 0) left -= Math.min(left, blood.load);
	return Math.max(0, left / DRINKS);
}

/** Takes out of a pack all but what is `kept`. */
function empties(pack: Pack, kept: readonly Ref[]): Some[] {
	const { placed } = pack.grid;
	const out = placed.filter(({ item }) => !kept.includes(item.item_ref as Ref));
	for (const p of out) placed.splice(placed.indexOf(p), 1);
	return out.map(({ item }) => ({ ref: item.item_ref as Ref, count: item.count, ...own(item) }));
}

/** One the player holds: getting up until it has a number, then on its feet, then lying. */
interface Held {
	foe: Foe;
	made: Made;
	pack: Pack;
	/** Whose clothes those are, if the zone knows of them. */
	from: Source | null;
	haul: Haul;
	place: (typeof In)[number];
	e: number | null;
	left: number;
	lies: number;
}

export class Dead {
	readonly all: Held[] = [];
	readonly wolves: { of: RaisedWolf; left: number; lies: number }[] = [];
	private count = 0;

	constructor(private readonly game: Game) {}

	raise(was: Foe | Wolf, power: number): void {
		const { game } = this;
		const { feet, life, stage } = game;
		const share = drinks(game, was);
		if (share > 0) life.now = Math.max(1, life.now - PRICE * share);
		const up = [...this.all.filter((h) => !h.foe.fallen).map((h) => ({ since: h.left, falls: () => this.fells(h) })), ...this.wolves.filter((w) => !w.of.hound.fallen).map((w) => ({ since: w.left, falls: () => w.of.falls() }))].sort((a, b) => a.since - b.since);
		for (const { falls } of up.slice(0, Math.max(0, up.length + 1 - holds(game)))) falls();
		if (was instanceof Wolf) return this.rouses(was, power);
		const e = Enemy.indexOf(was);

		shuts(game, e);
		proves(game, e);
		const pack = carried(game, e);
		const worn = outfit(pack);
		const { kind, middle } = was;
		game.host?.opens(e, pack);
		const from = laid(game.warren.seed, home(e));
		const loose = empties(pack, worn);
		// The clothes go with it, and are nobody else's to find where it lay.
		const clothes = pack.grid.placed.splice(0);
		game.host?.took();
		pack.grid.placed.push(...clothes);
		const fell = game.drops.spill(middle, middle.y + 0.3, off(from, pack.pile, loose));
		game.host?.spills(home(e), fell);

		const face = kind === 'bandit' ? lookOf(home(e), STRANGERS) : null;
		const look = face === null ? undefined : faced(game, home(e), 'foe');
		const made = muster(game, { id: `${RAISED}${this.count++}`, kind, at: { x: middle.x, z: middle.z }, yaw: Math.atan2(feet.x - middle.x, feet.z - middle.z), gone: was.gone }, 'ally', [pack], look);
		const { foe } = made;
		foe.level = was.level;
		foe.guards = true;
		foe.at.y = was.level.ground(foe.at, 0.2, middle.y + 0.3);
		made.body.lose(Body[e].shed);
		foe.blood.become(was.blood);
		pall(foe, face);
		const place = here(game);
		const scene = was.figure.parent;
		if (scene && scene !== stage.world) moves(foe, stage.world, scene);
		if (!lost(was.gone, 'hand_r')) arm(game, foe);
		foe.cuts *= power * practised(game, 'necromancy');
		this.all.push({ foe, made, pack, from, haul: new Haul(foe.figure, poseOf(was.figure)), place, e: null, left: STAYS, lies: 0 });
		game.hauled.add(pack);
		game.claims.push(e);
		learnsDead(game, TEACHES);
	}

	/** Gets up a wolf. What was left on it by whoever skinned it lies there. */
	private rouses(was: Wolf, power: number): void {
		const { game } = this;
		const pack = Carries[Struck.indexOf(was)];
		if (pack) game.drops.spill(was.middle, was.middle.y + 0.2, off(null, pack.pile, empties(pack, [])));
		this.wolves.push({ of: new RaisedWolf(game, was, power), left: STAYS, lies: 0 });
		learnsDead(game, TEACHES);
	}

	private fells({ foe }: Held): void {
		const { y } = foe.figure.rotation;
		foe.die(new Vector3(-Math.sin(y), 0, -Math.cos(y)));
	}

	private stands(h: Held): void {
		const { game } = this;
		const e = (h.e = enlist(game, h.made, 'ally'));
		In[e] = h.place;
		h.foe.level = game.lies[h.place].ground;
		Carries[e] = h.pack;
		game.hauled.delete(h.pack);
		game.fray?.summon(e);
	}

	/** Has one be gone, and leave what it still had on. */
	private ends(h: Held): void {
		const { drops } = this.game;
		if (h.place === here(this.game)) drops.spill(h.foe.middle, h.foe.middle.y + 0.2, off(h.from, h.pack.pile, empties(h.pack, [])));
		if (h.e !== null && Enemy[h.e] === h.foe) remove(this.game, h.e);
		this.forgets(h);
	}

	private forgets(h: Held): void {
		RISEN.delete(h.foe);
		this.all.splice(this.all.indexOf(h), 1);
	}

	update(dt: number): void {
		const { game } = this;
		const over = game.life.dead !== null;
		for (const w of [...this.wolves]) {
			const { of } = w;
			of.update(dt);
			if (of.hound.fallen) {
				if ((w.lies += dt) <= LIES) continue;
				of.dispose();
				this.wolves.splice(this.wolves.indexOf(w), 1);
			} else if (over || (w.left -= dt) <= 0) {
				of.falls();
				if (!over) game.pack.news.push(words('news.risen_falls'));
			}
		}
		for (const h of [...this.all]) {
			const { foe, haul } = h;
			if (h.e === null) {
				haul.rest();
				foe.update(dt, game.stage.camera.position);
				haul.bend(dt);
				if (haul.done || over || here(game) !== h.place) {
					haul.rest();
					this.stands(h);
				}
				continue;
			}
			if (Enemy[h.e] !== foe) {
				this.forgets(h);
				continue;
			}
			h.place = In[h.e];
			if (!foe.fallen) {
				if (!over && (h.left -= dt) > 0) continue;
				this.fells(h);
				if (!over) game.pack.news.push(words('news.risen_falls'));
			} else if ((h.lies += dt) > LIES) this.ends(h);
		}
	}
}

/** What is seen of it: light and blood drawn into a body, a column over it as it gets up, and what smoulders about all who are up. */
class Called implements Look {
	readonly meshes;
	private readonly motes = new Motes();
	private readonly at = new Vector3();
	private t = STANDS;
	/** Where each of the raised was last seen, on the player's own page. */
	private readonly was = new Map<Foe | Hound, Vector3>();

	constructor(private readonly game: Game) {
		this.meshes = [this.motes.mesh];
	}

	private target({ hand, way, own }: Caster): Foe | Wolf | null {
		return own ? aimed(this.game) : body(this.game, hand, way, whole);
	}

	looses(by: Caster): void {
		const of = this.target(by);
		if (!of) return;
		this.at.copy(of.middle);
		this.t = 0;
		for (let i = 0; i < 40; i++) {
			const a = (i / 40) * Math.PI * 2;
			this.motes.add(this.at.clone().add(new Vector3(Math.cos(a) * 0.2, 0.05, Math.sin(a) * 0.2)), new Vector3(Math.cos(a) * 2.2, 0.3 + Math.random() * 0.5, Math.sin(a) * 2.2), 0.5 + Math.random() * 0.3, 0.024 + Math.random() * 0.02, SHADOW[i % 2]);
		}
	}

	/** Smoke off all who are up, and all of it at once off one who is gone. */
	private smoulders(dt: number): void {
		const { motes, was } = this;
		for (const [foe, at] of was) {
			if (RISEN.has(foe)) continue;
			was.delete(foe);
			for (let i = 0; i < 34; i++) motes.add(new Vector3(at.x + any() * 0.9, at.y + Math.random() * 0.3, at.z + any() * 0.9), new Vector3(any() * 0.7, 0.5 + Math.random() * 1.3, any() * 0.7), 0.6 + Math.random() * 0.8, 0.02 + Math.random() * 0.02, SHADOW[i % 2]);
		}
		for (const foe of RISEN.keys()) {
			const { middle } = foe;
			was.set(foe, middle);
			if (foe instanceof Hound && !foe.fallen) for (const at of foe.looks) motes.add(at, new Vector3(), 0.06, foe.up ? 0.034 : 0.02, SHADOW[0]);
			if (Math.random() > dt * 14) continue;
			const down = foe.fallen !== null;
			motes.add(new Vector3(middle.x + any() * 0.5, middle.y + (down ? 0.1 : any() * 1.1), middle.z + any() * 0.5), new Vector3(any() * 0.2, 0.35 + Math.random() * 0.4, any() * 0.2), 0.7 + Math.random() * 0.5, 0.012 + Math.random() * 0.012, SHADOW[1]);
		}
	}

	show(dt: number, now: number, by: Caster, much: number, high: number): Shine | null {
		const { at, motes } = this;
		if (by.own && dt) this.smoulders(dt);
		if (this.t < STANDS) {
			this.t += dt;
			if (dt && Math.random() < dt * 70) {
				const a = Math.random() * Math.PI * 2;
				motes.add(new Vector3(at.x + Math.cos(a) * 0.45, at.y - 0.05, at.z + Math.sin(a) * 0.45), new Vector3(-Math.sin(a) * 0.6, 1.1 + Math.random(), Math.cos(a) * 0.6), 0.9, 0.02 + Math.random() * 0.018, SHADOW[Math.random() < 0.3 ? 0 : 1]);
			}
		}
		let shine: Shine | null = this.t < STANDS ? { at: at.clone().setY(at.y + 0.7), reach: 5, tint: SHADOW[1], much: 1.6 * (1 - this.t / STANDS) } : null;
		if (much > 0) {
			const of = this.target(by);
			if (of) {
				const { middle } = of;
				if (dt && Math.random() < dt * 55) {
					const a = Math.random() * Math.PI * 2;
					const from = new Vector3(middle.x + Math.cos(a) * 1.3, middle.y - 0.05, middle.z + Math.sin(a) * 1.3);
					motes.add(from, middle.clone().sub(from).multiplyScalar(1.6).setY(0.25), 0.6, 0.014 + Math.random() * 0.012, Math.random() < 0.5 ? BLOOD[1] : SHADOW[1]);
				}
				shine = { at: middle.setY(middle.y + 0.6), reach: 4, tint: SHADOW[1], much: 0.3 + 0.7 * much + 0.1 * Math.sin(now * 23) };
			}
			if (dt && Math.random() < dt * 30) motes.add(by.hand.clone().add(new Vector3(any() * 0.14, any() * 0.14, any() * 0.14)), new Vector3(0, 0.25, 0), 0.35, 0.005 + Math.random() * 0.005, SHADOW[1]);
		}
		motes.update(dt, high);
		return shine;
	}

	dispose(): void {
		this.motes.mesh.geometry.dispose();
		this.motes.mesh.material.dispose();
	}
}

export const raiseDead: Page<Called> = {
	fills: true,
	stands: false,
	look: (game) => new Called(game),
	does: (game): Does => {
		const dead = new Dead(game);
		/** The one that was looked at as the hand came out, for a look that strays before it is whole. */
		let first: Foe | Wolf | null = null;
		return {
			no() {
				const of = (first = aimed(game));
				if (!of) {
					const { camera } = game.stage;
					return body(game, camera.position, camera.getWorldDirection(new Vector3())) === null ? 'news.raise_none' : 'news.raise_broken';
				}
				return game.life.now <= PRICE * wants(game, of) + 1 ? 'news.raise_blood' : null;
			},
			looses({ power }) {
				const of = aimed(game) ?? corpses(game, whole).find((c) => c === first);
				if (!of) return void game.pack.news.push(words('news.raise_none'));
				dead.raise(of, power);
			},
			update: (dt) => dead.update(dt),
		};
	},
};
