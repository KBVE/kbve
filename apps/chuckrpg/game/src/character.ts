import type { Game } from './game';
import { BLADE, WARDS } from './guard';
import { bonus, softened } from './pack';
import { EACH, TRAITS, roomier, trait } from './traits';
import { RUN } from './walker';
import { affinity, charms } from './potency';
import { practised } from './practice';
import { npcdb } from './rows';
import { words, type Word } from './words';

const OWN = npcdb.wayfarer.stats;
/** A blow to show armour by. */
const BLOW = 10;

/** One number of the player's: what it is called, how it is written, and what makes it up. */
export interface Stat {
	name: string;
	much: string;
	why: string;
}
/** One that is spent and comes back: how much of it there is, 0 to 1. */
export interface Pool extends Stat {
	of: 'health' | 'mana' | 'energy' | 'rage';
	share: number;
	back: string;
}
export interface Sheet {
	pools: Pool[];
	/** `on` is the side of the page it stands on. */
	groups: { name: string; on: 0 | 1; stats: Stat[] }[];
}

const percent = (n: number) => `${Math.round(n * 100)}%`;
const seconds = (n: number) => `${Math.round(n * 100) / 100}s`;

/** All that is reckoned with of the player, as the row they start from, what they wear and what they have practised make it. */
export function sheet(game: Pick<Game, 'boons' | 'energy' | 'guard' | 'life' | 'mana' | 'pack' | 'rage' | 'skills'>): Sheet {
	const { boons, energy, guard, life, mana, pack, rage, skills } = game;
	const pool = (of: 'health' | 'mana' | 'energy', at: { now: number; most: number }, back: number, by: (typeof TRAITS)[number]): Pool => ({
		of,
		name: words(`hud.${of}`),
		much: `${Math.ceil(at.now)} / ${Math.round(at.most)}`,
		share: at.most ? Math.min(1, at.now / at.most) : 0,
		back: back ? words('sheet.back', { much: back }) : words('sheet.no_back'),
		why: words('sheet.made_of', { own: Math.round(at.most - pack.total(of) - roomier(skills, by)), worn: pack.total(of), trained: roomier(skills, by), trait: words(`traits.${by}`) }),
	});
	const [armor, attack] = [pack.armour, pack.attack];
	const by = pack.shield ? WARDS[pack.shield] : pack.sword && !pack.staff ? BLADE : null;
	const stat = (key: 'armor' | 'kept' | 'attack' | 'strength' | 'holds' | 'mends' | 'covers' | 'turns' | 'walks' | 'power' | 'pace', much: string, why: string = words(`sheet.${key}_why` as Word)): Stat => ({ name: words(`sheet.${key}`), much, why });
	const with_ = [...(pack.staff ? [pack.staff] : []), ...charms(pack)];
	const spells = with_.reduce((n, ref) => n + bonus(ref, 'spell_power'), 0);
	const schools = (['fire', 'ice', 'holy', 'arcane', 'shadow', 'lightning'] as const).map((s) => [s, with_.reduce((n, ref) => n + affinity(ref, s), 0)] as const).filter(([, much]) => much);
	return {
		pools: [
			pool('health', life, OWN.hp_regen, 'strength'),
			pool('mana', mana, OWN.mp_regen, 'intelligence'),
			pool('energy', energy, OWN.ep_regen, 'agility'),
			{ of: 'rage', name: words('sheet.rage'), much: percent(rage.now), share: rage.now, back: words('sheet.rage_back'), why: words('sheet.rage_why') },
		],
		groups: [
			{
				name: words('sheet.traits'),
				on: 1,
				stats: [
					...TRAITS.map((t): Stat => ({ name: words(`traits.${t}`), much: String(trait(skills, t)), why: words(`traits.${t}_why`, { each: EACH }) })),
					stat('pace', `${Math.round(RUN * 10) / 10} m/s`),
				],
			},
			{
				name: words('sheet.blows'),
				on: 1,
				stats: [
					stat('attack', String(attack)),
					...(pack.sword && !pack.staff ? [stat('strength', percent(pack.edge * boons.edge * practised(game, 'swordsmanship')))] : []),
					stat('armor', String(armor), words('sheet.armor_why', { blow: BLOW, left: Math.max(1, Math.round(softened(BLOW, armor))) })),
					stat('kept', percent(1 - softened(1, armor))),
				],
			},
			...(by ? [{
				name: words('sheet.guard'),
				on: 0 as const,
				stats: [
					stat('holds', `${Math.round(guard.left * by.much)} / ${by.much}`),
					stat('mends', String(by.mends)),
					stat('covers', `${Math.round((Math.acos(by.wide) * 180) / Math.PI)}°`),
					stat('turns', seconds(by.times)),
					stat('walks', percent(by.walks)),
				],
			}] : []),
			{
				name: words('sheet.spells'),
				on: 1,
				stats: [stat('power', percent((1 + spells) * practised(game, 'wandcraft'))), ...schools.map(([s, much]): Stat => ({ name: words(`pack.schools.${s}`), much: percent((1 + spells + much) * practised(game, s === 'shadow' ? 'necromancy' : 'wandcraft')), why: words('sheet.school_why') }))],
			},
		],
	};
}
