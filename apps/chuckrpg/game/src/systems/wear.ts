import { Vector3 } from 'three';
import type { Game } from '../game';
import { dress } from '../menu';
import { OFF, slot, type Ref } from '../pack';
import { Tile } from '../room';
import { isShield, made } from '../shield';
import { USES } from '../wear';

/** What is worn against blows. */
const ARMOR = ['head', 'chest', 'legs', 'hands', 'feet', 'back'];
/** How far off a shield comes apart, in metres, in how many pieces, and how far that throws the view, in radians. */
const AHEAD = 0.6;
const PIECES = 34;
const JOLT = 0.06;

/** Wears what is in a slot. Returns what it was, if that was the end of it. */
export function wears(game: Game, on: string, much: number): Ref | null {
	const { feet, jolt, me, pack, shards } = game;
	const gone = pack.tire(on, much);
	if (!gone) return null;
	dress(game);
	if (isShield(gone) && slot(gone) === OFF) {
		const way = new Vector3(-Math.sin(me.yaw), 0, -Math.cos(me.yaw));
		const at = new Vector3(feet.x, feet.y + 1.25, feet.z).addScaledVector(way, AHEAD);
		const iron = made(gone).plated !== undefined;
		shards.burst(at, way, PIECES, Tile.timber);
		shards.burst(at, way, iron ? PIECES : PIECES / 3, Tile.steel);
		game.blocking = false;
		jolt.x = JOLT;
	}
	return gone;
}

/** A blow got through to the player: all they wear against one suffers by it. */
export function dents(game: Game): void {
	for (const on of ARMOR) wears(game, on, USES.hurt);
}
