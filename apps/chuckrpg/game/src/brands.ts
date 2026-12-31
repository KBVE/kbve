import { Group, Mesh, Quaternion, Vector3, type Matrix4, type Object3D, type ShaderMaterial } from 'three';
import { flame } from './fire';
import type { Foe, Item } from './foe';
import { Loose } from './verlet';
import type { Footing } from './walker';
import { torch as stick } from './joinery';
import type { Thing } from './lying';

/** Where below its flame a torch is held, and where its head and its foot are, in metres. */
export const HELD = 0.33;
const HEAD = 0.07;
const FOOT = 0.46;
/** How far off one in a fist lands best, how thick it is, and what of it strikes. */
const CLUB = { reach: 1, r: 0.06, edge: [-0.2, 0.06] as [number, number] };
/** How large its flame is beside someone's sword, where it would hide them. */
export const SMALL = 0.55;
const GRAVITY = 9.8;
const UP = new Vector3(0, 1, 0);

/** Light that goes about: where it is, and how much of it there is, 0 to 1. */
export interface Glow {
	at: Vector3;
	lit: number;
	/** Whether others are to have a lamp before it. */
	yields?: boolean;
	/** For a candle, how brightly and how far it lights beside a torch that is carried. */
	small?: number;
	/** Its colour, if not a torch's. */
	tint?: Vector3;
}

/** A torch that is on no wall and not the player's. */
export interface Brand {
	item: Item;
	glow: Glow;
	/** How it lies or flies, or null while someone has it. */
	body: Loose | null;
	holder: Foe | null;
	/** Whether it has come to rest since it was let go. */
	rests: boolean;
	/** Who threw it: a body by its number, or null for the player; and whom it has met on its way. */
	by: number | null;
	met: Set<number | 'player'>;
	last: Vector3;
	/** What it is to the zone, if it is there or on its way there, or is called if the player laid it for themselves alone. */
	of?: Thing;
	pile?: string;
}

/** The torches that lie about, fly, or are in a foe's fist. */
export class Brands {
	readonly all: Brand[] = [];

	constructor(
		private readonly world: Object3D,
		private readonly level: Footing,
		private readonly looks: { stick: ShaderMaterial; fire: ShaderMaterial },
		/** Where a sword is in a hand. */
		private readonly grip: Matrix4,
	) {}

	/** The same for another place, which has its own. */
	elsewhere(world: Object3D, level: Footing): Brands {
		return new Brands(world, level, this.looks, this.grip);
	}

	private static readonly shapes: { stick?: Mesh['geometry']; flame?: Mesh['geometry'] } = {};

	figure(): Object3D {
		const { shapes } = Brands;
		const burns = new Mesh((shapes.flame ??= flame()), this.looks.fire);
		burns.position.y = -0.11;
		burns.frustumCulled = false;
		return new Group().add(new Mesh((shapes.stick ??= stick()), this.looks.stick), burns);
	}

	/** One thrown from where its flame is, its head toward `stem`. */
	toss(at: Vector3, stem: Vector3, way: Vector3, by: number | null = null): Brand {
		const mesh = this.figure();
		mesh.position.copy(at);
		mesh.quaternion.setFromUnitVectors(UP, stem.clone().normalize());
		this.world.add(mesh);
		const brand: Brand = { item: { mesh, torch: true, ...CLUB }, glow: { at: at.clone(), lit: 1 }, body: null, holder: null, rests: false, by, met: new Set(), last: at.clone() };
		this.all.push(brand);
		this.loosen(brand, way, by);
		return brand;
	}

	/** Lets go of one where it is. */
	private loosen(brand: Brand, way: Vector3, by: number | null): void {
		const { mesh } = brand.item;
		this.world.attach(mesh);
		mesh.scale.setScalar(1);
		const stem = UP.clone().applyQuaternion(mesh.quaternion);
		const [head, foot] = [HEAD, FOOT].map((down) => mesh.position.clone().addScaledVector(stem, -down));
		// Its head goes first, so that it turns over.
		const body = new Loose([{ at: head, r: 0.055 }, { at: foot, r: 0.022 }], [{ a: 0, b: 1 }], [way.clone().multiplyScalar(1.15), way.clone().multiplyScalar(0.8)], this.level);
		Object.assign(brand, { body, holder: null, rests: false, by, last: head.clone() });
		brand.met.clear();
	}

	/** Puts one that is in nobody's hand in a fist: the left, if there is a sword in the right. */
	give(brand: Brand, foe: Foe): void {
		if (!brand.body || foe.brand || foe.item?.torch) return;
		[brand.body, brand.holder] = [null, foe];
		if (foe.item) foe.carry(brand.item, this.grip);
		else foe.hold(brand.item, this.grip);
		// A hand's own measure is not the room's.
		brand.item.mesh.translateY(HELD * brand.item.mesh.scale.y);
	}

	/** Has a torch in someone's right hand be in their left. */
	shifts(foe: Foe): void {
		if (!foe.item?.torch) return;
		const { item } = foe;
		foe.item = null;
		foe.carry(item, this.grip);
		item.mesh.translateY(HELD * item.mesh.scale.y);
	}

	/** Has whoever holds one throw it so that it comes down on `to`, at `fast` metres a second. */
	hurl(foe: Foe, to: Vector3, by: number, fast: number): void {
		const brand = this.all.find((b) => b.holder === foe);
		if (!brand || !foe.release()) return;
		const way = to.clone().sub(brand.item.mesh.getWorldPosition(new Vector3()));
		const t = Math.max(0.05, Math.hypot(way.x, way.z) / fast);
		way.divideScalar(t).y += (GRAVITY * t) / 2;
		this.loosen(brand, way, by);
	}

	/** Takes one out of the room. */
	remove(brand: Brand): void {
		brand.item.mesh.removeFromParent();
		this.all.splice(this.all.indexOf(brand), 1);
	}

	/** Moves one that nobody holds `by`. */
	shift(brand: Brand, by: Vector3): void {
		brand.body?.shift(by);
		for (const at of [brand.item.mesh.position, brand.glow.at, brand.last]) at.add(by);
	}

	/** Those on the floor that can be picked up. */
	lying(): Brand[] {
		return this.all.filter((b) => b.body && b.rests);
	}

	update(dt: number): void {
		const own = new Quaternion();
		for (const brand of this.all) {
			const { glow, holder, item: { mesh } } = brand;
			glow.yields = !!holder?.brand;
			mesh.children[1]?.scale.setScalar(glow.yields ? SMALL : 1);
			if (holder && (holder.fallen || (holder.brand ? !holder.deft : holder.item !== brand.item))) {
				if (holder.brand) holder.brand = null;
				else holder.release();
				this.loosen(brand, new Vector3(), null);
			}
			if (brand.body) {
				const [head, foot] = brand.body.points;
				brand.last.copy(head.at);
				brand.body.update(dt);
				brand.rests ||= brand.body.still;
				const stem = head.at.clone().sub(foot.at).normalize();
				mesh.quaternion.setFromUnitVectors(UP, stem);
				mesh.position.copy(head.at).addScaledVector(stem, HEAD);
				glow.at.copy(mesh.position);
			} else mesh.getWorldPosition(glow.at).addScaledVector(UP.clone().applyQuaternion(mesh.getWorldQuaternion(own)), 0.05);
			glow.at.y += 0.12;
		}
	}
}
