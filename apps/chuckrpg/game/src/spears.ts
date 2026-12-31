import { Quaternion, Vector3 } from 'three';
import type { Foe } from './foe';
import { Enemy, In, Side, those, type Game } from './game';
import { TALL as SMALL } from './golem';
import { SPEARS } from './rival';
import { PROPS } from './props';
import { TILES, Tile } from './room';
import { Shards } from './shards';
import { Motes, SHADOW } from './sorcery';
import { spear } from './spells/bone-spear';
import { meets, pierce } from './strike';
import { COMES } from './swing';
import { comes, wounds } from './systems/shot';
import { tip } from './systems/rival';
import { batter } from './wreck';

/** How many there can be, how fast each goes, in metres a second, how far, and how wide it is, in metres. */
const MANY = 6;
const FAST = 12;
const RANGE = 22;
const WIDE = 0.06;
const LARGE = 1.25;
/** What it costs to ward one off, and how hard it goes into those who fight beside the player, as an arrow does, 0 to 1. */
const COST = 26;
const PULL = 0.7;
const AHEAD = new Vector3(0, 0, 1);
const any = () => Math.random() - 0.5;

/** The spears of bone that necromancers throw, each seen from when it forms over the staff until it breaks. */
export class Spears {
	readonly meshes;
	private readonly all = Array.from({ length: MANY }, () => ({ mesh: spear(), at: new Vector3(), way: new Vector3(), gone: Infinity, by: null as number | null }));
	private readonly forming = Array.from({ length: 2 }, () => spear());
	private readonly motes = new Motes();
	private readonly chips: Shards;
	private readonly turn = new Quaternion();
	private next = 0;

	constructor(private readonly game: Game) {
		this.chips = new Shards(game.stuff.uniforms.map.value, TILES);
		for (const parts of [...this.all.map((s) => s.mesh), ...this.forming]) {
			parts[0].add(...parts.slice(1));
			parts[0].frustumCulled = parts[0].visible = false;
		}
		this.meshes = [...this.all.map((s) => s.mesh[0]), ...this.forming.map((f) => f[0]), this.motes.mesh, this.chips.mesh];
	}

	/** `by` is who threw it, if they are moved here. */
	throws(from: Vector3, to: Vector3, by: number | null = null): void {
		const s = this.all[this.next++ % MANY];
		s.at.copy(from);
		s.way.copy(to).sub(from).normalize();
		[s.gone, s.by] = [0, by];
		for (let i = 0; i < 14; i++) this.motes.add(from, new Vector3(any(), any(), any()).multiplyScalar(1.8).addScaledVector(s.way, 2), 0.3 + Math.random() * 0.3, 0.008 + Math.random() * 0.008, SHADOW[i % 2]);
	}

	/** Whether one meets anything from `from` to `to`, and what it does to that. */
	private lands(from: Vector3, to: Vector3, way: Vector3, by: number | null): Vector3 | null {
		const { game } = this;
		const wall = game.ground.struck(from, to);
		const stop = wall?.at ?? to;
		const on = meets(game, from, stop, WIDE, those(game, 'dungeon').filter((e) => Side[e] === 'ally' && !Enemy[e].fallen));
		const end = on?.on.at ?? stop;
		const minion = game.minions.find(({ e, at }) => In[e] === 'dungeon' && ((k) => Math.hypot(from.x + way.x * k - at.x, from.z + way.z * k - at.z) < 0.4 && from.y + way.y * k < at.y + SMALL + 0.3)(Math.min(from.distanceTo(end), Math.max(0, (at.x - from.x) * way.x + (at.z - from.z) * way.z))));
		if (minion) {
			minion.hurt(SPEARS, way.clone().setY(0).normalize());
			return end.clone().lerp(from, 0.5);
		}
		const me = !game.outside && game.life.dead === null && game.awake ? comes(game, from, end) : null;
		if (me) {
			wounds(game, way, SPEARS, COST);
			return me;
		}
		if (on) {
			pierce(game, on.e, on.on.limb, on.on.at, way, PULL, by);
			return on.on.at;
		}
		if (wall?.of && PROPS[wall.of.kind].blows && !wall.of.gate) batter(game, wall.of, wall.at, way);
		return wall?.at ?? null;
	}

	update(dt: number, high: number, throwers: readonly Foe[]): void {
		const { chips, forming, game, motes } = this;
		for (const s of this.all) {
			const [shaft] = s.mesh;
			shaft.visible = s.gone < RANGE;
			if (!shaft.visible) continue;
			const to = s.at.clone().addScaledVector(s.way, FAST * dt);
			const met = dt ? this.lands(s.at, to, s.way, s.by) : null;
			if (met) {
				const back = s.way.clone().negate();
				chips.floor = game.ground.ground(met, 0.1, s.at.y);
				chips.burst(met.clone().addScaledVector(back, 0.1), back, 16, Tile.bone, 0.9);
				for (let i = 0; i < 16; i++) motes.add(met, new Vector3(any(), any(), any()).multiplyScalar(3).addScaledVector(back, 1.2), 0.3 + Math.random() * 0.4, 0.008 + Math.random() * 0.01, SHADOW[i % 2], 4);
				s.gone = Infinity;
				shaft.visible = false;
				continue;
			}
			s.at.copy(to);
			s.gone += FAST * dt;
			shaft.position.copy(to);
			shaft.scale.setScalar(LARGE);
			shaft.quaternion.setFromUnitVectors(AHEAD, s.way).multiply(this.turn.setFromAxisAngle(AHEAD, s.gone));
			for (let i = 0; dt && i < 2; i++) motes.add(to.clone().add(new Vector3(any(), any(), any()).multiplyScalar(0.1)), s.way.clone().multiplyScalar(1.5), 0.35, 0.009 + Math.random() * 0.01, SHADOW[1]);
		}
		forming.forEach(([shaft], i) => {
			const foe = throwers.filter((f) => (f.draws ?? 0) > 0 && f.draws! < COMES)[i];
			shaft.visible = !!foe;
			if (!foe) return;
			const much = foe.draws! / COMES;
			const { y } = foe.figure.rotation;
			shaft.position.copy(tip(foe)).y += 0.12;
			shaft.quaternion.setFromUnitVectors(AHEAD, new Vector3(Math.sin(y), 0, Math.cos(y)));
			shaft.scale.set(0.2 + 0.8 * much, 0.2 + 0.8 * much, 0.1 + 0.9 * much).multiplyScalar(LARGE);
		});
		motes.update(dt, high);
		chips.update(dt, game.stage.camera.position);
	}
}
