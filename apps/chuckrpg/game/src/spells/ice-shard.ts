import { Mesh, Quaternion, Vector3 } from 'three';
import type { Caster, Look, Page, Shine } from '../book';
import { Flight, type Landed } from '../flight';
import { Crystals, picture } from '../frost';
import { Struck, type Game } from '../game';
import { needle } from '../needle';
import { surface } from '../psx';
import { spelldb } from '../rows';
import { Shards } from '../shards';
import { smite } from '../smite';
import { BLOW, ICE, Motes, Orb } from '../sorcery';
import { shatter } from '../systems/spell';

const ROW = spelldb['ice-shard'];
/** It is in the air for as long as the row says when it flies all its range, in metres a second. */
const SPEED = ROW.range / (ROW.duration_ms / 1000);
const WORTH = ROW.power / BLOW;
/** How long it holds whom it meets, in seconds. */
const HOLDS = ROW.duration_ms / 1000;
/** How long it is from one hold until the same one can be held again, in seconds: a shard rests for less than it holds. */
export const THAWS = ROW.rehold_ms / 1000;
/** Whether one last held at `was` is held anew at `now`. */
export const holdsAnew = (was: number | undefined, now: number): boolean => was === undefined || now - was >= THAWS;
/** How wide it is as it flies, and how far round it breaks what stands there, in metres. */
const WIDE = 0.06;
const SPLASH = 0.1;
/** How long the light of its breaking is seen, in seconds. */
const BREAKS = 0.35;
const AHEAD = new Vector3(0, 0, 1);
const any = () => Math.random() - 0.5;

/** The splinter, half a metre long, and two that grew out of its side. */
function splinter(): Mesh[] {
	const look = surface({ map: picture(), glow: 0.3, shine: 0.9 });
	const [all, small] = [needle(-0.16, [[-0.07, 0.042], [0.06, 0.05]], 0.36, 5), needle(-0.05, [[0, 0.022]], 0.17, 4)];
	return [new Mesh(all, look), ...[1, -1].map((s) => {
		const m = new Mesh(small, look);
		m.position.set(0.03 * s, 0.02 * s, -0.05);
		m.rotation.set(-0.35 * s, 0.4 * s, 0.6);
		return m;
	})];
}

class Shard implements Look {
	readonly meshes;
	/** Told where one broke, and whether it holds whom it met. */
	lands: ((at: Landed, holds: boolean) => void) | null = null;
	private readonly held = new WeakMap<object, number>();
	private readonly shard: Mesh;
	private readonly parts = splinter();
	private readonly cold = new Orb(ICE);
	private readonly motes = new Motes();
	private readonly ice = new Crystals(24);
	private readonly chips = new Shards(picture(), 1);
	private readonly flight: Flight;
	private readonly turn = new Quaternion();
	private broke: { at: Vector3; t: number } | null = null;

	constructor(private readonly game: Game) {
		this.shard = this.parts[0];
		this.shard.add(...this.parts.slice(1));
		this.shard.frustumCulled = false;
		this.shard.visible = false;
		this.flight = new Flight(game, SPEED, ROW.range, WIDE);
		this.meshes = [this.shard, this.cold.mesh, this.motes.mesh, this.ice.mesh, this.chips.mesh];
	}

	looses({ hand, way }: Caster): void {
		this.flight.throws(hand, way);
		for (let i = 0; i < 10; i++) this.motes.add(hand, new Vector3(any(), any(), any()).multiplyScalar(1.6).addScaledVector(way.clone().normalize(), 1.5), 0.2 + Math.random() * 0.25, 0.005 + Math.random() * 0.007, ICE[i % 2]);
	}

	private breaks(landed: Landed, now: number): void {
		const { chips, game, ice, motes } = this;
		const { at, met, middle, normal } = landed;
		this.broke = { at: middle, t: 0 };
		const floor = (x: number, z: number) => game.ground.ground({ x, z }, 0.1, at.y);
		chips.floor = floor(middle.x, middle.z);
		chips.burst(at, normal, 16, 0, 0.8);
		for (let i = 0; i < 26; i++) motes.add(at, new Vector3(any(), any(), any()).multiplyScalar(4).addScaledVector(normal, 1.6), 0.25 + Math.random() * 0.45, 0.006 + Math.random() * 0.012, ICE[i % 2], 5);
		if (!met) return this.lands?.(landed, false);
		const foe = Struck[met.e];
		if (!holdsAnew(this.held.get(foe), now)) return this.lands?.(landed, false);
		this.held.set(foe, now);
		const { at: foot, size } = foe;
		for (let k = 0; k < 7; k++) {
			const a = (k / 7) * Math.PI * 2 + Math.random() * 0.6;
			const [x, z, r] = [Math.sin(a), Math.cos(a), size * (0.15 + 0.1 * Math.random())];
			const root = new Vector3(foot.x + x * r, 0, foot.z + z * r);
			ice.grow(root.setY(floor(root.x, root.z)), new Vector3(-x * 0.2, 1, -z * 0.2), size * (0.16 + 0.26 * Math.random()), 0.035 + 0.025 * Math.random(), k * 0.012, HOLDS + Math.random() * 0.2);
		}
		this.lands?.(landed, true);
	}

	show(dt: number, now: number, by: Caster, much: number, high: number): Shine | null {
		const { hand } = by;
		const { broke, chips, cold, flight, game, ice, motes, shard } = this;
		if (flight.now) {
			const { at, way: on } = flight.now;
			const from = at.clone();
			const landed = flight.update(dt);
			if (landed) this.breaks(landed, now);
			else for (let i = 0; i < 2; i++) motes.add(from.clone().lerp(at, Math.random()).add(new Vector3(any(), any(), any()).multiplyScalar(0.08)), new Vector3(any() * 0.5, -0.2 - Math.random() * 0.4, any() * 0.5).addScaledVector(on, 1), 0.3 + Math.random() * 0.4, 0.006 + Math.random() * 0.009, ICE[Math.random() < 0.4 ? 0 : 1]);
		}
		const flies = flight.now;
		// What gathers for the next is only to be seen in the hand once the last has broken.
		const holds = !flies && much > 0 && much < 1;
		shard.visible = !!flies || holds;
		if (shard.visible) {
			shard.position.copy(flies?.at ?? hand);
			shard.quaternion.setFromUnitVectors(AHEAD, (flies?.way ?? by.way).clone().normalize()).multiply(this.turn.setFromAxisAngle(AHEAD, now * (flies ? 9 : 3)));
			shard.scale.setScalar(flies ? 1 : 0.1 + 0.5 * much);
		}
		if (flies) cold.at(flies.at, 0.075, flies.way.clone().multiplyScalar(-Math.min(4.5, flies.gone * 5)));
		else cold.mesh.visible = false;
		if (broke && (broke.t += dt / BREAKS) >= 1) this.broke = null;
		motes.update(dt, high);
		ice.update(dt);
		chips.update(dt, game.stage.camera.position);
		if (this.broke) return { at: this.broke.at, reach: 7, tint: ICE[1], much: 1.7 * (1 - this.broke.t) ** 2 };
		if (flies) return { at: flies.at, reach: 5, tint: ICE[1], much: 0.8 };
		return holds ? { at: hand, reach: 4, tint: ICE[1], much: 0.7 * much } : null;
	}

	dispose(): void {
		for (const { geometry, material } of [...this.parts, this.cold.mesh, this.motes.mesh, this.ice.mesh, this.chips.mesh] as Mesh[]) {
			geometry.dispose();
			for (const m of [material].flat()) m.dispose();
		}
	}
}

export const iceShard: Page<Shard> = {
	fills: true,
	stands: false,
	look: (game) => new Shard(game),
	does: (game, look, held) => {
		let worth = WORTH;
		look.lands = ({ at, met, wall, way }, holds) => {
			if (met) {
				smite(game, met.e, met.on.limb, at, way, worth);
				if (holds) held.hold(met.e, HOLDS);
			} else if (!game.outside) shatter(game, wall?.of ?? null, at, way, SPLASH, Math.max(1, Math.round(worth)));
		};
		return { looses: ({ power }) => void (worth = WORTH * power) };
	},
};
