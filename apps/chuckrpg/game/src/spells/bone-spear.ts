import { Mesh, Quaternion, Vector3 } from 'three';
import type { Caster, Look, Page, Shine } from '../book';
import { corpses, gives, left, rend, type Corpse } from '../corpse';
import { Cards } from '../cards';
import { Flight, type Landed } from '../flight';
import { Struck, type Game } from '../game';
import { needle } from '../needle';
import { surface } from '../psx';
import { TILES, Tile } from '../room';
import { spelldb } from '../rows';
import { Shards } from '../shards';
import { smite } from '../smite';
import { BLOW, Motes, SHADOW } from '../sorcery';
import { shatter } from '../systems/spell';

const ROW = spelldb['bone-spear'];
const WORTH = ROW.power / BLOW;
/** It is in the air for as long as the row says when it flies all its range, in metres a second. */
const SPEED = ROW.range / (ROW.duration_ms / 1000);
/** How many it goes through, what share of its worth each leaves it, and how far past one it goes on from, in metres. */
export const { bodies: THROUGH, keeps: LEAVES } = ROW.pierce;
const PAST = 0.7;
const WIDE = 0.07;
/** How far round it breaks what stands there, in metres. */
const SPLASH = 0.25;
/** How long the light of its breaking is seen, in seconds. */
const BREAKS = 0.3;
const BREAST = 0.9;
const AHEAD = new Vector3(0, 0, 1);
const UP = new Vector3(0, 1, 0);
const WISP = [0.16, 0.5, 0.36] as const;
const DUST = [0.72, 0.67, 0.52] as const;
/** How large it is in the air next to how it is made, as it is seen end on by whoever throws it. */
const LARGE = 1.35;
/** How far apart the smoke it leaves is, in metres. */
const WOUND = 0.4;
const any = () => Math.random() - 0.5;

/** What the `n`th it goes through takes, from 0, as a share of the first. */
export const share = (n: number): number => LEAVES ** n;

/** The nearest body about `foot` with a bone left to give, that no wall is before. */
export function source(game: Game, foot: Vector3): Corpse | null {
	const breast = foot.clone().setY(foot.y + BREAST);
	const far = (of: Corpse) => of.middle.distanceTo(foot);
	return corpses(game, (foe) => gives(...left(foe)) !== null && foe.middle.distanceTo(foot) < ROW.radius && !game.ground.struck(breast, foe.middle.lerp(breast, 0.12))).sort((a, b) => far(a) - far(b))[0] ?? null;
}

/** A shaft of long bones run together, near a metre long, and the splinters that stand off it. */
export function spear(): Mesh[] {
	const look = surface({ tint: 0xc9bd96, glow: 0.16 });
	const [shaft, barb] = [needle(-0.42, [[-0.36, 0.036], [-0.1, 0.02], [0.02, 0.034], [0.14, 0.021], [0.3, 0.04]], 0.62, 6), needle(-0.03, [[0, 0.014]], 0.15, 4)];
	return [new Mesh(shaft, look), ...Array.from({ length: 5 }, (_, i) => {
		const m = new Mesh(barb, look);
		const a = i * 2.4;
		m.position.set(Math.cos(a) * 0.022, Math.sin(a) * 0.022, 0.26 - i * 0.13);
		// Swept back, as barbs are.
		m.quaternion.setFromUnitVectors(AHEAD, new Vector3(Math.cos(a) * 0.6, Math.sin(a) * 0.6, -0.8).normalize());
		return m;
	})];
}

class Spear implements Look {
	readonly meshes;
	/** Told of whom or what it met, and how many it had gone through by then. */
	lands: ((at: Landed, n: number) => void) | null = null;
	/** The body the bone comes out of. */
	from: Corpse | null = null;
	private readonly parts = spear();
	private readonly shaft: Mesh;
	private readonly motes = new Motes();
	private readonly cards = new Cards(90);
	private readonly chips: Shards;
	private readonly flight: Flight;
	private readonly turn = new Quaternion();
	private met = 0;
	private broke: { at: Vector3; t: number } | null = null;

	constructor(private readonly game: Game) {
		this.shaft = this.parts[0];
		this.shaft.add(...this.parts.slice(1));
		this.shaft.frustumCulled = false;
		this.shaft.visible = false;
		this.chips = new Shards(game.stuff.uniforms.map.value, TILES);
		this.flight = new Flight(game, SPEED, ROW.range, WIDE);
		this.meshes = [this.shaft, this.motes.mesh, this.cards.mesh, this.chips.mesh];
	}

	looses({ foot, hand, own, way }: Caster): void {
		if (own) this.from = source(this.game, foot);
		if (own && this.from === null) return;
		this.met = 0;
		this.flight.throws(hand, way);
		for (let i = 0; i < 14; i++) this.motes.add(hand, new Vector3(any(), any(), any()).multiplyScalar(1.8).addScaledVector(way.clone().normalize(), 2), 0.25 + Math.random() * 0.3, 0.006 + Math.random() * 0.008, SHADOW[i % 2]);
	}

	private meets(landed: Landed): void {
		const { cards, chips, flight, game, motes } = this;
		const { at, met, middle, normal, way } = landed;
		const n = this.met++;
		this.broke = { at: middle, t: 0 };
		chips.floor = game.ground.ground(middle, 0.1, at.y);
		chips.burst(at, normal, met ? 7 : 18, Tile.bone, 0.9);
		for (let i = 0; i < 18; i++) motes.add(at, new Vector3(any(), any(), any()).multiplyScalar(3.4).addScaledVector(normal, 1.2), 0.25 + Math.random() * 0.4, 0.007 + Math.random() * 0.01, SHADOW[i % 2], 4);
		for (let i = 0; i < 6; i++) cards.add('smoke', at, new Vector3(any(), any(), any()).multiplyScalar(1.6).addScaledVector(normal, 0.8), 0.6, 0.22, i % 2 ? DUST : WISP, { drag: 2, grows: 2.4, much: 0.6 });
		this.lands?.(landed, n);
		if (!met || n + 1 >= THROUGH) return;
		const on = at.clone().addScaledVector(way, PAST);
		if (!game.ground.struck(at, on)) flight.throws(on, way);
	}

	/** Leaves smoke wound about the way it has flown, so that it is seen from behind. */
	private winds(from: Vector3, to: Vector3, way: Vector3, gone: number): void {
		const long = from.distanceTo(to);
		const side = new Vector3(-way.z, 0, way.x).normalize();
		for (let far = Math.ceil((gone - long) / WOUND) * WOUND; far < gone; far += WOUND) {
			const at = to.clone().addScaledVector(way, far - gone);
			for (const s of [0, Math.PI]) {
				const [x, y] = [Math.cos(far * 2.6 + s), Math.sin(far * 2.6 + s)];
				const out = side.clone().multiplyScalar(x).setY(side.y * x + y);
				this.cards.add('smoke', at.clone().addScaledVector(out, 0.1), out.multiplyScalar(0.25), 0.45, 0.14, WISP, { grows: 2, much: 0.4 });
			}
		}
	}

	show(dt: number, now: number, by: Caster, much: number, high: number): Shine | null {
		const { cards, chips, flight, game, motes, shaft } = this;
		const { foot, hand } = by;
		if (flight.now) {
			const { at, way: on } = flight.now;
			const from = at.clone();
			const landed = flight.update(dt);
			if (landed) this.meets(landed);
			else this.winds(from, at, on, flight.now.gone);
			if (!landed) for (let i = 0; i < 3; i++) motes.add(from.clone().lerp(at, Math.random()).add(new Vector3(any(), any(), any()).multiplyScalar(0.07)), on.clone().multiplyScalar(1.5).add(new Vector3(any(), any(), any()).multiplyScalar(0.5)), 0.3 + Math.random() * 0.25, 0.008 + Math.random() * 0.01, SHADOW[1]);
		}
		const flies = flight.now;
		const holds = !flies && much > 0 && much < 1;
		if (holds) {
			this.from = source(game, foot);
			if (this.from !== null && dt) {
				const { middle } = this.from;
				// The bone comes to the hand as it is told by its light: out of the body in an arc.
				for (let i = 0; i < 2; i++) {
					const k = Math.random();
					const at = middle.clone().lerp(hand, k);
					at.y += Math.sin(k * Math.PI) * 0.5;
					motes.add(at.add(new Vector3(any(), any(), any()).multiplyScalar(0.12)), hand.clone().sub(middle).multiplyScalar(0.7), 0.3, 0.008 + Math.random() * 0.008, SHADOW[Math.random() < 0.35 ? 0 : 1]);
				}
			}
		}
		shaft.visible = !!flies || holds;
		if (shaft.visible) {
			shaft.position.copy(flies?.at ?? hand);
			// Across the hand until it is thrown: along the look it would be seen end on.
			const on = (flies?.way ?? by.way).clone().normalize();
			if (!flies) on.addScaledVector(new Vector3(-on.z, 0, on.x), 1.1).addScaledVector(UP, 0.9 - 0.5 * much).normalize();
			shaft.quaternion.setFromUnitVectors(AHEAD, on).multiply(this.turn.setFromAxisAngle(AHEAD, flies ? now * 14 : 0));
			// It grows out of its middle as the pieces come together.
			const wide = flies ? LARGE : 0.2 + 0.4 * much;
			shaft.scale.set(wide, wide, flies ? LARGE : 0.1 + 0.5 * much);
		}
		if (this.broke && (this.broke.t += dt / BREAKS) >= 1) this.broke = null;
		motes.update(dt, high);
		cards.update(dt);
		chips.update(dt, game.stage.camera.position);
		if (this.broke) return { at: this.broke.at, reach: 6, tint: SHADOW[1], much: 1.5 * (1 - this.broke.t) ** 2 };
		if (flies) return { at: flies.at, reach: 5, tint: SHADOW[1], much: 0.8 };
		return holds ? { at: hand, reach: 4, tint: SHADOW[1], much: 0.7 * much } : null;
	}

	dispose(): void {
		for (const { geometry, material } of [...this.parts, this.motes.mesh, this.cards.mesh, this.chips.mesh] as Mesh[]) {
			geometry.dispose();
			for (const m of [material].flat()) m.dispose();
		}
	}
}

export const boneSpear: Page<Spear> = {
	fills: true,
	stands: false,
	look: (game) => new Spear(game),
	does: (game, look) => {
		let worth = WORTH;
		look.lands = ({ at, met, wall, way }, n) => {
			if (met) {
				smite(game, met.e, met.on.limb, at, way, worth * share(n), 'necromancy');
				if (Struck[met.e]?.bleeds) game.spray.start(at, way);
			} else if (!game.outside) shatter(game, wall?.of ?? null, at, way, SPLASH, Math.max(1, Math.round(worth * share(n))));
		};
		return {
			no: () => (source(game, game.stage.camera.position.clone().setY(game.feet.y)) === null ? 'news.bone_none' : null),
			looses({ hand, power }) {
				const of = look.from;
				const limb = of && gives(...left(of));
				if (!of || !limb) return;
				worth = WORTH * power;
				rend(game, of, limb, hand.clone().sub(of.middle).setY(0).setLength(1.4).setY(2.4));
			},
		};
	},
};
