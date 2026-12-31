import type { Game, System } from '../game';
import { words } from '../words';

/** Has harm add to the player's rage, and lets it go again. */
export function rages({ life, pack, rage }: Game): System {
	let taken = life.taken;
	let told = false;
	return (dt) => {
		if (!dt) return;
		if (life.taken > taken) rage.smarts(life.taken - taken, life.most);
		taken = life.taken;
		if (life.dead !== null) rage.ends();
		rage.update(dt);
		if (rage.full && !told) pack.news.push(words('news.rage_full'));
		told = rage.full;
	};
}
