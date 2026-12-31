import { heavens } from '../day';
import type { Game, System } from '../game';

/** How fast the air goes over the land at its calmest and at its strongest, in metres a second. */
const SPEED = [0.8, 5];

/** Which way the wind blows, as an angle round from east toward south, and how hard, 0 to 1, \`hours\` after the first midnight. It turns and rises over a few hours. */
export function blows(hours: number): { way: number; strength: number } {
	const strength = 0.45 + 0.3 * Math.sin(hours / 2.3 + 0.4) + 0.15 * Math.sin(hours / 0.83 + 1.3);
	return { way: 0.4 + 0.6 * Math.sin(hours / 5.1 + 1) + 0.25 * Math.sin(hours / 1.7), strength: Math.min(1, Math.max(0, strength)) };
}

/** Moves the air on: one wind that the clouds, grass, bushes and trees all go by. */
export function wind(game: Pick<Game, 'hours' | 'wind'>): System {
	return (dt) => {
		const { way, strength } = blows(game.hours);
		const speed = SPEED[0] + (SPEED[1] - SPEED[0]) * strength;
		game.wind.way.set(Math.cos(way), Math.sin(way));
		game.wind.strength = strength;
		game.wind.blows.copy(game.wind.way).multiplyScalar(speed);
		game.wind.drift.addScaledVector(game.wind.blows, dt);
		heavens.uWind.value.set(game.wind.way.x, game.wind.way.y, strength, speed);
		heavens.uDrift.value.copy(game.wind.drift);
	};
}
