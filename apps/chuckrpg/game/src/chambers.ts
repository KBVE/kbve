import { bottle, BOTTLES } from './bottle';
import type { Glow } from './brands';
import { BURNT, candle, tall, tongue } from './candle';
import { hewn, SPIRES } from './cavern';
import { Lattice, marked, type Skin } from './decal';
import { BLOCK, CELL, type Spot } from './dungeon';
import { coffin, husk, slot } from './crypt';
import { grown, rack, spill, taper, vat } from './tallow';
import { Ferns } from './ferns';
import { flame } from './fire';
import { type Dead, HEAPS } from './heap';
import { altar, arch, barrel, BOOKS, bowl, bulge, cracked, grand, leaf, post, sconce, shelf, shown, stool, table, vase, well, WELL } from './joinery';
import { lathe } from './lathe';
import { chance, courses, type Litter } from './masonry';
import { HUNG, painting } from './painting';
import { battered, type Dent, gash } from './parts';
import { DEEP, type Flame, faced, fronts, JAMB, LEAF, LINTEL, type Prop, type PropKind, PROPS } from './props';
import { Builder, HIGH, Tile } from './room';
import { ahead, casts, unseen } from './shadow';
import { FLOORS } from './floors';
import { frame, stationOf } from './lift';
import { built, bureau, settle } from './station';
import { floorOf, levelOf, stairs, within } from './stairs';
import { cuts } from './marks';
import { bench, bunk, flat, rope, slab } from './quarters';
import { boxed, key, SIGHT, Warren } from './warren';
import { disc, Rings, sheet, water } from './water';
import { Group, type Material, Matrix4, Mesh, type Object3D, Quaternion, Vector3 } from 'three';

/** The colour of the water in a well by a fire. */
const WELLS = [0.05, 0.13, 0.13] as const;
/** How near a block is built in one go, for it could be seen, in metres; and how many rows of cells of any other a frame. */
const SEEN = 15;

const ROWS = 3;

/** How brightly and how far a candle lights beside a torch that is carried. */
const CANDLELIGHT = 0.45;

/** How far a leaf turns, and how fast, in radians and radians a second. */
const WIDE = 1.5;
const SWING = 3.6;
const SLAM = 12;

/** A fire as it is drawn, with what holds it if that can be taken too. */
interface Lamp {
	mesh: Mesh;
	stand: Mesh | null;
	of: Flame;
}
const both = ({ mesh, stand }: Lamp) => (stand ? [mesh, stand] : [mesh]);

/** How far a draught leans flames over, in radians. */
const DRAUGHT = 0.5;

/** Which of its kind a spire is. */
const grew = (p: Prop) => Math.floor(chance(p.x * 10, p.z * 10, 75) * SPIRES.length);

let HUSK: Builder | null = null;

/** The drawn part of a warren. */
export class Chambers {
	readonly group = new Group();
	private readonly built = new Map<string, { walls: Mesh; ferns: Mesh | null; pool: Mesh | null; lattice: Lattice | null; bones: Map<string, Mesh>; flames: Lamp[]; props: Map<string, Object3D>; candles: Map<string, { glow: Glow; flame: Mesh }>; doors: { prop: Prop; leaves: Mesh[] }[] }>();
	private readonly shapes: Record<Exclude<PropKind, 'door' | 'wall' | 'candle' | 'shelf' | 'bottle' | 'painting' | 'spire' | 'taper' | 'trunk'>, Mesh['geometry']>;
	/** A leaf with its hinge at the origin, reaching along +x. */
	private readonly leaf = leaf();
	/** Doors that are in no block. */
	private readonly gates: { prop: Prop; leaves: Mesh[] }[] = [];
	private readonly cracked: Record<string, Mesh['geometry']> = Object.fromEntries([0, 1].flatMap((a) => [0, 1].map((b) => [`${a}${b}`, cracked([a, b])])));
	/** What blows have done to each prop that still stands, kept when its block is let go. */
	private readonly dents = new Map<string, (Dent & { mark: Mesh | null })[]>();
	private readonly gash = gash();
	private readonly rocking = new Map<Object3D, { about: Vector3; t: number; rest: Quaternion }>();
	private readonly flame = flame();
	/** The block that is being built. */
	private begun: { k: string; work: Generator<void, void> } | null = null;
	private readonly sconce = sconce();
	private readonly bowl = bowl();
	private readonly bottles = Array.from({ length: BOTTLES }, (_, k) => bottle(k));
	private readonly paintings = Array.from({ length: HUNG }, (_, k) => painting(k));
	private readonly spires = SPIRES.map((b) => b.build());
	private readonly shelves = BOOKS.map(shelf);
	private readonly candle = BURNT.map(candle);
	private readonly tongue = tongue();
	private readonly tapers = [0, 1, 2].map((k) => taper(k).build());
	/** The torches that were put up, by their ids. */
	private readonly brim = disc(WELL.inner, WELL.stands, WELL.round);
	private readonly springs: Material;
	private readonly hung = new Map<string, Lamp>();
	/** What bones of a name look like, if not as all do. */
	worn: (id: string) => Material | undefined = () => undefined;

	constructor(
		private readonly warren: Warren,
		private readonly material: Material,
		private readonly fire: Material,
		private readonly dead: Dead | null = null,
		/** What torches, their irons and the bowls of fire are drawn with. */
		readonly wrought = material,
		readonly ferns = new Ferns(material),
		/** The rings on all water, and what that is drawn with. */
		readonly rings = new Rings(),
		readonly wet: Material = water(rings),
	) {
		this.springs = water(rings, WELLS);
		const shape = (kind: Exclude<PropKind, 'door'>, tile: 1 | 2) => new Builder().box(0, 0, 0, PROPS[kind].w, PROPS[kind].h, PROPS[kind].w, tile, 0.8).build();
		this.shapes = { crate: battered('crate', []), barrel: barrel(), chest: battered('chest', []), pillar: shape('pillar', Tile.brick), altar: altar(), vase: lathe(new Builder(), { outline: vase(PROPS.vase.w / 2, PROPS.vase.h), round: 8, tile: Tile.clay }).build(), table: table(), jug: lathe(new Builder(), { outline: vase(0.085, PROPS.jug.h), round: 7, tile: Tile.clay }).build(), stool: stool(), well: well(), coffin: coffin().build(), bunk: bunk(), bench: bench(), desk: bureau(), settle: settle(), slab: slab(), rope: rope(), vat: vat().build(), rack: rack().build() };
	}

	/** Whether all that can be seen from somewhere is built. */
	whole(at: Spot): boolean {
		return this.warren.near(at).every(({ bx, bz }) => this.built.has(key(bx, bz)));
	}

	get size(): number {
		return this.built.size;
	}

	/** Builds missing blocks, nearest first: at most `most` whole ones a call, or a part of one that is out of sight, so that a frame never waits long. Those about `next`, where the player may soon be, come last. */
	update(at: Spot, most = 1, next: Spot | null = null): void {
		const about = next ? [at, next] : [at];
		const busy = most === 1 && this.warren.scout(...about);
		const later = next ? this.warren.near(next).map((b) => ({ ...b, far: Infinity })) : [];
		for (const { bx, bz, far } of [...this.warren.near(at), ...later]) {
			if (most <= 0) break;
			const k = key(bx, bz);
			if (this.built.has(k)) continue;
			if (this.begun?.k !== k) this.begun = { k, work: this.build(bx, bz) };
			const whole = most > 1 || far < SEEN;
			if (busy && !whole) break;
			let done = false;
			for (let n = 0; !done && (whole || n < ROWS); n++) done = !!this.begun.work.next().done;
			if (!done) break;
			this.begun = null;
			most--;
		}
		const keep = new Set(about.flatMap((p) => this.warren.near(p, SIGHT + 8)).map((b) => key(b.bx, b.bz)));
		for (const k of this.built.keys()) {
			if (!keep.has(k)) this.raze(k);
		}
		this.warren.forget(...about);
	}

	private raze(k: string): void {
		const b = this.built.get(k);
		if (!b) return;
		this.group.remove(b.walls, ...(b.ferns ? [b.ferns] : []), ...(b.pool ? [b.pool] : []), ...b.bones.values(), ...b.flames.flatMap(both), ...b.props.values());
		b.walls.geometry.dispose();
		b.pool?.geometry.dispose();
		if (b.ferns) this.ferns.drop(b.ferns);
		this.built.delete(k);
	}

	/** Has a block built again, as things that were broken in it are whole. */
	renew(k: string): void {
		if (this.begun?.k === k) this.begun = null;
		for (const id of this.dents.keys()) if (id.startsWith(`${k},`)) this.dents.delete(id);
		this.raze(k);
	}

	/** The level as it is drawn, for what is to lie on it. Rock is broken back and sloped out from its flat faces; what stands in the rooms is not. */
	readonly skin: Skin = (lo, hi, each) => {
		const middle = { x: (lo.x + hi.x) / 2, z: (lo.z + hi.z) / 2 };
		for (const { bx, bz } of this.warren.near(middle, CELL)) {
			const b = this.built.get(key(bx, bz));
			if (!b) continue;
			b.lattice ??= new Lattice(b.walls.geometry);
			// A cave's floor and walls are as far off the flat as they are drawn.
			each(b.walls.geometry, null, b.lattice.under(lo, hi), floorOf(bx).cave ? 0.3 : 0.16, 0.45);
			for (const p of this.warren.block(bx, bz).props) {
				const reach = CELL / 2 + 0.1;
				if (p.x + reach < lo.x || p.x - reach > hi.x || p.z + reach < lo.z || p.z - reach > hi.z || this.warren.swung(p) || (p.on && p.kind !== 'painting')) continue;
				b.props.get(p.id)?.traverse((o) => {
					if (!(o instanceof Mesh) || o.geometry === this.tongue || !marked(o.geometry)) return;
					o.updateWorldMatrix(true, false);
					each(o.geometry, o.matrixWorld, Array.from({ length: o.geometry.index!.count / 3 }, (_, t) => t * 3), 0.2, 0.05);
				});
			}
		}
	};

	/** A leaf's turn when its door is `open` radians round; the far leaf is the near one the other way about. */
	private angle(p: Prop, end: number, open: number): number {
		// A turned door's own z is the room's -x.
		const way = p.turned ? -open : open;
		return end < 0 ? -way : Math.PI + way;
	}

	/** A door's two leaves, if it is built: each has its hinge at its origin and reaches along its +x. */
	leaves(p: Prop): Mesh[] {
		for (const { doors } of [...this.built.values(), { doors: this.gates }]) for (const d of doors) if (d.prop.id === p.id) return d.leaves;
		return [];
	}

	private door(p: Prop): { door: Group; leaves: Mesh[] } {
		const door = new Group();
		door.position.set(p.x, p.y ?? 0, p.z);
		if (p.turned) door.rotation.y = -Math.PI / 2;
		const leaves = [-1, 1].map((end) => {
			const mesh = new Mesh(this.leaf, this.material);
			mesh.position.x = end * LEAF;
			mesh.rotation.y = this.angle(p, end, this.warren.turned(p) * WIDE);
			door.add(mesh);
			return mesh;
		});
		return { door, leaves };
	}

	/** Makes a door that is in no block, its leaves to fill an opening `w` wide and `h` high. */
	hang(p: Prop, w: number, h: number): Group {
		const { door, leaves } = this.door(p);
		door.scale.y = h / LINTEL;
		// Each by itself, or it would be longer open than shut.
		for (const leaf of leaves) {
			leaf.scale.x = w / (LEAF * 2);
			leaf.position.x *= leaf.scale.x;
		}
		this.gates.push({ prop: p, leaves });
		return door;
	}

	/** How far open that stands, 0 to 1. */
	ajar(p: Prop): number {
		return Math.min(1, Math.abs(this.leaves(p)[0]?.rotation.y ?? 0) / WIDE);
	}

	/** Moves what was struck back to rest. */
	swing(dt: number): void {
		for (const [mesh, rock] of this.rocking) {
			rock.t += dt;
			const left = rock.t < 0.5 ? Math.exp(-9 * rock.t) : 0;
			mesh.quaternion.setFromAxisAngle(rock.about, 0.13 * left * Math.sin(rock.t * 26)).multiply(rock.rest);
			if (!left) this.rocking.delete(mesh);
		}
	}

	/** Moves every door toward where it was pushed. */
	turn(dt: number): void {
		for (const { doors } of [...this.built.values(), { doors: this.gates }])
			for (const { prop, leaves } of doors) {
				const want = this.angle(prop, -1, this.warren.turned(prop) * WIDE);
				const now = leaves[0].rotation.y;
				if (now === want) continue;
				const most = (this.warren.slammed(prop) ? SLAM : SWING) * dt;
				const next = now + Math.min(most, Math.max(-most, want - now));
				leaves[0].rotation.y = next;
				leaves[1].rotation.y = Math.PI - next;
			}
	}

	/** Puts out the fires that have burnt down, and shows the torches where they hang now. */
	burn(): void {
		for (const { flames } of this.built.values()) for (const f of flames) for (const m of both(f)) m.visible = this.warren.burns(f.of);
		const { hung } = this.warren;
		for (const [id, lamp] of this.hung) {
			if (hung.some((t) => t.id === id)) continue;
			this.group.remove(...both(lamp));
			this.hung.delete(id);
		}
		for (const t of hung) {
			if (this.hung.has(t.id)) continue;
			const lamp = this.light(t);
			this.group.add(...both(lamp));
			this.hung.set(t.id, lamp);
		}
	}

	/** The candles that burn, wherever it is built. */
	candles(): Glow[] {
		return [...this.built.values()].flatMap((b) => [...b.candles.values()].map((c) => c.glow));
	}

	/** Which way a candle's flame leans where there is a draught, in its own axes, in radians. */
	private leans(flame: Mesh, at: Spot): [number, number] {
		if (flame.userData.leans) return flame.userData.leans;
		const to = this.warren.draught(at.x);
		const way = to ? new Vector3(to.x - at.x, 0, to.z - at.z).setLength(DRAUGHT) : new Vector3();
		// What it stands on may be turned.
		if (flame.parent) way.applyQuaternion(flame.parent.getWorldQuaternion(new Quaternion()).invert());
		const leans: [number, number] = [way.x, way.z];
		flame.userData.leans = leans;
		return leans;
	}

	/** Sways every candle's flame. */
	flutter(now: number): void {
		const one = (flame: Mesh, at: Spot, size: number, slow: number) => {
			const own = at.x * 3 + at.z;
			const [x, z] = this.leans(flame, at);
			const t = now * slow;
			flame.rotation.x = z + 0.13 * Math.sin(t * 2.3 + own) * Math.sin(t * 5.1 + own);
			flame.rotation.z = -x + 0.13 * Math.sin(t * 1.9 + own * 2) * Math.sin(t * 6.3);
			flame.scale.y = size * (1 + 0.14 * Math.sin(t * 9 + own) * Math.sin(t * 3.7 + own));
		};
		for (const { candles, flames } of this.built.values()) {
			for (const { glow, flame } of candles.values()) one(flame, glow.at, 1, 1);
			for (const { mesh, of } of flames) if (of.wax) one(mesh, of, grown(of.y), 0.6);
		}
	}

	/** A lit candle, from its flame down. */
	private lit(p: Prop): { stick: Mesh; glow: Glow; flame: Mesh } {
		const which = Math.floor(Math.abs(Math.sin(p.x * 5 + p.z * 11)) * BURNT.length) % BURNT.length;
		const stick = new Mesh(this.candle[which], this.wrought);
		stick.userData.long = BURNT[which];
		stick.position.set(p.x, p.y! + tall(BURNT[which]), p.z);
		stick.rotation.y = p.x * 3 + p.z;
		const flame = new Mesh(this.tongue, this.wrought);
		stick.add(flame);
		return { stick, flame, glow: { at: stick.position.clone().add(new Vector3(0, 0.04, 0)), lit: 1, small: CANDLELIGHT } };
	}

	private light(t: Flame): Lamp {
		if (t.wax) {
			const [mesh, stand] = [new Mesh(this.tongue, this.wrought), new Mesh(this.tapers[Math.floor(chance(t.x * 10, t.z * 10, 86) * this.tapers.length)], this.wrought)];
			for (const m of [mesh, stand]) {
				m.position.set(t.x, t.y, t.z);
				m.scale.setScalar(grown(t.y));
			}
			stand.rotation.y = t.x * 3;
			return { mesh, stand, of: t };
		}
		const mesh = new Mesh(this.flame, this.fire);
		mesh.position.set(t.x, t.y - (t.altar ? 0.24 : 0.11), t.z);
		if (t.altar) mesh.scale.setScalar(1.4);
		if (t.hangs) mesh.scale.setScalar(2.4);
		if (t.altar) return { mesh, stand: null, of: t };
		const stand = new Mesh(t.hangs ? this.bowl : this.sconce, this.wrought);
		stand.position.set(t.x, t.y, t.z);
		if (!t.hangs) stand.rotation.y = Math.atan2(ahead(t).x, ahead(t).z);
		return { mesh, stand, of: t };
	}

	/** The bones that lie within `reach` of somewhere. */
	lying(at: Vector3, reach: number): Mesh[] {
		return [...this.built.values()].flatMap(({ bones }) => [...bones.values()].filter((m) => m.parent && m.position.distanceTo(at) < reach));
	}

	/** What a heap is drawn as while it lies. */
	heap(id: string): Object3D[] {
		return [...this.built.values()].flatMap(({ bones }) => bones.get(id) ?? []).filter((m) => m.parent);
	}

	/** Takes away a heap that gets up. */
	stir(id: string): void {
		this.warren.risen.add(id);
		for (const { bones } of this.built.values()) bones.get(id)?.removeFromParent();
	}

	/** Rocks a prop that a blow at `on` going `way` has not broken, and leaves its marks, a cut too if a blade went `along` it. */
	dent(p: Prop, on: Vector3, way: Vector3, along?: Vector3): void {
		const mesh = this.built.get(p.id.split(',', 2).join())?.props.get(p.id);
		if (!(mesh instanceof Mesh) || p.kind === 'wall') return;
		const rest = this.rocking.get(mesh)?.rest ?? mesh.quaternion.clone();
		mesh.quaternion.copy(rest);
		this.rocking.set(mesh, { about: new Vector3(way.z, 0, -way.x).normalize(), t: 0, rest });
		const back = rest.clone().invert();
		const own = { on: on.clone().sub(mesh.position).applyQuaternion(back), way: way.clone().applyQuaternion(back), mark: null as Mesh | null };
		if (along && p.kind !== 'shelf') {
			const [w, d] = [(PROPS[p.kind].long ?? PROPS[p.kind].w) / 2, PROPS[p.kind].w / 2];
			const face = own.way.clone().setY(0).negate().normalize();
			// Out to the side that was struck.
			const round = p.kind === 'barrel';
			if (!round) face.set(Math.abs(face.x) * d > Math.abs(face.z) * w ? Math.sign(face.x) : 0, 0, Math.abs(face.x) * d > Math.abs(face.z) * w ? 0 : Math.sign(face.z));
			const at = round ? face.clone().multiplyScalar(bulge(own.on.y / PROPS.barrel.h) + 0.016) : new Vector3(face.x ? face.x * (w + 0.012) : own.on.x, 0, face.z ? face.z * (d + 0.012) : own.on.z);
			const run = along.clone().applyQuaternion(back);
			run.addScaledVector(face, -run.dot(face)).normalize();
			own.mark = new Mesh(this.gash, this.material);
			// All of a table that stands in a blade's way is the edge of its top.
			own.mark.position.copy(at).setY(p.kind === 'table' ? PROPS.table.h - 0.025 : own.on.y);
			if (p.kind === 'table') run.set(-face.z, 0, face.x);
			own.mark.quaternion.setFromRotationMatrix(new Matrix4().makeBasis(run, face.clone().cross(run), face));
		}
		this.dents.set(p.id, [...(this.dents.get(p.id) ?? []), own]);
		this.scar(p, mesh);
	}

	/** Puts on a prop what has been done to it. */
	private scar(p: Prop, mesh: Mesh): void {
		const dents = this.dents.get(p.id);
		if (!dents) return;
		for (const { mark } of dents) if (mark) mesh.add(mark);
		if (p.kind !== 'crate' && p.kind !== 'barrel' && p.kind !== 'chest') return;
		if (mesh.geometry !== this.shapes[p.kind]) mesh.geometry.dispose();
		mesh.geometry = battered(p.kind, dents);
	}

	/** What a prop is drawn as, without what stands on it. */
	drawn(p: Prop): Object3D[] {
		const mesh = this.built.get(p.id.split(',', 2).join())?.props.get(p.id);
		return mesh ? [mesh, ...(this.dents.get(p.id) ?? []).flatMap(({ mark }) => mark ?? [])] : [];
	}

	/** Takes a broken prop away, and returns it as it stood. */
	drop(p: Prop): Object3D | undefined {
		const { props, candles } = this.built.get(p.id.split(',', 2).join()) ?? {};
		candles?.delete(p.id);
		const mesh = props?.get(p.id);
		if (mesh) {
			this.group.attach(mesh);
			this.group.remove(mesh);
		}
		props?.delete(p.id);
		if (this.dents.delete(p.id) && mesh instanceof Mesh && mesh.geometry !== this.shapes[p.kind as 'crate']) mesh.geometry.dispose();
		return mesh;
	}

	/** Nothing of it is there until the end, when it is as the block is by then. */
	private *build(bx: number, bz: number): Generator<void, void> {
		const block = this.warren.block(bx, bz);
		const still = new Builder();
		const props = new Map<string, Object3D>();
		const candles = new Map<string, { glow: Glow; flame: Mesh }>();
		const doors: { prop: Prop; leaves: Mesh[] }[] = [];
		for (const p of block.props) {
			if (p.kind === 'door') {
				// The frame outlasts its door.
				const box = (along: number, y: number, w: number, h: number) => still.box(p.x + (p.turned ? 0 : along), y, p.z + (p.turned ? along : 0), p.turned ? DEEP : w, h, p.turned ? w : DEEP, Tile.brick);
				box(JAMB / 2 - CELL / 2, 0, JAMB, LINTEL);
				box(CELL / 2 - JAMB / 2, 0, JAMB, LINTEL);
				box(0, LINTEL, CELL, HIGH - LINTEL);
				// A timber edge round the opening, a little proud of the stone or the two would flicker.
				for (const end of [-1, 1]) post(still, boxed(p, end * (LEAF + 0.05), 0, 0.12, LINTEL - 0.01, DEEP + 0.06));
				still.box(p.x, LINTEL - 0.01, p.z, p.turned ? DEEP + 0.06 : LEAF * 2 + 0.22, 0.13, p.turned ? LEAF * 2 + 0.22 : DEEP + 0.06, Tile.timber);
			}
			if (p.kind === 'coffin') slot(still, p, !!p.turned);
			if (p.id === block.tomb) still.paste((HUSK ??= husk()), new Vector3(p.x, 0, p.z), (p.turned ? Math.PI / 2 : 0) + (fronts(p) < 0 ? Math.PI : 0));
			if (p.kind === 'spire') still.paste(SPIRES[grew(p)], new Vector3(p.x, p.y ?? 0, p.z), p.x * 7);
			if (p.kind === 'pillar') still.box(p.x, 0, p.z, PROPS[p.kind].w, PROPS[p.kind].h, PROPS[p.kind].w, Tile.brick, 0.8);
		}
		const { cave, works } = floorOf(bx);
		if (works) yield* spill(still, block, bx * BLOCK, bz * BLOCK, (x, z) => !this.warren.taken(x, z) && !this.warren.stair(x, z) && !this.warren.lift(x, z) && !block.torches.some((t) => Math.floor(t.x / CELL) === x && Math.floor(t.z / CELL) === z));
		if (block.hall) grand(still, block.hall, cave);
		for (const a of block.arches) arch(still, a);
		for (const s of stairs(this.warren.seed, bx, bz)) cuts(still, s);
		for (const f of block.flats ?? []) flat(still, f);
		const { shaft } = this.warren;
		if (shaft && bz === shaft.bz && within(bx) === shaft.own) {
			frame(still, shaft, levelOf(bx));
			built(still, stationOf(shaft, levelOf(bx)), this.warren.open, FLOORS.length);
		}
		const litter: Parameters<Litter>[] = [];
		const green: Parameters<Litter>[] = [];
		if (cave) yield* hewn(still, this.warren.rock, this.warren.open, this.warren.taken, bx * BLOCK, bz * BLOCK, BLOCK, this.warren.lid, this.warren.bed, (...bone) => litter.push(bone), (...fern) => green.push(fern));
		const stone = yield* courses(this.warren.open, this.warren.filled, this.warren.taken, bx * BLOCK, bz * BLOCK, BLOCK, still, this.warren.high, (...bone) => litter.push(bone), (...fern) => green.push(fern), this.warren.stair, cave, this.warren.fails, this.warren.lift);
		yield;
		const walls = new Mesh(stone, this.material);
		const ferns = this.ferns.plant(green);
		yield;
		for (const p of block.props) {
			if (!this.warren.standing(p)) continue;
			if (p.kind === 'door') {
				const { door, leaves } = this.door(p);
				doors.push({ prop: p, leaves });
				props.set(p.id, door);
				continue;
			}
			// It is drawn with its flame.
			if (p.kind === 'taper' || p.kind === 'trunk') continue;
			if (p.kind === 'pillar' || p.kind === 'spire') {
				const mesh = new Mesh(p.kind === 'spire' ? this.spires[grew(p)] : this.shapes.pillar, this.material);
				mesh.position.set(p.x, 0, p.z);
				if (p.kind === 'spire') mesh.rotation.y = p.x * 7;
				walls.add(unseen(mesh));
				continue;
			}
			const burning = p.kind === 'candle' ? this.lit(p) : null;
			if (burning) candles.set(p.id, burning);
			const mesh = burning?.stick ?? new Mesh(p.kind === 'painting' ? this.paintings[p.which!] : p.kind === 'bottle' ? this.bottles[p.which!] : p.kind === 'wall' ? this.cracked[shown(p).join('')] : p.kind === 'shelf' ? this.shelves[Math.floor(Math.abs(Math.sin(p.x * 3 + p.z * 7)) * 997) % this.shelves.length] : this.shapes[p.kind as 'jug'], p.kind === 'bottle' ? this.wrought : this.material);
			if (p.which !== undefined) mesh.userData.which = p.which;
			if (!burning) mesh.position.set(p.x, p.y ?? 0, p.z);
			if (p.turned) mesh.rotation.y = Math.PI / 2;
			if (faced(p.kind) && fronts(p) < 0) mesh.rotation.y += Math.PI;
			// Few still hang straight.
			if (p.kind === 'painting') mesh.rotation.z = 0.11 * Math.sin(p.x * 5 + p.z * 9) ** 3;
			// No two alike.
			if (p.kind === 'vase') mesh.scale.y = 0.85 + 0.2 * Math.abs(Math.sin(p.x * 7 + p.z * 3));
			this.scar(p, mesh);
			props.set(p.id, mesh);
			const under = p.on && props.get(p.on);
			// It rocks with what it stands on.
			if (under) {
				mesh.position.sub(under.position).applyAxisAngle(new Vector3(0, 1, 0), -under.rotation.y);
				if (!burning) mesh.rotation.y = 0.4;
				under.add(mesh);
			}
		}
		const bones = new Map<string, Mesh>();
		const lay = (from: Dead['litter'] | undefined, pick: number, at: Vector3, turn: number, id: string) => {
			if (!from) return;
			const mesh = new Mesh(from[Math.floor(pick * from.length)], this.worn(id) ?? this.dead!.look);
			mesh.name = id;
			mesh.position.copy(at);
			mesh.rotation.y = turn;
			bones.set(id, mesh);
			return mesh;
		};
		for (const h of block.heaps) {
			if (this.warren.risen.has(h.id)) continue;
			lay(this.dead?.heaps, h.which / HEAPS, new Vector3(h.x, 0, h.z), h.turn, h.id)?.add(unseen(new Mesh(this.dead!.shades[h.which], this.dead!.look)));
		}
		litter.forEach(([at, turn, pick], i) => lay(this.dead?.litter, pick, at, turn, `${bx},${bz},b${i}`));
		const flames = (block.torches as Flame[]).map((t) => this.light(t));
		for (const m of props.values()) casts(m).traverse((o) => o instanceof Mesh && o.geometry === this.tongue && o.layers.set(0));
		for (const p of block.props) if (p.kind === 'well') props.get(p.id)?.add(new Mesh(this.brim, this.springs));
		const pool = block.pools ? new Mesh(sheet(block.pools, bx, bz), this.wet) : null;
		this.group.add(walls, ...(ferns ? [ferns] : []), ...(pool ? [pool] : []), ...bones.values(), ...flames.flatMap(both), ...[...props.values()].filter((m) => !m.parent));
		this.built.set(key(bx, bz), { walls, ferns, pool, lattice: null, bones, flames, props, candles, doors });
	}
}
