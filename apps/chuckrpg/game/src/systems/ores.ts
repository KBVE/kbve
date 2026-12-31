import { BufferAttribute, Mesh, type Scene, type ShaderMaterial } from 'three';
import { LOOT, VEIN, claim } from '../claims';
import type { Game } from '../game';
import { inks } from '../gear';
import { litter } from '../litter';
import { Rock } from '../outcrop';
import { surface } from '../psx';
import { mapdb } from '../rows';
import { casts } from '../shadow';
import { stain } from '../stain';
import type { Ore } from '../valley';
import { LOOKS, VEINS, named, respent, spent, type Vein, type Working } from '../vein';

/** How long a worked vein is rubble before its seam shows again, in seconds, which it never does with the player by. */
const GONE: number = mapdb['ore-seam'].respawn_time_secs;
/** How near the player comes before a seam is laid out to be seen. */
export const SEEN = 20;
/** How near a cave's rock is made, which is past the fog, and how far off it is let go, in metres. */
const MADE = 30;
const KEPT = 45;

/** A vein, its rock, the cracks on it, whether it is drawn as worked out, and how the work on it stands. */
export interface Dug {
	v: Vein;
	rock: Rock;
	seam: Mesh;
	gone: boolean;
	work: Working | null;
}

/** The veins of the valley or of the dungeon, and which of them are worked out. */
export interface Ores {
	readonly all: readonly Dug[];
	/** What the cracks of a seam and the ore out of it are drawn with. */
	ink(ore: Ore): ShaderMaterial;
	update(dt: number, now: number): void;
	spent(d: Dug): boolean;
	/** Has `gains` go to the player once the vein is theirs. It is so from the first they get out of it, and rubble to all others from then on. */
	yields(d: Dug, gains: () => void): void;
	/** The player has worked one out. */
	works(d: Dug): void;
}

// As the arrows are drawn, so that no new program is made for it.
const inked = () => {
	const map = inks();
	const by = new Map<number, ShaderMaterial>();
	return (ore: Ore): ShaderMaterial => {
		const { glow = 0 } = LOOKS[ore];
		if (!by.has(glow)) by.set(glow, surface({ map, smooth: true, shine: 0.25, glow }));
		return by.get(glow)!;
	};
};

/** Whose the veins are that the player gets ore out of. `rubble` tells whether one is so to who does not hold it, and `makes` has it be. */
export function holds(game: Parameters<typeof claim>[0], name: (d: Dug) => string, rubble: (d: Dug) => boolean, makes: (d: Dug) => void): Pick<Ores, 'spent' | 'yields' | 'works'> {
	const had = new Set<Dug>();
	const asked = new Map<Dug, (() => void)[]>();
	return {
		spent: (d) => (rubble(d) && !had.has(d)) || (asked.has(d) && d.gone),
		yields(d, gains) {
			// It has grown whole again since, and may be another's.
			if (had.has(d) && !rubble(d)) had.delete(d);
			if (had.has(d)) return gains();
			const waits = asked.get(d);
			if (waits) return void waits.push(gains);
			const all = [gains];
			asked.set(d, all);
			claim(
				game,
				name(d),
				(made) => {
					asked.delete(d);
					if (!made) return;
					makes(d);
					if (!d.gone) had.add(d);
					for (const one of all) one();
				},
				'online.first',
			);
		},
		works: (d) => void had.delete(d),
	};
}

function dug(v: Vein, ink: ShaderMaterial): Dug {
	const seam = new Mesh(undefined, ink);
	seam.visible = false;
	return { v, rock: new Rock(v), seam, gone: false, work: null };
}

const stained = ({ rock: { geometry, at, v } }: Dug) => geometry.setAttribute('aStain', new BufferAttribute(new Float32Array(at.flatMap((p) => stain(v, p))), 4));

/** Those out in the valley, of the mountains' own `rock`. The zone keeps them for all who are there. */
export function outcrops(game: Game, scene: Scene, rock: ShaderMaterial): Ores {
	const ink = inked();
	const all = VEINS.map((v) => dug(v, ink(v.ore)));
	for (const d of all) {
		stained(d);
		scene.add(casts(new Mesh(d.rock.geometry, rock)), d.seam);
	}
	scene.add(new Mesh(litter(VEINS), rock));
	/** How long each has left as rubble. */
	const rubble = respent(game.resumes?.outside?.veins, GONE);
	/** When each that the zone told of is whole again, by `now`, or 0; and which the player worked out, as a save has no others. */
	const till = VEINS.map(() => 0);
	const own = rubble.map((left) => left > 0);
	game.keeps.push((save) => void (save.outside!.veins = spent(rubble.map((left, i) => (own[i] ? left : 0)))));
	return {
		all,
		ink,
		update(dt, now) {
			game.lodes?.take().forEach((left, name) => {
				const i = VEINS.findIndex((v) => named(v) === name);
				if (i < 0 || !(left > 0)) return;
				rubble[i] = Math.min(GONE, left);
				till[i] = now + rubble[i];
			});
			VEINS.forEach((v, i) => {
				if (!rubble[i]) return;
				const far = Math.hypot(v.x - game.feet.x, v.z - game.feet.z);
				// The zone's go by its clock, whatever is open or wherever the player was.
				rubble[i] = Math.max(far > SEEN ? 0 : 1e-3, till[i] ? till[i] - now : rubble[i] - dt);
				if (rubble[i]) return;
				till[i] = 0;
				own[i] = false;
			});
		},
		...holds(
			game,
			(d) => VEIN + named(d.v),
			(d) => rubble[all.indexOf(d)] > 0,
			(d) => {
				const i = all.indexOf(d);
				rubble[i] = GONE;
				own[i] = true;
			},
		),
	};
}

/** Those in the walls of the caves near the player, a rock made at a time. They are marked as worked, which the zone tells all who are there of, and forgets once nobody has been near for long. */
export function hollows(game: Game, scene: Scene): Ores {
	const { feet, stuff, warren } = game;
	const ink = inked();
	const rock = surface({ map: stuff.uniforms.map.value, relief: { map: stuff.uniforms.uRelief.value, deepest: stuff.uniforms.uDeepest.value }, stained: true });
	const all: Dug[] = [];
	const meshes = new Map<Dug, Mesh>();
	const ids = new Map<Dug, string>();
	/** How long each stays rubble for a player alone, in seconds. */
	const left = new Map<string, number>();
	return {
		all,
		ink,
		update(dt) {
			for (const d of [...all]) {
				if (Math.hypot(d.v.x - feet.x, d.v.z - feet.z) < KEPT) continue;
				const mesh = meshes.get(d)!;
				scene.remove(mesh, d.seam);
				mesh.geometry.dispose();
				d.seam.geometry.dispose();
				all.splice(all.indexOf(d), 1);
				meshes.delete(d);
				ids.delete(d);
			}
			const had = new Set(ids.values());
			const next = warren.veins(feet, MADE).find((v) => !had.has(v.id));
			if (next) {
				const d = dug(next, ink(next.ore));
				stained(d);
				const mesh = new Mesh(d.rock.geometry, rock);
				scene.add(mesh, d.seam);
				all.push(d);
				meshes.set(d, mesh);
				ids.set(d, next.id);
			}
			if (game.host) return left.clear();
			for (const id of warren.worked) if (id.includes(',vein ') && !left.has(id)) left.set(id, GONE);
			for (const [id, was] of left) {
				const d = all.find((d) => ids.get(d) === id);
				const by = d && Math.hypot(d.v.x - feet.x, d.v.z - feet.z) < SEEN;
				const now = Math.max(by ? 1e-3 : 0, was - dt);
				if (now) left.set(id, now);
				else {
					left.delete(id);
					warren.worked.delete(id);
				}
			}
		},
		...holds(
			game,
			(d) => LOOT + ids.get(d)!,
			(d) => warren.worked.has(ids.get(d)!),
			(d) => void warren.worked.add(ids.get(d)!),
		),
	};
}
