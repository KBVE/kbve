import { Vector3 } from 'three';
import { Body, Enemy, Struck, targets, type Game } from './game';
import type { Limb } from './limbs';
import { learnsDead, learnsWand, practised } from './practice';
import { Spider } from './spider';
import { chip } from './strike';

/** What spells do to those they reach. Only the caster's own page calls these. */

const UP = new Vector3(0, 1, 0);
const BREAST = 0.9;

/** Those within `reach` metres of `from` over the ground, by number: no wall is between, nor a floor. */
export function about(game: Game, { x, y, z }: { x: number; y: number; z: number }, reach: number): number[] {
	const from = new Vector3(x, y + BREAST, z);
	return targets(game).filter((e) => {
		const { at, fallen, middle } = Struck[e];
		return !fallen && Math.hypot(at.x - x, at.z - z) <= reach && Math.abs(at.y - y) < 1.5 && !game.ground.struck(from, middle);
	});
}

/** The limb a spell that meets all of someone tells on: the trunk while there is one. */
export const trunk = (e: number): Limb | undefined => {
	const { limbs } = Struck[e];
	return limbs.find((l) => /chest|body/.test(l.name) && l.health > 0) ?? limbs.find((l) => l.health > 0);
};

/** Hurts someone at a limb, `worth` so many sword blows. Bones come apart by it; flesh stays whole. */
export function smite(game: Game, e: number, limb: Limb, at: Vector3, way: Vector3, worth: number, craft: 'wandcraft' | 'necromancy' = 'wandcraft'): void {
	const foe = Struck[e];
	if (foe.fallen) return;
	(craft === 'wandcraft' ? learnsWand : learnsDead)(game, worth);
	worth *= practised(game, craft);
	foe.hit(way, Math.min(1.6, 0.4 + worth * 0.4), at);
	chip(game, foe, at, way, worth);
	if (foe.cut(limb, worth, way, true) === 'off' && Body[e] && !Body[e].seams.lost(foe.gone, limb.name)) game.gore.sever(foe, Body[e], Body[e].seams.at(limb.name, limb.along(at), foe.gone), way.clone().multiplyScalar(2.5).setY(1.8));
}

/** Smites someone with fire, which burns on at that limb for `long` seconds. */
export function burn(game: Game, e: number, limb: Limb, at: Vector3, way: Vector3, worth: number, long: number): void {
	const foe = Struck[e];
	if (foe.fallen) return;
	const across = new Vector3().crossVectors(way, UP).setLength(limb.r || 0.05);
	game.burning.kindle(foe, limb, long, { a: at.clone().sub(across), b: at.clone().add(across), from: way });
	smite(game, e, limb, at, way, worth);
}

/** How often a wolf that is frozen is shaken again, in seconds: it has no stillness of its own, and the zone lets a shaken one go after 0.45. */
const SHIVERS = 0.33;

/** Those the cold holds, for how much longer, and until each shivers. */
export class Held {
	private readonly all = new Map<number, { of: unknown; left: number; next: number }>();

	constructor(private readonly game: Game) {}

	/** Holds someone where they stand for so long, in seconds. What burns on them goes out. */
	hold(e: number, long: number): void {
		const foe = Struck[e];
		this.game.burning.quench(foe);
		if (foe.fallen) return;
		if (foe instanceof Spider) foe.frozen = true;
		if (foe.kind === 'timber-wolf' || foe.kind === 'cave-spider') this.all.set(e, { of: foe, left: long, next: SHIVERS });
		else if (Enemy[e]) {
			Enemy[e].freeze(long);
			this.game.fray?.turn(e, long);
		}
	}

	update(dt: number): void {
		for (const [e, h] of this.all) {
			const foe = Struck[e];
			if ((h.left -= dt) <= 0 || foe !== h.of || foe.fallen) {
				this.all.delete(e);
				if (h.of instanceof Spider) h.of.frozen = false;
			} else if (!(foe instanceof Spider) && (h.next -= dt) <= 0) {
				h.next += SHIVERS;
				foe.hit(new Vector3(Math.random() - 0.5, 0, Math.random() - 0.5));
			}
		}
	}
}
