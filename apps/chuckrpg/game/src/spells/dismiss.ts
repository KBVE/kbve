import { Vector3 } from 'three';
import type { Caster, Page } from '../book';
import { Cards } from '../cards';
import { raised, towards } from '../corpse';
import type { Game } from '../game';
import { spelldb } from '../rows';
import { SHADOW } from '../sorcery';
import { Plain } from './plain';
import { DRINKS } from './raise-dead';

const ROW = spelldb.dismiss;
/** What share of the blood that raised one runs out of it again. */
const BACK = 0.6;
/** How high the middle of a golem is, in metres. */
const BREAST = 0.7;
const ROT = [0.1, 0.32, 0.22] as const;
const any = () => Math.random() - 0.5;

/** How much blood one gives back, in cubic metres: never more than it drank. */
export const returned = (power: number): number => DRINKS * Math.min(1, BACK * power);

/** One it may let go of, and whether blood got them up. */
interface Held {
	middle: Vector3;
	blood: boolean;
	falls(): void;
}
/** Everyone the player has called up: their dead, and then the golem. */
function held(game: Game): Held[] {
	const { golem } = game;
	return [
		...raised(game).map(({ falls, of }) => ({ middle: of.middle.clone(), blood: true, falls })),
		...(golem ? [{ middle: golem.at.clone().setY(golem.at.y + BREAST), blood: false, falls: golem.falls }] : []),
	];
}

/** Whom it lets go of: the one looked at, or else all of the dead. The golem takes long to call, so it goes with nobody else. */
export function whom<T extends Pick<Held, 'middle' | 'blood'>>(all: readonly T[], from: Vector3, way: Vector3): T[] {
	const one = towards(from, way, ROW.range, all, (h) => h.middle.clone());
	if (one) return [one];
	const dead = all.filter((h) => h.blood);
	return dead.length ? dead : [...all];
}

class Letting extends Plain {
	private readonly smoke = new Cards(80);

	constructor() {
		super(SHADOW);
		this.meshes.push(this.smoke.mesh);
	}

	goes(at: Vector3): void {
		for (let i = 0; i < 14; i++) this.smoke.add('smoke', at.clone().add(new Vector3(any() * 0.5, any() * 1.2, any() * 0.5)), new Vector3(any() * 0.5, 0.7 + Math.random() * 0.9, any() * 0.5), 0.8 + Math.random() * 0.6, 0.35, ROT, { grows: 2, much: 0.5, drag: 0.8 });
	}

	override show(dt: number, now: number, by: Caster, much: number, high: number) {
		this.smoke.update(dt);
		return super.show(dt, now, by, much, high);
	}

	override dispose(): void {
		super.dispose();
		this.smoke.mesh.geometry.dispose();
		this.smoke.mesh.material.dispose();
	}
}

export const dismiss: Page<Letting> = {
	fills: true,
	stands: false,
	look: () => new Letting(),
	does: (game, look) => ({
		no: () => (held(game).length ? null : 'news.dismiss_none'),
		looses({ power }) {
			const { camera } = game.stage;
			for (const { blood, falls, middle } of whom(held(game), camera.position, camera.getWorldDirection(new Vector3()))) {
				look.goes(middle);
				if (blood) game.spray.shed(middle, new Vector3(0, 0.4, 0), 0.7, returned(power));
				falls();
			}
		},
	}),
};
