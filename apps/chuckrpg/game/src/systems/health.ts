import type { Game, System } from '../game';
import { DARK } from '../health';
import { wakes } from '../wakes';

/** Reddens the view when the player is hurt, darkens it when they die, and takes them to where the dead come back. */
export function health(game: Game): System {
	const { feet, keys, life, me } = game;
	const veil = document.body.appendChild(document.createElement('div'));
	veil.style.cssText = 'position:fixed;inset:0;opacity:0;pointer-events:none';
	let drawn = '';

	return (dt) => {
		if (life.update(dt)) {
			Object.assign(feet, wakes(game), { rise: 0 });
			me.pitch = 0;
		}
		if (life.dead !== null) keys.clear();
		const dark = life.dead === null ? 0 : Math.min(1, life.dead / (DARK * 0.6));
		const red = Math.max(0, 0.45 - life.since);
		const look = `${dark.toFixed(2)} ${red.toFixed(2)}`;
		if (look === drawn) return;
		drawn = look;
		veil.style.background = dark ? '#000' : '#a01008';
		veil.style.opacity = String(dark || red);
	};
}
