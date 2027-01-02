import type { Object3D, Vector3 } from 'three';
import type { Coat } from './blood';
import type { Kind } from './figures';
import type { Limb } from './limbs';
import type { Blow } from './sever';

/** Anyone or anything that can be struck, whatever it is: what a sword, a spell or a thrown leg asks of it. */
export interface Target {
	readonly kind: Kind | 'bone-triceratops' | 'cave-spider' | 'timber-wolf';
	readonly at: Vector3;
	readonly figure: Object3D;
	readonly blood: Coat;
	/** The sum of the bits of what it has lost, and the limbs it still has. */
	readonly gone: number;
	readonly limbs: Limb[];
	readonly hits: number;
	readonly middle: Vector3;
	/** No part of it is further from its middle, in metres. */
	readonly size: number;
	/** Whether a blade meets it as an upright post before it meets a limb. */
	readonly post: boolean;
	readonly bleeds: boolean;
	/** Set once it is down for good. */
	readonly fallen: unknown;
	/** How far from falling it is, 1 to 0. */
	readonly left: number;
	/** `way` is the way the blow travels, `force` how many sword blows it is worth, and `by` a body by its number, or null for the player. */
	hit(way: Vector3, force?: number, at?: Vector3, by?: number | null): void;
	/** What it wears is worth, as the player's armour is; none if it wears nothing. */
	readonly armour?: number;
	/** Takes `harm` from a limb, less what it wears keeps off unless `through`. One that comes off is still to be lost, with lose(); one that `hangs` does not. */
	cut(limb: Limb, harm: number, across: Vector3, through?: boolean, hangs?: boolean): Blow;
	lose(cut: number, way: Vector3): void;
}
