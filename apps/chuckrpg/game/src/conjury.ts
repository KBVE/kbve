import { Mesh, Quaternion, Vector3, type Object3D } from 'three';
import { Billows } from './billows';
import type { Shine } from './book';
import type { Glow } from './brands';
import { Cards } from './cards';
import { Crystals, Chill } from './frost';
import { Flight, type Landed } from './flight';
import { Struck, type Game } from './game';
import { GEAR, inks } from './gear';
import { surface } from './psx';
import { spelldb } from './rows';
import { about } from './smite';
import { COLD, FIRE, HOLY, Halo, ICE, Motes, Orb, type Spell } from './sorcery';

/** How wide a whole fireball is in the hand and as it bursts, and how fast it flies, in metres. */
const BALL = 0.11;
const BURST = 1.2;
const RANGE = spelldb.fireball.range;
const SPEED = RANGE / (spelldb.fireball.duration_ms / 1000);
/** What a flask of fire is worth of a fireball, how fast it is thrown, and how fast it falls, in metres and seconds. */
export const LOB = { much: 0.75, fast: 12, falls: 9.8 };
/** How long a burst is seen, and the light of a mending once it is done, in seconds. */
const BURSTS = 0.5;
const FADES = 0.7;
/** How much of a fireball has to be gathered for it to be whole, which rolls as it flies and bursts in billows; how wide it then is, and how wide those are, in metres. */
const WHOLE = 0.97;
const ROLLS = 0.17;
const BILLOW = 0.8;
/** What is left of what burns. */
const SMOKE = [0.34, 0.3, 0.28] as const;
const MIST = [0.8, 0.95, 1.1] as const;
const UP = new Vector3(0, 1, 0);
const any = (much = 1) => (Math.random() - 0.5) * 2 * much;
/** How fast the cold runs out, in metres a second, how long its ice stands where it meets nobody, and how high over the ground it goes from one to the next. */
const RUNS = 13;
const STANDS = 1.9;
const BREAST = 0.9;

/** Those the cold reaches from `foot`, by number. */
export const chilled = (game: Game, foot: { x: number; y: number; z: number }): number[] => about(game, foot, COLD.reach);

/** What is seen of the spells that run on mana, whoever casts them. It hurts and heals nobody. */
export class Conjury {
	readonly meshes: Object3D[];
	private readonly held = new Orb(FIRE);
	private readonly bolt = new Orb(FIRE);
	private readonly burst = new Orb(FIRE);
	private readonly gold = new Orb(HOLY);
	private readonly frost = new Orb(ICE);
	private readonly motes = new Motes();
	private readonly cards = new Cards(320);
	private readonly billows = new Billows();
	private readonly flask = new Mesh(GEAR['fire-flask'](), surface({ map: inks(), smooth: true }));
	private readonly halo = new Halo();
	private readonly lean = new Quaternion();
	private readonly foot = new Vector3();
	private readonly flight: Flight;
	private bang: { at: Vector3; much: number; t: number } | null = null;
	private done: { of: Spell; foot: Vector3; t: number } | null = null;
	private readonly ice = new Crystals();
	private readonly chill = new Chill(COLD.reach);

	constructor(private readonly game: Game) {
		this.flask.scale.setScalar(0.75);
		this.meshes = [this.flask, this.held.mesh, this.bolt.mesh, this.burst.mesh, this.gold.mesh, this.frost.mesh, this.motes.mesh, this.cards.mesh, this.billows.blast, this.billows.ball, this.halo.column, this.ice.mesh, this.chill.mesh];
		this.flight = new Flight(game, SPEED, RANGE, BALL);
	}

	/** How long ago one was done whose light is still seen, 0 to 1. */
	get finished(): number | null {
		return this.done && this.done.t;
	}

	/** Draws sparks to a hand for a frame. */
	gathers(spell: Spell, hand: Vector3, now: number): void {
		const { cards, foot, motes } = this;
		if (spell === 'fireball') {
			if (Math.random() >= 0.6) return;
			const off = new Vector3(any(), any(), any()).setLength(0.3);
			motes.add(hand.clone().add(off), off.clone().multiplyScalar(-2.6), 0.36, 0.005 + 0.006 * Math.random(), FIRE[1]);
			off.set(any(), any(), any()).setLength(0.17);
			cards.add('flame', hand.clone().add(off), off.clone().multiplyScalar(-2.4).setY(off.y * -2.4 + 0.25), 0.3, 0.025 + 0.025 * Math.random(), FIRE[1], { grows: 1.5 });
		} else if (spell === 'mending-light') {
			const a = now * 5 + Math.random() * Math.PI * 2;
			motes.add(new Vector3(foot.x + Math.cos(a) * 1.2, foot.y + Math.random() * 0.4, foot.z + Math.sin(a) * 1.2), new Vector3(-Math.sin(a) * 0.7, 1.1 + Math.random(), Math.cos(a) * 0.7), 0.9, 0.007 + 0.008 * Math.random(), HOLY[Math.random() < 0.5 ? 0 : 1]);
			if (Math.random() >= 0.5) return;
			const off = new Vector3(any(), any(), any()).setLength(0.26);
			cards.add('star', hand.clone().add(off), off.clone().multiplyScalar(-2), 0.42, 0.03 + 0.03 * Math.random(), HOLY[0], { grows: 0.5 });
		} else if (spell === 'frost-nova') {
			const off = new Vector3(Math.random() - 0.5, Math.random() - 0.5, Math.random() - 0.5).setLength(0.25);
			motes.add(hand.clone().add(off), off.clone().multiplyScalar(-3.5), 0.26, 0.005 + 0.005 * Math.random(), ICE[Math.random() < 0.5 ? 0 : 1]);
			cards.add('star', hand.clone().add(off), off.clone().multiplyScalar(-3), 0.3, 0.03 + 0.03 * Math.random(), ICE[0]);
		}
	}

	/** Throws a flask of fire, which falls as it goes. */
	lobs(from: Vector3, way: Vector3): void {
		this.flight.throws(from, way, LOB.much, LOB);
	}

	throws(from: Vector3, way: Vector3, much: number): void {
		this.flight.throws(from, way, much);
	}

	mends(): void {
		const { cards, foot, motes } = this;
		for (let i = 0; i < 46; i++) {
			const [a, r] = [Math.random() * Math.PI * 2, 0.55 + Math.random() * 0.9];
			const at = new Vector3(foot.x + Math.sin(a) * r, foot.y + 0.1 + Math.random() * 0.9, foot.z + Math.cos(a) * r);
			if (i % 2) cards.add('star', at, new Vector3(any(0.2), 0.8 + 1.4 * Math.random(), any(0.2)), 0.8 + 0.6 * Math.random(), 0.05 + 0.07 * Math.random(), HOLY[i % 4 ? 0 : 1], { drag: 0.6 });
			else if (i % 4) cards.add('streak', at, new Vector3(any(0.2), 1.8 + 1.2 * Math.random(), any(0.2)), 0.6 + 0.4 * Math.random(), 0.45 + 0.3 * Math.random(), HOLY[1]);
			else cards.add('rune', at, new Vector3(0, 0.7 + 0.6 * Math.random(), 0), 1.1, 0.15, HOLY[0]);
		}
		for (let i = 0; i < 24; i++) motes.add(new Vector3(foot.x + (Math.random() - 0.5) * 1.6, foot.y + Math.random() * 1.8, foot.z + (Math.random() - 0.5) * 1.6), new Vector3((Math.random() - 0.5) * 0.6, 0.6 + Math.random() * 1.6, (Math.random() - 0.5) * 0.6), 0.6 + Math.random() * 0.8, 0.008 + 0.01 * Math.random(), HOLY[0]);
		this.done = { of: 'mending-light', foot: foot.clone(), t: 0 };
	}

	/** Has ice run out over the ground every way, as far as a wall lets it, and close about all it meets. */
	freezes(): void {
		const { cards, chill, foot, game, ice, motes } = this;
		const eye = foot.clone().setY(foot.y + BREAST);
		const root = (x: number, z: number) => new Vector3(x, game.ground.ground({ x, z }, 0.1, foot.y + 0.5), z);
		const WAYS = 20;
		for (let i = 0; i < WAYS; i++) {
			const a = ((i + Math.random() * 0.7) / WAYS) * Math.PI * 2;
			const way = new Vector3(Math.sin(a), 0, Math.cos(a));
			const wall = game.ground.struck(eye, eye.clone().addScaledVector(way, COLD.reach + 0.2));
			const far = Math.min(COLD.reach, wall ? wall.at.distanceTo(eye) - 0.15 : Infinity);
			for (let r = 1.1 + Math.random() * 0.5; r < far; r += 0.55 + Math.random() * 0.5) {
				const much = r / COLD.reach;
				const at = root(foot.x + way.x * r, foot.z + way.z * r);
				if (Math.abs(at.y - foot.y) > 1) break;
				const high = (0.2 + 0.62 * much ** 1.5) * (0.6 + 0.8 * Math.random());
				ice.grow(at, new Vector3(way.x * 0.55 + (Math.random() - 0.5) * 0.5, 1, way.z * 0.55 + (Math.random() - 0.5) * 0.5), high, high * (0.13 + 0.07 * Math.random()), r / RUNS, STANDS * (0.7 + 0.5 * Math.random()));
			}
			const runs = COLD.reach * (1.5 + Math.random());
			cards.add('smoke', root(foot.x + way.x * 0.6, foot.z + way.z * 0.6).add(new Vector3(0, 0.1, 0)), way.clone().multiplyScalar(runs).setY(0.05), 0.6 + 0.5 * Math.random(), 0.6, MIST, { drag: 1.7, grows: 2.6, much: 0.22 });
			cards.add('streak', foot.clone().addScaledVector(way, 0.7).setY(foot.y + 0.15 + Math.random() * 0.4), way.clone().multiplyScalar(runs * 1.6), 0.4, 0.5 + 0.3 * Math.random(), ICE[1]);
			if (i % 2) {
				const r = Math.min(far, COLD.reach * (0.35 + 0.6 * Math.random()));
				const at = root(foot.x + way.x * r, foot.z + way.z * r);
				if (Math.abs(at.y - foot.y) < 1) game.blots.push({ kind: 'rime', at: at.setY(at.y + 0.1), r: 0.6 + 0.35 * Math.random(), waits: r / RUNS });
				cards.add('star', at.clone().setY(at.y + 0.2 + 0.4 * Math.random()), new Vector3(0, 0.4, 0), 0.8, 0.09, ICE[0]);
			}
			motes.add(foot.clone().addScaledVector(way, 0.5).setY(foot.y + 0.1 + Math.random() * 0.5), way.clone().multiplyScalar(5 + Math.random() * 4).setY(0.5 + Math.random()), 0.4 + Math.random() * 0.5, 0.01 + 0.012 * Math.random(), ICE[Math.random() < 0.5 ? 0 : 1], 2);
		}
		for (const e of chilled(game, foot)) {
			const { at, size } = Struck[e];
			const waits = Math.hypot(at.x - foot.x, at.z - foot.z) / RUNS;
			game.blots.push({ kind: 'rime', at: at.clone().setY(at.y + 0.1), r: 0.5 * size, waits });
			for (let k = 0; k < 8; k++) {
				const a = (k / 8) * Math.PI * 2 + Math.random() * 0.5;
				const [x, z, r] = [Math.sin(a), Math.cos(a), size * (0.13 + 0.1 * Math.random())];
				ice.grow(root(at.x + x * r, at.z + z * r), new Vector3(-x * 0.16, 1, -z * 0.16), size * (0.35 + 0.4 * Math.random()), 0.05 + 0.03 * Math.random(), waits + k * 0.012, COLD.holds + Math.random() * 0.3);
			}
		}
		chill.mesh.position.copy(foot).y += 0.05;
		chill.mesh.quaternion.copy(this.lean);
		this.done = { of: 'frost-nova', foot: foot.clone(), t: 0 };
	}

	/** Has what was thrown fly on, and says where it burst if it did. */
	flies(dt: number): Landed | null {
		const { billows, cards, flight, game, motes } = this;
		if (!flight.now) return null;
		const { at, much: gathered, way } = flight.now;
		const from = at.clone();
		const landed = flight.update(dt);
		if (!landed) {
			for (let i = 0; i < 2; i++) motes.add(from.clone().lerp(at, Math.random()), new Vector3(Math.random() - 0.5, Math.random() * 0.8, Math.random() - 0.5).addScaledVector(way, 2), 0.25 + Math.random() * 0.4, 0.008 + Math.random() * 0.014, FIRE[1], 1.5);
			for (let i = 0; i < 3; i++) cards.add('flame', from.clone().lerp(at, Math.random()).add(new Vector3(any(0.05), any(0.05), any(0.05))), new Vector3(any(0.4), 0.6 + any(0.4), any(0.4)).addScaledVector(way, 1.5), 0.18 + 0.2 * Math.random(), 0.06 + (0.05 + 0.09 * Math.random()) * gathered, FIRE[1], { grows: 1.6, turn: Math.random() * 6 });
			if (Math.random() < 0.3 * gathered) cards.add('smoke', from.clone(), new Vector3(0, 0.5, 0), 0.9, 0.2, SMOKE, { grows: 3, much: 0.4 });
			return null;
		}
		const { middle, much, normal } = landed;
		this.bang = { at: middle, much, t: 0 };
		motes.burst(middle, normal.clone().multiplyScalar(1.5), Math.round(20 + 50 * much), 2.2 + 1.5 * much);
		for (let i = 0; i < 12 + 26 * much; i++) {
			const [a, up] = [Math.random() * Math.PI * 2, Math.random()];
			const fast = (1 + 2.6 * Math.random()) * (0.6 + 0.7 * much);
			const goes = new Vector3(Math.sin(a) * fast * (1 - up * 0.6), 0.5 + up * fast * 0.8, Math.cos(a) * fast * (1 - up * 0.6)).addScaledVector(normal, 0.8);
			cards.add('flame', middle, goes, 0.25 + 0.35 * Math.random(), 0.12 + (0.1 + 0.16 * Math.random()) * much, FIRE[1], { drag: 2.4, grows: 1.7 });
			if (i % 2) cards.add('spark', middle, goes.clone().multiplyScalar(2.2).setY(goes.y * 2 + 1.5), 0.6 + 0.8 * Math.random(), 0.045, FIRE[i % 4 ? 0 : 1], { drag: 0.6, falls: 9, grows: 0.4 });
			if (i % 6 === 0) cards.add('smoke', middle.clone().add(new Vector3(any(0.3), 0.2, any(0.3))), new Vector3(any(0.5), 0.7 + 0.7 * Math.random(), any(0.5)), 1.4 + Math.random(), 0.4 + 0.3 * much, SMOKE, { drag: 0.6, grows: 2.4, much: 0.4 });
		}
		cards.add('glow', middle, new Vector3(), 0.3, 1.4 + much, FIRE[0], { much: 0.6 });
		if (much >= WHOLE) billows.bursts(middle, Math.min(BILLOW, 0.32 * middle.distanceTo(game.stage.camera.position)), Math.max(0.1, middle.y - game.ground.ground(middle, 0.05, middle.y)));
		// The dungeon's floors and walls have their own soot.
		if (game.outside) game.blots.push(landed.wall && Math.abs(normal.y) < 0.7 ? { kind: 'scorch', at: landed.at, normal, r: 0.35 + 0.35 * much } : { kind: 'scorch', at: middle, r: 0.6 + 0.6 * much });
		return landed;
	}

	/** Has the cold run out along the floor as it slopes there. */
	lay({ x, y, z }: { x: number; y: number; z: number }): void {
		if (this.done) return;
		this.foot.set(x, y, z);
		const high = (dx: number, dz: number) => this.game.ground.ground({ x: x + dx, z: z + dz }, 0.1, y);
		const normal = new Vector3(high(-0.5, 0) - high(0.5, 0), 1, high(0, -0.5) - high(0, 0.5));
		if (normal.y / normal.length() > 0.6) this.lean.setFromUnitVectors(UP, normal.normalize());
		else this.lean.identity();
	}

	/** Shows it all, and `spell` in a hand as far as it has gathered, 0 to 1. The brightest of it is what shines. */
	show(dt: number, now: number, high: number, spell: Spell, much: number, hand: Vector3): Shine | null {
		const { billows, bolt, burst, cards, chill, foot, frost, gold, halo, ice, held, motes } = this;
		const thrown = this.flight.now;
		const [fiery, mends, cold] = [spell === 'fireball', spell === 'mending-light', spell === 'frost-nova'];
		const waver = 1 + 0.06 * Math.sin(now * 23) + 0.04 * Math.sin(now * 37);
		held.at(hand, fiery ? BALL * (0.25 + 0.75 * much) * waver * Math.min(1, much * 12) : 0, UP.clone().multiplyScalar(0.8));
		gold.at(hand, mends ? 0.045 * much * waver : 0);
		frost.at(hand, cold ? 0.06 * much * waver : 0);
		this.flask.visible = !!thrown?.lob;
		if (thrown?.lob) {
			this.flask.position.copy(thrown.at);
			this.flask.rotation.set(thrown.gone * 2.2, 0, thrown.gone * 1.3);
			bolt.at(thrown.at.clone().setY(thrown.at.y + 0.1), BALL * 0.35 * waver);
		} else if (thrown) bolt.at(thrown.at, BALL * (0.5 + 0.5 * thrown.much) * 1.15, thrown.way.clone().multiplyScalar(-Math.min(4, thrown.gone * 4)));
		else bolt.mesh.visible = false;
		const rolls = thrown && thrown.much >= WHOLE ? thrown : null;
		billows.rolls(rolls && rolls.at, rolls?.way, ROLLS * Math.min(1, 0.4 + (rolls?.gone ?? 0)), now);
		billows.update(dt);
		const { bang } = this;
		if (bang) {
			bang.t += dt / BURSTS;
			// One right before the eyes would be all there is to see.
			const most = 0.45 * bang.at.distanceTo(this.game.stage.camera.position);
			burst.at(bang.at, Math.min(most, BURST * (0.45 + 0.55 * bang.much)) * (1 - (1 - Math.min(1, bang.t)) ** 3), undefined, Math.max(1e-3, bang.t));
			if (bang.t >= 1) this.bang = null;
		}
		const { done } = this;
		if (done) {
			done.t += dt / FADES;
			if (done.of === 'frost-nova') chill.at(done.t);
			else halo.at(done.foot, 1, done.t);
			if (done.t >= 1) this.done = null;
		} else halo.at(foot, mends ? much : 0);
		motes.update(dt, high);
		cards.update(dt);
		ice.update(dt);

		if (this.bang) return { at: this.bang.at, reach: 11, tint: FIRE[1], much: 2.6 * this.bang.much * (1 - this.bang.t) ** 2 };
		if (thrown) return { at: thrown.at, reach: 8, tint: FIRE[1], much: 0.8 + 0.7 * thrown.much };
		if (this.done) return { at: this.done.foot.clone().setY(this.done.foot.y + 1.2), reach: 7, tint: this.done.of === 'frost-nova' ? ICE[1] : HOLY[1], much: (this.done.of === 'frost-nova' ? 1.1 : 1.6) * (1 - this.done.t) };
		return much > 0 && (fiery || mends || cold) ? { at: hand, reach: 6, tint: (fiery ? FIRE : mends ? HOLY : ICE)[1], much: (0.25 + 0.85 * much) * waver } : null;
	}

	dispose(): void {
		for (const m of this.meshes) m.removeFromParent();
		for (const { mesh } of [this.held, this.bolt, this.burst, this.gold, this.frost, this.motes, this.ice, this.chill, { mesh: this.flask }]) {
			mesh.geometry.dispose();
			mesh.material.dispose();
		}
		this.cards.dispose();
		this.billows.dispose();
		for (const mesh of [this.halo.ring, this.halo.column]) {
			mesh.geometry.dispose();
			mesh.material.dispose();
		}
	}
}

/** As a lamp for those that go about, which light as a torch does. */
export const lamp = ({ at, tint, much }: Shine): Glow => ({ at, lit: Math.min(1, much), yields: true, tint: new Vector3(...tint) });
