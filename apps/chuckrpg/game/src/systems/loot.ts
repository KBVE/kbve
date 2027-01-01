import { Mesh, Vector3 } from 'three';
import { LOOT, claim } from '../claims';
import { applePage, isApple } from '../apples';
import type { Spot } from '../dungeon';
import type { Game, System } from '../game';
import { GEAR, MADE, inks, leant } from '../gear';
import { lobsterPage } from '../lobster';
import { strewn, strews } from '../lying';
import { crushed, lockOf } from '../lock';
import { HANGS, haul, out, pieces, type Drops, type Item } from '../loot';
import { PHOTO, PORTRAIT, SWORD, TORCH, kind, nameFor, slot, type Ref, type Some } from '../pack';
import { HUNG } from '../painting';
import { PRINTS } from '../polaroid';
import { surface } from '../psx';
import { SHARED } from '../save';
import { Spares } from '../spares';
import { isStaff } from '../staves';
import { CLEAN, isShield, made } from '../shield';
import { swordPage } from '../sword';
import { PROPS } from '../props';
import { prop, ready, sourced } from '../sources';
import { takes, tally } from '../tally';
import { words } from '../words';
import { emptied } from './thieving';

type Look = ReturnType<typeof surface> | ReturnType<typeof surface>[];

/** How many looks are kept that nothing has any more: one made again may stop the game for as long as the first. */
const KEPT = 64;
/** What is alike to see has one name. Of a print past those there are, all are alike. */
export const named = ({ ref, print = 0 }: Pick<Item, 'ref' | 'print'>): string => (ref === PHOTO ? `${ref} ${Math.min(print, PRINTS.length)}` : ref === PORTRAIT ? `${ref} ${print % HUNG}` : ref);

/** Lets things of the player's fall, or throws them, once `does` has taken them out of where they were. */
export function lets({ drops, lying }: Pick<Game, 'drops' | 'lying'>, all: readonly Some[], does: () => void, at: Spot, high: number, toward?: Spot): void {
	const each = pieces(all);
	const things = lying.lets(each, does, at);
	if (tally.counts) drops.toss(at, high, each, things, toward, lying.pile);
	else drops.spill(at, high, all, toward);
}

/** Has what lies about fall and lie, throws down what the pack is rid of, and picks up what the player comes upon. */
export function falls(game: Pick<Game, 'drops' | 'feet' | 'lying' | 'me' | 'pack' | 'warren'>, dt: number): void {
	const { drops, feet, lying, me, pack, warren } = game;
	if (pack.thrown.length) {
		const [all, ahead] = [[...pack.thrown], { x: -Math.sin(me.yaw) * 2.6, z: -Math.cos(me.yaw) * 2.6 }];
		lets(game, all, () => void pack.thrown.splice(0), feet, feet.y + 1, ahead);
	}
	drops.update(dt, feet, (ref, print, wear, sigil, from, item) => {
		const adds = (count: number) => pack.add(ref, count, print, wear, sigil);
		const left = item.of ? lying.take(item.of, adds) : takes(from && sourced(from, warren.seed), () => adds(item.count), from?.by, item.pile);
		if (left === null) return false;
		item.count = left;
		if (left) pack.news.push(words('news.no_room', { item: nameFor(ref) }));
		return !left;
	});
	lying.update(dt);
}

/** What broken things let fall, drawn until it is picked up, and the count of what has been. */
export function loot(game: Game): System {
	const { arrows, brands, drops, keeps, later, pack, polaroids, resumes, stage, thefts, walls, warren } = game;
	strews(game, (at) => game.ground.ground(at, 0, 0), resumes?.drops);
	keeps.push((save) => void save.drops.push(...strewn({ arrows, brands, drops })));
	ready(warren.seed);
	const map = inks();
	const steel = swordPage();
	const plain = surface({ map, glow: 0.25, shine: 0.3 });
	const rare = surface({ map, glow: 0.5, shine: 0.6 });
	const brand = surface({ map: walls, glow: 0.6, wrought: MADE });
	// Sooty iron on a dark floor would be walked past.
	brand.uniforms.uTint.value.setScalar(2.2);
	const framed = surface({ map: walls, glow: 0.4 });
	/** Shields are of the torch's wood and iron, what is painted of one apart. */
	const board = (paint: [number, number, number] = [1, 1, 1]) => {
		const of = surface({ map: walls, glow: 0.45, wrought: CLEAN });
		of.uniforms.uTint.value.setRGB(...paint).multiplyScalar(1.5);
		return of;
	};
	const shared = new Set([plain, rare, brand, framed]);
	const looks = new Spares<[Mesh['geometry'], Look]>(KEPT, ([geometry, like], name) => {
		geometry.dispose();
		for (const one of [like].flat()) if (!shared.has(one)) one.dispose();
		const [ref, print] = name.split(' ');
		if (ref === PHOTO) polaroids.frees(Number(print));
	});
	// Drawn once at the start, or the first to fall would stop the game to compile it.
	for (const early of [new Mesh(...looks.takes(TORCH, () => [GEAR[TORCH](), brand])), new Mesh(GEAR.coin(), plain)]) {
		early.visible = false;
		stage.world.add(early);
		later.push(early);
	}
	/** Each is made when the first of its kind falls. */
	const look = ({ ref, print = 0 }: Item): [Mesh['geometry'], Look] => {
		const fine = kind(ref).rarity !== 'common';
		const like: Look = isShield(ref) ? [board(), board(made(ref).paint)].slice(0, made(ref).paint ? 2 : 1) : ref === PHOTO ? surface({ map: polaroids.of(print).map, glow: 0.5 }) : ref === PORTRAIT ? framed : ref === 'lobster' ? surface({ map: lobsterPage(), glow: 0.4, shine: 0.6 }) : isApple(ref) ? surface({ map: applePage(), glow: 0.4, shine: 0.6 }) : slot(ref) === SWORD && !isStaff(ref) ? surface({ map: steel, tint: fine ? 0x78c4ff : 0xffffff, glow: fine ? 0.5 : 0.25, shine: 1.2 }) : fine ? rare : plain;
		return [ref === PORTRAIT ? leant(print) : GEAR[ref](), Array.isArray(like) && like.length < 2 ? like[0] : like];
	};
	/** What is drawn of those in the dungeon, and of those out of it. */
	const all = new Map<Drops, Map<Item, Mesh>>();

	warren.broke = (p) => {
		if (p.kind === 'wall') pack.news.push(words('news.vault'));
		drops.stir();
		const opened = emptied(game, p);
		const locked = !opened && lockOf(p) !== null;
		if (locked) pack.news.push(words('lock.crushed'));
		const all = opened ? [] : out(prop(warren.seed, p.id), locked ? crushed(p) : haul(p));
		if (all.length) claim(game, LOOT + p.id, (made) => made && drops.spill(p, (p.y ?? 0) + PROPS[p.kind].h * 0.6, all), 'online.first');
	};

	warren.mended = (block) => {
		for (const id of thefts.opened) if (id.startsWith(`${warren.seed}:${block},`)) thefts.opened.delete(id);
		if (warren.seed === SHARED) tally.renews('prop', block);
		game.chambers.renew(block);
	};
	warren.wrecked = (p) => {
		drops.stir();
		const was = game.chambers.drop(p);
		if (was) game.wreck.scatter(p.kind, was, new Vector3(p.x, (p.y ?? 0) + PROPS[p.kind].h * 0.6, p.z), new Vector3(0, 0, 0.1));
	};

	return (dt, now) => {
		const { drops } = game;
		const shown = all.get(drops) ?? new Map<Item, Mesh>();
		all.set(drops, shown);
		falls(game, dt);
		const here = new Set(drops.items);
		for (const [item, mesh] of shown) {
			if (here.has(item)) continue;
			mesh.removeFromParent();
			looks.leaves(named(item));
			shown.delete(item);
		}
		for (const item of drops.items) {
			let mesh = shown.get(item);
			if (!mesh) {
				mesh = new Mesh(...looks.takes(named(item), () => look(item)));
				stage.scene.add(mesh);
				shown.set(item, mesh);
			}
			const sunk = drops.sunk(item);
			mesh.position.copy(item.at);
			mesh.position.y -= sunk * HANGS;
			mesh.scale.setScalar(1 - sunk);
			mesh.rotation.y = now * 3 + item.at.x * 5;
		}
	};
}
