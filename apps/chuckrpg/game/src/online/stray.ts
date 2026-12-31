import { Vector3, type Object3D } from 'three';
import type { Game } from '../game';
import { Hound } from '../hound';
import { LAY, RISEN, pall } from '../risen';
import type { Does } from '../wolf';
import type { Track } from './track';
import { HZ } from './zone';

/** From how fast one runs and does not walk, in metres a second. */
const RUNS = 1.6;

/** A wolf that another player has raised. */
export class Stray {
	readonly at: Vector3;
	readonly risen = false;
	readonly fire = null;
	readonly shines = null;
	private readonly hound: Hound;
	private blows: number | null = null;
	private does: Does = 'idle';
	private begun = 0;

	constructor(game: Game, scene: Pick<Object3D, 'add'>, seen: { x: number; y: number; z: number; yaw: number }, coat: number, gone: number) {
		const wolves = game.wolves!;
		const far = ({ at }: { at: Vector3 }) => Math.hypot(at.x - seen.x, at.z - seen.z);
		const [lay] = game.outside ? wolves.dead().filter((w) => far(w) < LAY).sort((a, b) => far(a) - far(b)) : [];
		const husk = lay ? wolves.takes(lay) : wolves.bears(coat, gone);
		if (!lay) husk.figure.position.set(seen.x, seen.y, seen.z);
		this.hound = new Hound(game, husk, !!lay);
		pall(this.hound, coat);
		scene.add(husk.figure);
		this.at = this.hound.at;
	}

	private keeps(does: Does, anew = false): void {
		if (this.does === does && !anew) return;
		this.does = does;
		this.begun++;
	}

	update(dt: number, { seen, vx, vz }: ReturnType<Track['at']>): void {
		const { hound } = this;
		const pace = Math.hypot(vx, vz) * HZ;
		const bites = this.blows !== null && seen.blows !== this.blows;
		this.blows = seen.blows;
		if (hound.up) {
			if (bites) this.keeps(seen.step ? 'leap' : 'bite', true);
			else if (!/bite|leap/.test(this.does) || (hound.does === this.does && hound.done)) this.keeps(pace > RUNS ? 'hunt' : pace > 0.15 ? 'walk' : 'idle');
			this.at.y = seen.y;
		}
		const { x, z, yaw } = hound.up ? seen : { x: this.at.x, z: this.at.z, yaw: hound.yaw };
		hound.goes(dt, { x, z, yaw, does: this.does, begun: this.begun, pace });
	}

	/** Its looks are those it died with. */
	hold(): void {}
	dress(): void {}

	get eyes(): Vector3 {
		return this.hound.middle;
	}
	get over(): Vector3 {
		return this.hound.middle.setY(this.at.y + 1.2);
	}
	set visible(is: boolean) {
		this.hound.figure.visible = is;
	}

	dispose(): void {
		RISEN.delete(this.hound);
		this.hound.dispose();
	}
}
