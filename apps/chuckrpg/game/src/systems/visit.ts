import type { Game } from '../game';
import { turnTo } from '../bookpage';
import { toggle } from '../menu';
import { isLeaf, type Tab } from '../tabs';
import { open } from './chart';

/** The page that is open, if one is. */
export const at = ({ book, map, menu }: Pick<Game, 'book' | 'map' | 'menu'>): Tab | null => (map ? 'map' : menu ? 'pack' : (book?.leaf ?? null));

/** Opens a page in place of whichever is open, with the pointer where it was, or shuts it if it is that one. */
export function visit(game: Game, tab: Tab): void {
	const was = at(game);
	const from = game.menu ?? game.book;
	if (game.menu) toggle(game);
	if (game.book && (was === tab || !isLeaf(tab))) game.book = null;
	game.map = null;
	if (was === tab) return;
	if (tab === 'map') open(game);
	else if (tab === 'pack') toggle(game);
	else turnTo(game, tab);
	const now = game.menu ?? game.book;
	if (now && from) [now.x, now.y] = [from.x, from.y];
}
