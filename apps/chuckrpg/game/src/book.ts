import type { Object3D, Vector3 } from 'three';
import type { Game } from './game';
import type { Held } from './smite';
import type { Spell, Written } from './sorcery';
import { barrier } from './spells/barrier';
import { boneSpear } from './spells/bone-spear';
import { cleave } from './spells/cleave';
import { corpseBurst } from './spells/corpse-burst';
import { darkMending } from './spells/dark-mending';
import { dismiss } from './spells/dismiss';
import { enrage } from './spells/enrage';
import { heal } from './spells/heal';
import { holyShield } from './spells/holy-shield';
import { iceShard } from './spells/ice-shard';
import { ignite } from './spells/ignite';
import { lightningBolt } from './spells/lightning-bolt';
import { raiseDead } from './spells/raise-dead';
import { rally } from './spells/rally';
import { summonMinion } from './spells/summon-minion';
import { venomBolt } from './spells/venom-bolt';
import { whirlwind } from './spells/whirlwind';

/** A light for `at`, how far it reaches, in metres, its colour, and how much of it there is. */
export interface Shine {
	at: Vector3;
	reach: number;
	tint: readonly [number, number, number];
	much: number;
}

/** Whoever casts: the hand it gathers over, the way to what they look at from there, and where they stand. `own` is whether it is the player. */
export interface Caster {
	hand: Vector3;
	way: Vector3;
	foot: Vector3;
	own: boolean;
	/** How often another player has been hurt, as far as their page has told. */
	hurts?: number;
	/** How many times as strong what they hold makes it: 1 with a bare hand. */
	power: number;
}

/** What is seen of a spell, whoever casts it. It changes nothing in play. */
export interface Look {
	readonly meshes: Object3D[];
	/** How far round the body of another who casts it is turned, in radians. */
	readonly turned?: number;
	/** It is let go, or is whole; `much` is how far it had gathered. */
	looses(by: Caster, much: number): void;
	/** Called every frame, in the hand or not: `much` is how far it has gathered, 0 when it has not. `high` is how many pixels high the picture is. */
	show(dt: number, now: number, by: Caster, much: number, high: number): Shine | null;
	/** Whether what it raised is on its feet, as another player's page tells: called every frame, whatever is in the hand. */
	stays?(up: boolean, by: Caster): void;
	dispose(): void;
}

/** What a spell does. Only on the page of whoever casts it. */
export interface Does {
	/** Why it cannot be cast now, as a key of the news, before anything is spent. */
	no?(): Parameters<typeof import('./words').words>[0] | null;
	looses(by: Caster, much: number): void;
	update?(dt: number, now: number): void;
}

export interface Page<L extends Look = Look> {
	/** Whether it is done as it is whole, or is held and thrown as the hand lets go. */
	fills: boolean;
	/** How little of one that is thrown can be: less goes out in the hand. */
	least?: number;
	/** How long it gathers, in seconds, where its row's cast time is something else. */
	gathers?: number;
	/** Whether the caster has to stand still for it. */
	stands: boolean;
	look(game: Game): L;
	does(game: Game, look: L, held: Held): Does;
	/** What another's spell does for the player themselves, once it is let go. It may only help them. */
	given?(game: Game, by: Caster): void;
}
const page = <L extends Look>(p: Page<L>) => p as unknown as Page;

export const BOOK: Record<Written, Page> = {
	heal: page(heal),
	'holy-shield': page(holyShield),
	barrier: page(barrier),
	'ice-shard': page(iceShard),
	'venom-bolt': page(venomBolt),
	ignite: page(ignite),
	'lightning-bolt': page(lightningBolt),
	'summon-minion': page(summonMinion),
	whirlwind: page(whirlwind),
	cleave: page(cleave),
	rally: page(rally),
	enrage: page(enrage),
	'raise-dead': page(raiseDead),
	'bone-spear': page(boneSpear),
	'corpse-burst': page(corpseBurst),
	'dark-mending': page(darkMending),
	dismiss: page(dismiss),
};
export const written = (s: Spell): s is Written => s in BOOK;
