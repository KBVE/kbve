import { Quaternion, Vector3, type AnimationClip, type Object3D, type ShaderMaterial } from 'three';
import type { Coat } from './blood';
import type { Game } from './game';
import { part } from './figures';
import type { Remains } from './sever';
import { rotten } from './rotten';
import { SEAMS, Wolf, type Does } from './wolf';

/** What is left of a wolf that has died: its body as it lies, and which of the coats it wears. */
export interface Husk {
	figure: Object3D;
	clips: AnimationClip[];
	blood: Coat;
	gone: number;
	coat: number;
	body: Remains;
}

/** What a wolf does not get up without. */
const NEEDS = ['head', 'fore_l', 'fore_r', 'hind_l', 'hind_r'];
export const rises = (gone: number): boolean => !NEEDS.some((limb) => SEAMS.left(gone, limb) < 1);

/** How long it takes to be hauled up, in seconds, how much of that it only jerks where it lies, and how hard, in radians. */
export const RISES = 2.4;
const STIRS = 0.28;
const JERKS = 0.11;
/** How far off the ground it hangs on its way, in metres. */
const HANGS = 0.18;
/** How far its neck hangs and its head lolls aside, in radians, and how much of that is left in all it does. */
const DROOPS = 0.62;
const LOLLS = 0.38;
const LIMP: Partial<Record<Does, number>> = { idle: 1, walk: 0.9, hunt: 0.5 };
/** How often it twitches, how long that takes, in seconds, and how far it goes, in radians. */
const TWITCHES = 2.6;
const TWITCH = 0.16;
const FLINCH = 0.5;
/** How far it dips on its bad leg with each stride, in metres, and how many strides it takes a metre. */
const DIPS = 0.045;
const STRIDES = 0.8;
/** Where its eyes are in the space of its head bone, as its skin has them, and a little before it, in metres. */
const EYES = [[0.127, -0.092, 0.006], [0.127, 0.092, 0.006]] as const;

const B = (s: string) => `Wolf_-${s}`;
const smooth = (t: number) => ((c) => c * c * (3 - 2 * c))(Math.min(1, Math.max(0, t)));

/** How far up it is, 0 to 1, that much of the way through being raised: it is hauled in three pulls and slips back between them. */
export const hauled = (t: number): number => {
	const k = Math.min(1, Math.max(0, (t - STIRS) / (1 - STIRS)));
	return Math.min(1, Math.max(0, smooth(k) - 0.05 * Math.sin(k * Math.PI * 5) * (1 - k)));
};

/** What one that was raised is seen to do now. */
export interface Moves {
	x: number;
	z: number;
	yaw: number;
	does: Does;
	/** Another number each time it does something anew. */
	begun: number;
	pace: number;
}

/** A dead wolf that was got up: it goes as a wolf does, but for all in it that no longer works. */
export class Hound extends Wolf {
	/** How long it has been getting up, in seconds. */
	private rose: number;
	private droop = 1;
	private twitch = TWITCHES;
	private went = 0;
	private readonly bones: Object3D[] = [];

	constructor(
		game: Pick<Game, 'ground'>,
		readonly husk: Husk,
		/** Whether it is seen to get up, or was up before it was seen. */
		lies = true,
	) {
		const { blood, clips, figure } = husk;
		const at = figure.position;
		super(figure, clips, { x: 0, z: 0 }, 0, { ground: (x, z) => game.ground.ground({ x, z }, 0.05, at.y + 0.5), clear: () => true }, Math.random, blood);
		this.without(husk.gone);
		const { map } = (part(figure, 'body').material as ShaderMaterial).uniforms;
		map.value = rotten(map.value);
		figure.traverse((o) => void (o.name.startsWith(B('')) && this.bones.push(o)));
		this.rose = lies ? 0 : RISES;
		if (lies) this.play('Death', { once: true, fade: 0, from: 1 });
	}

	/** Where its eyes are. */
	get looks(): Vector3[] {
		const head = this.figure.getObjectByName(B('Head'))!;
		return EYES.map(([x, y, z]) => head.localToWorld(new Vector3(x, y, z)));
	}

	get up(): boolean {
		return this.rose >= RISES;
	}

	protected override get lying(): boolean {
		return super.lying || !this.up;
	}

	/** Whether what it does once is done. */
	get done(): boolean {
		return this.over;
	}
	/** How far through what it does it is, 0 to 1. */
	get through(): number {
		return this.playing!.time / this.playing!.getClip().duration;
	}

	mends(share: number): void {
		this.health = this.fallen ? 0 : Math.min(this.most, this.health + this.most * share);
	}

	/** One frame of it, getting up or doing what it is told. */
	goes(dt: number, moves: Moves): void {
		if (!this.up && moves.does !== 'die') {
			this.rose += dt;
			const { playing } = this;
			playing!.paused = true;
			playing!.time = playing!.getClip().duration * (1 - hauled(this.rose / RISES));
			this.pose(dt);
			if (this.up) this.play('IdleAggressive', { fade: 0.3 });
			return;
		}
		this.rose = RISES;
		this.went += moves.pace * dt;
		this.follow(dt, { ...moves, y: this.at.y, left: this.health / this.most } as Parameters<Wolf['follow']>[1]);
	}

	/** Turns a bone about a way in the world, until the next frame. */
	private turns(bone: Object3D, axis: Vector3, much: number): void {
		const over = bone.parent!.getWorldQuaternion(new Quaternion());
		if (!this.bent.has(bone)) this.bent.set(bone, bone.quaternion.clone());
		bone.quaternion.premultiply(over.clone().invert().multiply(new Quaternion().setFromAxisAngle(axis, much)).multiply(over));
		bone.updateMatrixWorld(true);
	}

	protected override pose(dt: number): void {
		super.pose(dt);
		// Asked of it once while it is still being made.
		if (!this.bones || this.fallen) return;
		const { ahead, at, figure } = this;
		const aside = new Vector3(ahead.z, 0, -ahead.x);
		const bone = (name: string) => figure.getObjectByName(B(name))!;
		if (!this.up) {
			const t = this.rose / RISES;
			at.y += HANGS * Math.sin(Math.PI * hauled(t)) * smooth((t - STIRS) * 6);
			figure.updateMatrixWorld(true);
			const hard = JERKS * (1 - smooth((t - 0.55) / 0.45)) * Math.min(1, t * 10);
			this.bones.forEach((b, i) => i % 2 && this.turns(b, aside, Math.sin(this.rose * 41 + i * 2.1) * hard * Math.max(0, Math.sin(this.rose * 9 + i * 0.3))));
		} else {
			this.droop += ((LIMP[this.does] ?? 0) - this.droop) * (1 - Math.exp(-dt * 7));
			const step = this.went * STRIDES * Math.PI * 2;
			const lame = /walk|hunt/.test(this.does) ? Math.max(0, Math.sin(step)) : 0;
			at.y -= DIPS * lame * this.droop;
			figure.rotation.z = 0.09 * lame * this.droop;
			figure.updateMatrixWorld(true);
			if ((this.twitch -= dt) < 0) this.twitch = TWITCHES * (0.4 + Math.random());
			const flinch = this.twitch < TWITCH ? Math.sin((this.twitch / TWITCH) * Math.PI) * FLINCH : 0;
			this.turns(bone('Neck'), aside, DROOPS * this.droop);
			this.turns(bone('Head'), ahead, (LOLLS + flinch) * this.droop);
			this.turns(bone('Tail'), aside, -0.5 * this.droop);
		}
		figure.updateMatrixWorld(true);
		for (const l of this.limbs) l.follow();
	}

	override dispose(): void {
		super.dispose();
		this.husk.body.dispose();
	}
}
