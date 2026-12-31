import { arrayed, sworded } from '../ally';
import { STARTS } from '../pack';
import { outfit } from '../belongings';
import { bodies, Carries, Enemy, here, In, Side, type Game } from '../game';
import { RISEN, told } from '../risen';
import { home } from '../systems/foes';

/** Those who go with the player where they are, and are on their feet, by their numbers. */
export const band = (game: Game): number[] => bodies(game).filter((e) => Side[e] === 'ally' && !Enemy[e].fallen);

/** Where they are and what they do, as `ZoneClient.band` has them. */
export const goes = (all: number[], hounds: Game['hounds'] = []): Float64Array =>
	Float64Array.from([
		...all.flatMap((e) => {
			const { at, figure, seat, step, stowed, struck } = Enemy[e];
			return [e, at.x, at.y, at.z, figure.rotation.y, Number(seat?.much === 1), struck, step, 0, Number(stowed)];
		}),
		...hounds.flatMap(({ at, bites, e, hound, leapt }) => [e, at.x, at.y, at.z, hound.yaw, 0, bites, Number(leapt), 0, 0]),
	]);

/** The wolves the player has raised that are on their feet. */
export const pack = (game: Game): Game['hounds'] => game.hounds.filter(({ e, hound }) => !hound.fallen && In[e] === here(game));

/** What is seen of them, a line each as `ZoneClient.look` has them. */
export const looks = (game: Game, all: number[]): string[] => [
	...all.map((e) => {
		const { gone, item, kind } = Enemy[e];
		if (RISEN.has(Enemy[e])) return [e, told(kind, RISEN.get(Enemy[e]) ?? null), gone, item && !item.torch ? STARTS : '', Carries[e] ? outfit(Carries[e]).join(',') : ''].join('\t');
		return [e, kind, gone, item && !item.torch ? (sworded(game.pack.kept, home(e)) ?? '') : '', outfit(...arrayed(game.pack.kept, home(e))).join(',')].join('\t');
	}),
	...pack(game).map(({ e, hound }) => [e, told('wolf', hound.husk.coat), hound.gone, '', ''].join('\t')),
];
