import { Vector3 } from 'three';
import { LOOT, claim } from '../claims';
import { looked, type Game } from '../game';
import { PORTRAIT, nameFor } from '../pack';
import { PROPS, type Prop } from '../props';
import { prop } from '../sources';
import { takes } from '../tally';
import { words } from '../words';

/** The painting on a wall that the player looks at and could take down. */
export function hung(game: Game): Prop | null {
	if (game.outside || game.carries || game.hands.gathers || game.hands.move || game.aims.archer.phase !== 'rest') return null;
	const prop = looked(game);
	return prop?.kind === 'painting' ? prop : null;
}

export const middleOf = (p: Prop) => new Vector3(p.x, p.y! + PROPS.painting.h / 2, p.z);

/** Takes it off its wall, if there is room for it. */
export function unhang(game: Game, p: Prop): void {
	const { pack, warren } = game;
	if (!warren.standing(p) || warren.worked.has(p.id)) return;
	if (!pack.fits(PORTRAIT)) return void pack.news.push(words('news.no_room', { item: nameFor(PORTRAIT) }));
	claim(
		game,
		LOOT + p.id,
		(made) => {
			if (!made) return;
			warren.strip(p);
			takes(prop(warren.seed, p.id), () => void (pack.add(PORTRAIT, 1, p.which) && pack.thrown.push({ ref: PORTRAIT, count: 1, print: p.which })));
		},
		'online.first',
	);
}
