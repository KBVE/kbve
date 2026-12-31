import type { Game, System } from '../game';

/** What has come off bodies, and the stumps. Runs once they are posed, and before the blood they shed moves. */
export function limbs({ feet, gore }: Game): System {
	return (dt) => gore.update(dt, feet);
}
