import { POINTS, suffers } from './hurts';
import { AnimationMixer, Matrix4, Quaternion, Vector3, type AnimationAction, type AnimationClip, type Bone, type Mesh, type Object3D, type SkinnedMesh } from 'three';
import { Kick } from './kick';
import { toes } from './legs';
import { drawn } from './mount';
import { facing } from './arms';
import { heading } from './heading';
import { Coat } from './blood';
import type { Spot } from './dungeon';
import type { Longbow } from './bow';
import { limbs, type Limb } from './limbs';
import { Ragdoll, bend } from './ragdoll';
import * as room from './room';
import { CUTS, blow, left, lost, without, type Blow } from './sever';
import { EDGE } from './sword';
import { COMES, LANDS, Swing, type Aside, type Style } from './swing';
import type { Target } from './target';
import { astride } from './drape';
import { cold } from './hilt';
import { creep, type Footing } from './walker';
import { wading } from './water';
import { softened } from './pack';
import type { Kind } from './figures';

/** A body as the sword and the walker meet it: an upright post. */
/** How fast one who steps off an edge comes down, in metres a second. */
const FALLS = 5;
export const GIRTH = 0.24;
export const TALL = 1.75;
/** Further than that since it last walked it was put somewhere, not shoved, in metres. */
const SHOVED = 1;
/** How fast a hit throws a body back, in metres a second, and how quickly that dies away. */
const SHOVE = 2.2;
/** How hard someone dazed is bent back. */
const DAZED = 38;
const DRAG = 8;
/** Further from a wall than this, no part of a body is in it. */
const WIDEST = 0.9;
/** How far it leans who is thrown, and for how long who only stands is eased off a wall, in seconds: between two walls they would go to and fro for good. */
const THROWN = 0.08;
const SETTLES = 1;
/** How far others move who stands, in metres, and how far it turns, in radians, before it is looked at again. */
const STIRRED = 0.02;
const TURNED = 0.35;
/** The bones a hit bends, and the share each takes. */
const BENT: [string, number][] = [['spine_02', 0.3], ['spine_04', 0.35], ['neck_01', 0.15], ['head', 0.2]];

export interface Blade {
	base: Vector3;
	tip: Vector3;
}

/** How far from the eyes a sword lands, in metres. */
export const REACH = 2;
/** How far over a head a cut may pass and still land, and where on the body it then does. */
const OVER = 0.2;
const CHEST = [0.95, 1.4];

/**
 * Where a blade going from `a` to `b` first lands on a body standing at `at`, or null. It lands on what it is
 * seen to cross: the hands have a lens of their own, so where the blade is and where it looks to be differ.
 */
export function contact(eye: Vector3, a: Blade, b: Blade, at: { x: number; y: number; z: number }, sees: (at: Vector3) => boolean = () => true, girth = GIRTH): Vector3 | null {
	if (Math.hypot(eye.x - at.x, eye.z - at.z) > REACH + girth) return null;
	const [base, tip, way, p] = [new Vector3(), new Vector3(), new Vector3(), new Vector3()];
	const cell = GIRTH / 2;
	// Between two frames a tip can cross a whole body, so the way between is walked too.
	const steps = Math.max(1, Math.ceil((a.tip.distanceTo(b.tip) * 2) / cell));
	for (let i = 0; i <= steps; i++) {
		base.copy(a.base).lerp(b.base, i / steps);
		tip.copy(a.tip).lerp(b.tip, i / steps);
		for (let k = 0; k <= 8; k++) {
			way.copy(base).lerp(tip, k / 8).sub(eye).normalize();
			for (let far = cell; far <= REACH; far += cell) {
				p.copy(eye).addScaledVector(way, far);
				if (p.y > at.y && p.y < at.y + TALL + OVER && Math.hypot(p.x - at.x, p.z - at.z) < girth && sees(p)) return p.setY(Math.min(at.y + CHEST[1], Math.max(at.y + CHEST[0], p.y)));
			}
		}
	}
	return null;
}

/** The bones a limb hangs from when it is past use, and how straight down each then goes. */
const HANGS: [string, number][] = [['upperarm', 0.9], ['lowerarm', 0.95]];
const DOWN = new Vector3(0, -1, 0);

/** A limb thrown about by what hits it: a spring, as the body's own lean is. */
interface Loose {
	limb: Limb;
	own: Quaternion;
	lean: Vector3;
	sway: Vector3;
}

/** What nobody stands up without the use of. */
const STANDS = /head|chest|hips|thigh|shin/;

/** How far off they notice someone, and how far round and up or down they turn their head to look, in radians. */
const NOTICE = 6;
const ROUND = 1.1;
const TILT = 0.45;
/** How high up someone is looked at. */
const EYES = 1.55;
/** How fast the walk clip goes, in metres a second, and how fast someone turns, in radians a second. */
const STRIDE = 2.04;
const TURNS = 7;
const EASES = 9;
/** How quickly it comes to the pace it is asked for, and before someone it fights. */
const GETS = 9;
const QUICK = 20;
/** How fast it goes before it jogs, and how slow before it walks again, in metres a second: about halfway, by how fast each clip is played, between the walk's stride and the jog's. */
const JOGS = 3;
const WALKS = 2.7;
/** What the cold leaves of someone's speed. */
export const NUMB = 0.5;
/** How far off a sword and a fist land best, in metres, and how thick each is. */
const SWORD = { reach: 1.2, r: 0.02 };
const FIST = { reach: 0.78, r: 0.06 };
/** How far back the trunk leans to bring a sword up to the neck, in radians. */
const RISES = 0.5;
/** How fast the sitting clip is let go of by one who gets up. */
const UNSITS = 12;
/** Which way the arms go, and what is in the hands, as a torch is carried and as a sword is held over it: to the left, up and ahead. */
type Way = [left: number, up: number, ahead: number];
const CARRIES: Record<'upperarm_l' | 'lowerarm_l' | 'torch', Way> = { upperarm_l: [0.4, -0.9, 0.1], lowerarm_l: [0.35, -0.05, 0.9], torch: [0.1, 1, 0.12] };
const HEATS: Record<keyof typeof CARRIES | 'upperarm_r' | 'lowerarm_r' | 'sword', Way> = {
	upperarm_l: [0.1, -0.95, 0.35], lowerarm_l: [-0.1, -0.1, 1], torch: [0, 1, 0.05],
	upperarm_r: [-0.45, -0.6, 0.5], lowerarm_r: [0.1, 0.65, 0.7], sword: [1, 0.08, 0.1],
};
/** Which way a sword is held as someone walks, clear of their legs. */
const STRIDES: Way = [-0.35, -0.4, 0.85];
/** The same for a staff, and which way it points as a spell gathers at it. */
const UPRIGHT: Way = [-0.12, 1, 0.22];
const RAISED: Way = [0.05, 1, 0.45];
const THRUST: Way = [0.05, 0.22, 1];
/** Which way the arms and a sword go to ward off a blow: behind a shield, and with the sword alone. */
const WARDS: Record<'upperarm_l' | 'lowerarm_l' | 'upperarm_r' | 'lowerarm_r' | 'sword', Way> = {
	upperarm_l: [0.35, -0.55, 0.75], lowerarm_l: [-0.8, 0.4, 0.45],
	upperarm_r: [-0.4, -0.6, 0.6], lowerarm_r: [0.35, 0.5, 0.8], sword: [0.85, 0.5, 0.1],
};
/** Which way the left arm goes to hold a string, with its fist up before the shoulder, and drawn back to tug at it; and how far to the right and the left of that it leans after what is on it. */
const STRUNG: Record<'upperarm_l' | 'lowerarm_l', [held: Way, tugged: Way]> = {
	upperarm_l: [[0.4, -0.6, 0.7], [0.45, -0.85, 0.15]],
	lowerarm_l: [[0.05, 0.6, 0.8], [0.05, 0.75, 0.65]],
};
const LEANS = [-0.15, 0.6] as const;
/** How far past the wrist a shield's handle is, in metres. */
const PALM = 0.07;
/** How quickly a clip it performs gives way to the next, a second. */
const FADES = 14;
/** Where the ankles of someone in the air are, from under their middle: how far up and ahead, left and right. */
const LEAPS = [[0.3, 0.16], [0.2, -0.16]] as const;

/** How far off and how high a kick lands, in metres. */
const BOOT = { reach: 0.75, high: 1.1 };

/** What someone strikes with. */
export interface Item {
	mesh: Object3D;
	blood?: Coat;
	torch?: boolean;
	/** Whether it is a staff: carried upright, slung on the back, and held out to cast with. */
	pole?: boolean;
	/** How far off it lands best, how thick it is, and from where to where along +Y it strikes, in metres, if it is not a sword. */
	reach?: number;
	r?: number;
	edge?: [number, number];
}

/** How far out from straight ahead a rider's knees point, as legs.ts has it. */
const SPLAYS = 0.9;
/** How far ahead of upright a rider's back is, as the tangent of its lean. */
const RIDES = 0.12;
/** How far under the floor the bones of a foot may be, in metres. */
const SUNK = 0.01;
/** When in a shot the arrow is out of the quiver, and when on the string. */
const PULLED = 0.1;
export const NOCKED = 0.2;
/** Where a quiver hangs from the top of the spine, in metres, and how far it leans, in radians. */
const SLUNG = [-0.05, -0.04, -0.15] as const;
const SLANTS = 0.45;
/** Where a sword put away hangs from the hips, in metres, and which way its blade points: on the left, down and back. */
const WORN = { at: [0.2, -0.02, -0.04], blade: [0.15, -0.85, -0.5] } as const;
/** The same for a staff, from the top of the spine: across the back, its head over the right shoulder. */
const STRAPPED = { at: [0.02, -0.16, -0.19], blade: [-0.3, 0.95, 0] } as const;
/** The same for a portrait, and how large it is next to one on a wall. */
const BORNE = { at: [0, -0.42, -0.17], size: 0.62 } as const;
/** How high over the floor a dropped sword lies, in metres. */
const LIES = 0.02;

/** Someone who can be hit. */
export class Foe implements Target {
	readonly size = 1.3;
	readonly at: Vector3;
	hits = 0;
	/** Who hit it last: a body by its number, or null for the player. */
	by: number | null = null;
	level: Footing = room;
	/** What else stops it on its way from one place to another. */
	bars: ((from: Spot, to: Spot & { y: number }) => void) | null = null;
	kind: Kind = 'bandit';
	/** Those it still has. */
	limbs: Limb[];
	/** The sum of the bits of the limbs it has lost. */
	gone = 0;
	item: Item | null = null;
	/** The torch in its left hand, beside a sword. */
	brand: Item | null = null;
	bow: Longbow | null = null;
	/** The same bow, in hand or let go of, until someone takes it. */
	private stave: Longbow | null = null;
	private quiver: { mesh: Mesh; arrows: number } | null = null;
	/** How its sword sat in its hand before it was put away at its hip. */
	private sheathed: { position: Vector3; quaternion: Quaternion } | null = null;
	readonly heat = cold();
	/** How far its sword is over its torch, 0 to 1, and how far that is up. */
	private tempers = 0;
	private carries = 0;
	private plate = 0;
	private keen = 1;
	/** What spells lend it for so much longer, in seconds: armour, and how much harder its sword cuts, as a share. */
	readonly lent = { armour: { much: 0, left: 0 }, cuts: { much: 0, left: 0 } };
	private asks = false;
	/** The shield on its left arm, and where its handle is in it. */
	private shield: { mesh: Object3D; grip: Vector3 } | null = null;
	private wards = false;
	private warded = 0;
	private leaps = false;
	private leapt = 0;
	private boots = 0;
	private grabs: { at: Vector3; much: number } | null = null;
	private strings: { to: Vector3; tugs: number } | null = null;
	private lifts: { at: Vector3; much: number; thrust: number } | null = null;
	private holds: { l: Vector3 | null; r: Vector3 | null } | null = null;
	private falling: { item: Item; speed: number } | null = null;
	/** Whether it goes ahead of the player, and which portrait it has on its back. */
	scouts = false;
	/** Whether it goes before the player and draws their foes. */
	guards = false;
	print: number | null = null;
	/** How much harder than others it is to bring down. */
	tough = 1;
	/** Whether it throws spells from its staff where others draw a bow, and how far through one it is, for one update. */
	hexes = false;
	poise?: number;
	private hex: number | null = null;
	/** Set once it is down for good. */
	fallen: Ragdoll | null = null;
	private readonly loose: Loose[];
	/** How far each arm has gone limp, 0 to 1. */
	private readonly limp = { l: 0, r: 0 };
	private readonly mixer: AnimationMixer;
	private readonly idle: AnimationAction;
	private readonly steps: AnimationAction | null;
	private readonly asides: { way: Aside; action: AnimationAction; stride: number; much: number }[];
	private readonly swing: Swing | null;
	private readonly style?: Style;
	private readonly hips: { bone: Object3D; own: Vector3 };
	private readonly soles: Object3D[];
	/** How much of it is walking, 0 to 1. */
	private walks = 0;
	/** What it was last asked to do; each holds for one update. */
	private way: Vector3 | null = null;
	private pace = 0;
	/** How it is going, in metres a second. */
	private readonly going = new Vector3();
	private readonly jog: AnimationAction | null;
	private jogs = false;
	/** How much of its walking is jogging, 0 to 1. */
	private haste = 0;
	private watch: Vector3 | null = null;
	private raised: number | null = null;
	/** Whether that is a shot and not a blow. */
	private looses = false;
	/** Which of the blows that follow on from one another it is at. */
	step = 0;
	private high = 0;
	/** How far through picking something up it is, for one update, and how much of it is at that, 0 to 1. */
	private picks: number | null = null;
	private kneels = 0;
	private readonly pick: AnimationAction | null;
	/** How long it is still held up by what it struck, in seconds. */
	stopped = 0;
	/** For how much longer the cold slows it, in seconds. */
	numb = 0;
	/** How fast all it does goes by, as a share. */
	get brisk(): number {
		return this.numb > 0 ? NUMB : 1;
	}
	/**
	 * Where its hips are put while it gets on, sits astride or gets off something, which way it faces, and how far it is sat, 0 to 1; null on its own feet.
	 * While it climbs, `climb` is how far through the mount it is, 0 to 1, from its feet at `base` facing `yaw` to its hips at `hips`.
	 */
	seat: { hips: Vector3; yaw: number; much: number; feet?: [Vector3, Vector3]; stirrup?: number; climb?: number; base?: Vector3; horse?: Object3D } | null = null;
	private sits: AnimationAction | null = null;
	private climbs: AnimationAction | null = null;
	private kicks: [Kick, Kick] | null = null;
	/** How long it still sways from having been put off a blow, in seconds. */
	dazed = 0;
	/** Told of every hurt, where others see it too: what a limb loses, all that is gone, the way it is shoved, in sword blows, and for how long it is put off. */
	told: ((limb: string, harm: number, gone: number, way: Vector3, dazes: number) => void) | null = null;
	/** How it was shoved since it last moved, which is told of with the hurt that comes with it. */
	private readonly shoved = new Vector3();
	/** How many arrows it has loosed, how far up the last went, in radians, and how far through a shot it is, 0 to 1, or null. */
	shots = 0;
	aimed = 0;
	draws: number | null = null;
	private fists: { bone: Object3D; shut: Quaternion; own: Quaternion }[] = [];
	private readonly bent: { bone: Object3D; share: number; own: Quaternion }[];
	private readonly speed = new Vector3();
	/** How the bow hangs in the hand, and how far it is held out to shoot, 0 to 1. */
	/** The clip it is asked to be in for this update, the one it is in, and the one before as it fades. */
	private performs: { action: AnimationAction; t: number; much: number; whole: boolean } | null = null;
	private shown: { action: AnimationAction; share: number } | null = null;
	private faded: { action: AnimationAction; share: number } | null = null;
	private strung = new Quaternion();
	private aims = 0;
	/** Which way the body is bent and how far, in radians, and how fast that changes: a spring. */
	private readonly lean = new Vector3();
	private readonly sway = new Vector3();
	/** The neck and head with the way the face points in each one's own axes, and that way in the room. */
	private readonly facing: { bone: Object3D; face: Vector3; share: number }[];
	private readonly gaze = new Vector3(0, 0, 1);
	/** Whether they look at who is by, though they face elsewhere. */
	glances = false;

	constructor(
		readonly figure: Object3D,
		idle: AnimationClip,
		readonly blood = new Coat(),
		walk?: AnimationClip,
		style?: Style,
	) {
		this.at = figure.position;
		this.mixer = new AnimationMixer(figure);
		this.idle = this.mixer.clipAction(idle).play();
		this.steps = walk ? this.mixer.clipAction(walk).setEffectiveWeight(0).play() : null;
		const hips = figure.getObjectByName('pelvis') ?? figure.children[0];
		this.hips = { bone: hips, own: hips.position.clone() };
		this.soles = ['foot_l', 'foot_r', 'ball_l', 'ball_r'].flatMap((name) => figure.getObjectByName(name) ?? []);
		this.swing = style ? new Swing(this.mixer, style) : null;
		this.style = style;
		this.jog = style?.jog ? this.mixer.clipAction(style.jog.clip).setEffectiveWeight(0).play() : null;
		this.pick = style?.pick ? this.mixer.clipAction(style.pick).setEffectiveWeight(0).play() : null;
		if (this.pick) this.pick.timeScale = 0;
		this.asides = Object.entries(style?.steps ?? {}).map(([way, { clip, stride }]) => ({ way: way as Aside, stride, much: 0, action: this.mixer.clipAction(clip).setEffectiveWeight(0).play() }));
		const skin = figure.getObjectByProperty('isSkinnedMesh', true) as SkinnedMesh | undefined;
		this.facing = [['neck_01', 0.4], ['head', 1]].map(([name, share]) => {
			const bone = figure.getObjectByName(name as string)!;
			const bind = skin?.skeleton.boneInverses[skin.skeleton.bones.indexOf(bone as Bone)];
			const face = new Vector3(0, 0, 1);
			return { bone, share: share as number, face: bind ? face.transformDirection(bind) : face };
		});
		this.bent = BENT.map(([name, share]) => {
			const bone = figure.getObjectByName(name)!;
			return { bone, share, own: bone.quaternion.clone() };
		});
		this.limbs = limbs(figure);
		// The trunk and head already bend with every blow.
		this.loose = this.limbs.filter((l) => /_[lr]$/.test(l.name)).map((limb) => ({ limb, own: limb.bone.quaternion.clone(), lean: new Vector3(), sway: new Vector3() }));
	}

	/** What it wears is worth, as the player's armour is. */
	get armour(): number {
		const { much, left } = this.lent.armour;
		return this.plate + (left > 0 ? much : 0);
	}

	set armour(much: number) {
		this.plate = much;
	}

	/** How hard its sword cuts, as a share of a plain one. */
	get cuts(): number {
		const { much, left } = this.lent.cuts;
		return this.keen * (left > 0 ? 1 + much : 1);
	}

	set cuts(much: number) {
		this.keen = much;
	}

	get post(): boolean {
		return !this.fallen;
	}

	/** As near to falling as the worst of what it stands by is. */
	get left(): number {
		return this.fallen ? 0 : Math.min(...this.limbs.filter((l) => STANDS.test(l.name)).map((l) => 1 - l.hurt));
	}

	/** Whether there is blood in it. */
	get bleeds(): boolean {
		return this.kind !== 'skeleton';
	}

	/** `way` is the way the blow travels, and `force` how many sword blows it is worth. */
	hit(way: Vector3, force = 1, at?: Vector3, by: number | null = null): void {
		this.hits++;
		this.by = by;
		const flat = way.clone().setY(0).normalize();
		if (this.told) this.shoved.copy(flat).multiplyScalar(force);
		if (this.fallen) return this.fallen.push(flat.multiplyScalar(1.2 * force).setY(0.5 * force), at ?? this.middle);
		this.speed.copy(flat).multiplyScalar(SHOVE * force);
		this.sway.addScaledVector(flat, 17 * Math.min(2, force));
	}

	/** Takes `harm` from a limb, thrown the way the edge goes `across` it, less what it wears keeps off unless `through`. One that comes off is still to be lost, with lose(); one that `hangs` does not. */
	cut(limb: Limb, harm: number, across: Vector3, through = false, hangs = false): Blow {
		if (!through) harm = softened(harm, this.armour);
		harm /= this.tough;
		const does = blow(limb.name, limb.health, harm);
		const did = hangs && does === 'off' ? 'limp' : does;
		if (!this.fallen) suffers(this, harm * POINTS, limb.follow().a.clone().lerp(limb.b, 0.5), STANDS.test(limb.name));
		limb.health = Math.max(0, limb.health - harm);
		this.tell(limb.name, harm);
		this.loose.find((l) => l.limb === limb)?.sway.addScaledVector(across, 9 + 5 * harm);
		if (did === 'limp' && STANDS.test(limb.name)) this.fall(across);
		return did;
	}

	private tell(limb: string, harm: number, dazes = 0): void {
		this.told?.(limb, harm, this.gone, this.shoved, dazes);
		this.shoved.setScalar(0);
	}

	/** Is put off what it is at for so long, in seconds. */
	reel(long: number): void {
		this.dazed = long;
		this.tell('hips', 0, long);
	}

	/** Is held as it stands for so long, in seconds. */
	freeze(long: number): void {
		this.stopped = long;
		this.tell('hips', 0, long);
	}

	/** Those that have been harmed, and what each is worth when whole: what is left of a limb no more than it was when the rest came off. */
	private get worn(): { l: Limb; whole: number }[] {
		return this.limbs.map((l) => ({ l, whole: l.left === 1 ? l.most : 1 })).filter(({ l, whole }) => l.health < whole);
	}

	/** How badly the worst of its limbs is hurt, 0 to 1. */
	get hurt(): number {
		return Math.max(0, ...this.worn.map(({ l, whole }) => 1 - l.health / whole));
	}

	/** Is whole again, or `much` of the way there, but for what it has lost. Returns whether there was anything to heal. */
	heal(much = 1): boolean {
		if (this.fallen) return false;
		const { worn } = this;
		for (const { l, whole } of worn) l.health = Math.min(whole, l.health + whole * much);
		return worn.length > 0;
	}

	/** What it has left, 0 to 1: nothing only once it is down. */
	get vigour(): number {
		return this.fallen ? 0 : Math.max(0.05, 1 - this.hurt);
	}

	/** Is brought down to `left` of what it has whole, by what its chest takes. */
	weaken(left: number): void {
		const chest = this.limbs.find((l) => l.name === 'chest');
		if (chest) chest.health = Math.min(chest.health, chest.most * left);
	}

	/** Has lost `gone`, and is hit only where there is something left. */
	without(gone: number): void {
		this.gone = gone;
		this.limbs = this.limbs.filter((l) => !lost(gone, l.name));
		for (const l of this.limbs) l.left = left(gone, l.name);
		if (this.item && lost(gone, 'hand_r')) this.drop();
		if (this.bow && lost(gone, 'hand_l')) this.unstring();
	}

	/** Goes on without what is past `cut`, if it can: not without its head, nor on one leg. */
	lose(cut: number, way: Vector3): void {
		const { limb } = CUTS[cut];
		this.without(without(this.gone, cut));
		const stump = this.limbs.find((l) => l.name === limb);
		// What is left can be cut again, as easily as a hand.
		if (stump) stump.health = 1;
		this.tell(limb, 0);
		if (this.fallen) this.fallen.lose(this.gone);
		else if (STANDS.test(limb) || limb.startsWith('foot')) this.fall(way);
	}

	private fall(way: Vector3): void {
		this.bow?.draw(null);
		this.fallen ??= new Ragdoll(this.figure, way.clone().setY(0).normalize().multiplyScalar(1.1).add(this.speed), this.level, this.gone);
	}

	/** The middle of the body, wherever it lies. */
	get middle(): Vector3 {
		return this.fallen?.middle() ?? this.at.clone().setY(this.at.y + 1.15);
	}

	/** Goes `way`, a unit vector on the floor, at `pace` metres a second, and turns to face it unless it faces someone; null stands still. */
	walk(way: Vector3 | null, pace: number): void {
		this.way = way;
		this.pace = pace * this.brisk;
	}

	/** Turns to face someone standing at `at`, and looks at them. */
	face(at: Vector3): void {
		this.watch = at.clone().setY(at.y + EYES);
	}

	/** Strikes: how far the blow has got, 0 to 1, which it is of those in a row, and how high it is aimed, 0 to 1; or null to let it down. */
	raise(t: number | null, step = 0, high = 0): void {
		[this.raised, this.step] = [t, step];
		if (t !== null) this.high = high;
	}

	/** Puts a bow in the left hand, where `held` has it. */
	string(bow: Longbow, held: Matrix4): void {
		this.bow = this.stave = bow;
		const { mesh } = bow;
		const { x } = mesh.scale;
		held.decompose(mesh.position, mesh.quaternion, mesh.scale);
		mesh.scale.multiplyScalar(x);
		this.strung = mesh.quaternion.clone();
		this.figure.getObjectByName('hand_l')!.add(mesh);
	}

	/** Has a quiver with so many arrows in it hang across the back, its mouth at the right shoulder. */
	sling(quiver: Mesh, arrows: number): void {
		this.quiver = { mesh: quiver, arrows };
		const spine = this.figure.getObjectByName('spine_05')!;
		const turn = this.figure.getWorldQuaternion(new Quaternion());
		quiver.position.set(...SLUNG).applyQuaternion(turn).add(spine.getWorldPosition(new Vector3()));
		quiver.quaternion.setFromAxisAngle(new Vector3(0, 0, 1), SLANTS).premultiply(turn);
		this.figure.parent!.add(quiver);
		spine.attach(quiver);
	}

	/** Has a portrait on its back, looking out behind it. */
	don(portrait: Mesh, which: number): void {
		this.print = which;
		const spine = this.figure.getObjectByName('spine_05')!;
		const turn = this.figure.getWorldQuaternion(new Quaternion());
		portrait.scale.setScalar(BORNE.size);
		portrait.position.set(...BORNE.at).applyQuaternion(turn).add(spine.getWorldPosition(new Vector3()));
		portrait.quaternion.setFromAxisAngle(new Vector3(0, 1, 0), Math.PI).premultiply(turn);
		this.figure.parent!.add(portrait);
		spine.attach(portrait);
	}

	/** What can be taken off it: its arrows once it is down, and its bow once that is out of its hands too. */
	get spoils(): { arrows: number; quiver: Mesh | null; bow: Mesh | null } {
		const { bow, fallen, quiver, stave } = this;
		const full = fallen && quiver?.arrows ? quiver : null;
		return { arrows: full?.arrows ?? 0, quiver: full?.mesh ?? null, bow: stave && (fallen || !bow) ? stave.mesh : null };
	}

	/** Has only so many arrows left; `empty` is what a quiver is without any. */
	plunder(arrows: number, empty: Mesh['geometry']): void {
		if (!this.quiver) return;
		this.quiver.arrows = arrows;
		if (!arrows) this.quiver.mesh.geometry = empty;
	}

	/** Has its bow taken away. */
	disarm(): void {
		const { mesh } = this.stave!;
		mesh.removeFromParent();
		mesh.geometry.dispose();
		if (this.falling?.item.mesh === mesh) this.falling = null;
		this.bow = this.stave = null;
	}

	/** Lets go of it. */
	private unstring(): void {
		const { mesh } = this.bow!;
		this.bow!.draw(null);
		this.bow = null;
		this.figure.parent?.attach(mesh);
		this.falling ??= { item: { mesh }, speed: 0 };
	}

	get shoots(): boolean {
		return this.armed && (this.hexes ? !!this.item : this.bow !== null && this.deft);
	}

	shoot(t: number): void {
		if (this.hexes) {
			this.hex = t;
			const { y } = this.figure.rotation;
			const [up, out] = [Math.min(1, t / NOCKED) * Math.min(1, (1 - t) * 6), Math.min(1, Math.max(0, t - COMES) / (LANDS - COMES))];
			const [ahead, high] = [0.55 + 0.6 * out, 1.55 - 0.2 * out];
			return this.brandish(new Vector3(this.at.x + Math.sin(y) * ahead, this.at.y + high, this.at.z + Math.cos(y) * ahead), up, out);
		}
		[this.raised, this.step, this.looses] = [t, 0, true];
	}

	/** Brings the string to the hand that draws it, and the bow in line with the two. */
	private aim(dt: number, t: number | null): void {
		if (!this.bow) return;
		const { mesh } = this.bow;
		const on = t !== null && t > NOCKED && t < LANDS;
		this.aims += ((t !== null && t > NOCKED ? 1 : 0) - this.aims) * (1 - Math.exp(-dt * 12));
		const [l, r] = ['hand_l', 'hand_r'].map((name) => this.figure.getObjectByName(name)!);
		mesh.quaternion.copy(this.strung);
		const pulls = t !== null && t > PULLED && t <= NOCKED;
		if (this.aims < 1e-3 && !pulls) return this.bow.draw(null);
		mesh.updateWorldMatrix(true, false);
		const [grip, fist] = [mesh.getWorldPosition(new Vector3()), new Vector3()];
		r.getWorldPosition(fist).lerp(this.figure.getObjectByName('middle_01_r')!.getWorldPosition(new Vector3()), 1);
		const line = facing(grip.clone().sub(fist), new Vector3(0, 1, 0));
		mesh.quaternion.slerp(l.getWorldQuaternion(new Quaternion()).invert().multiply(line), this.aims);
		this.bow.draw(on ? grip.distanceTo(fist) : null);
		if (pulls) this.bow.bring(fist, grip.sub(fist).normalize().lerp(DOWN, 1 - (t - PULLED) / (NOCKED - PULLED)).normalize());
	}

	get reach(): number {
		return this.item?.reach ?? (this.item ? SWORD : FIST).reach;
	}

	/** How many blows it has that go on from one another. */
	get blows(): number {
		return (this.item ? this.style?.sword : this.style?.bare)?.length ?? 1;
	}

	/** How many blows it has struck. */
	get struck(): number {
		return this.swing?.count ?? 0;
	}

	/** What it strikes with while that comes down, as it is posed, and how thick that is. */
	edge(): (Blade & { r: number }) | null {
		const blow = this.swing?.cuts;
		if (!blow || !this.armed || blow === this.style?.bow) return null;
		if (this.item) {
			const { matrixWorld } = this.item.mesh;
			const [base, tip] = (this.item.edge ?? EDGE).map((y) => new Vector3(0, y, 0).applyMatrix4(matrixWorld));
			return { base, tip, r: this.item.r ?? SWORD.r };
		}
		const side = blow.left ? 'l' : 'r';
		const [base, tip] = [`hand_${side}`, `middle_03_${side}`].map((name) => this.figure.getObjectByName(name)!.getWorldPosition(new Vector3()));
		return { base, tip, r: FIST.r };
	}

	/** Whether it has the arm to strike with. */
	get armed(): boolean {
		return !this.fallen && ['upperarm_r', 'forearm_r', 'hand_r'].every((name) => this.limbs.some((l) => l.name === name && l.health > 0 && l.left === 1));
	}

	/** Learns how its fingers are turned in a fist, by name. */
	clench(...fists: Map<string, Quaternion>[]): void {
		this.fists = fists.flatMap((f) => [...f].map(([name, shut]) => ({ bone: this.figure.getObjectByName(name)!, shut, own: new Quaternion() })));
		for (const f of this.fists) f.own.copy(f.bone.quaternion);
	}

	get stowed(): boolean {
		return this.sheathed !== null;
	}

	/** Puts its sword away at its hip, or back in its hand. A torch it keeps hold of. */
	stow(away: boolean): void {
		const { item } = this;
		if (!item || item.torch || away === !!this.sheathed) return;
		const { mesh } = item;
		if (!away) {
			this.figure.getObjectByName('hand_r')!.add(mesh);
			mesh.position.copy(this.sheathed!.position);
			mesh.quaternion.copy(this.sheathed!.quaternion);
			this.sheathed = null;
			return;
		}
		this.sheathed = { position: mesh.position.clone(), quaternion: mesh.quaternion.clone() };
		const [bone, on] = item.pole ? ['spine_05', STRAPPED] as const : ['pelvis', WORN] as const;
		const hips = this.figure.getObjectByName(bone)!;
		this.figure.updateMatrixWorld(true);
		const turn = this.figure.getWorldQuaternion(new Quaternion());
		const scale = mesh.getWorldScale(new Vector3());
		this.figure.parent!.add(mesh);
		mesh.position.fromArray(on.at).applyQuaternion(turn).add(hips.getWorldPosition(new Vector3()));
		mesh.quaternion.setFromUnitVectors(new Vector3(0, 1, 0), new Vector3().fromArray(on.blade).normalize()).premultiply(turn);
		mesh.scale.copy(scale);
		hips.attach(mesh);
	}

	/** Puts `item` in the right hand, where `held` has it. */
	hold(item: Item, held: Matrix4): void {
		[this.item, this.sheathed] = [item, null];
		held.decompose(item.mesh.position, item.mesh.quaternion, item.mesh.scale);
		this.figure.getObjectByName('hand_r')!.add(item.mesh);
	}

	get bare(): boolean {
		return this.item === null && this.bow === null;
	}

	get torch(): boolean {
		return !!this.item?.torch;
	}

	/** Kneels for something on the floor and gets up again, as far through that as `t`, 0 to 1, for one update. */
	stoop(t: number): void {
		this.picks = t;
	}

	get spare(): 'torch' | 'free' | null {
		return this.brand ? 'torch' : this.deft && !this.hexes && !this.bow ? 'free' : null;
	}

	/** Whether its left hand can hold anything. */
	get deft(): boolean {
		return !this.fallen && !this.useless('l') && this.limbs.some((l) => l.name === 'hand_l' && l.health > 0 && l.left === 1);
	}

	get hot(): number {
		return this.heat.blade;
	}

	/** Whether its sword is in the flame of its torch. */
	get heating(): boolean {
		return this.tempers > 0.9 && this.brand !== null;
	}

	/** Its sword, in hand or let go of, or null if it never had one. */
	get sword(): Item | null {
		const item = this.item ?? this.falling?.item;
		return item?.blood ? item : null;
	}

	/** Takes a torch in the left hand; `held` is where a sword is in the right, and bones on the left are turned the other way about. */
	carry(item: Item, held: Matrix4): void {
		this.brand = item;
		const along = new Vector3(0, -1, 0).transformDirection(held);
		item.mesh.position.setFromMatrixPosition(held).negate();
		item.mesh.quaternion.setFromUnitVectors(new Vector3(0, 1, 0), along);
		item.mesh.scale.setFromMatrixScale(held);
		this.figure.getObjectByName('hand_l')!.add(item.mesh);
	}

	/** Has a shield on its left arm, held at `grip` in the shield's own space, or none. */
	strap(mesh: Object3D | null, grip = new Vector3()): void {
		this.shield?.mesh.removeFromParent();
		this.shield = mesh && { mesh, grip };
		if (mesh) this.figure.getObjectByName('lowerarm_l')!.add(mesh);
	}

	/** Holds up its shield, or its sword without one, for one update. */
	ward(): void {
		this.wards = true;
	}

	/** Has its legs drawn up under it, for one update. */
	leap(): void {
		this.leaps = true;
	}

	/** Is in `clip` rather than what else its legs do, `t` seconds in, `much` of the way, for one update; `whole` if its head and hands go with that too. */
	perform(clip: AnimationClip, t: number, much: number, whole = false): void {
		this.performs = { action: this.mixer.clipAction(clip), t, much, whole };
	}

	/** Has its right foot out in a kick, `much` of the way, for one update. */
	boot(much: number): void {
		this.boots = much;
	}

	/** Goes down for good. */
	die(way: Vector3): void {
		if (!this.fallen) this.fall(way);
	}

	/** Holds its sword over its torch, for one update. */
	temper(): void {
		this.asks = true;
	}

	/** Its hands with nothing in them. */
	get free(): ('l' | 'r')[] {
		return [...(this.brand || this.bow ? [] : (['l'] as const)), ...(this.item ? [] : (['r'] as const))];
	}

	/** Holds the reins in whichever hands are given a place, for one update. */
	reins(l: Vector3 | null, r: Vector3 | null): void {
		this.holds = { l, r };
	}

	/** Reaches for something with the left hand, for one update. */
	grab(at: Vector3, much: number): void {
		this.grabs = { at, much };
	}

	/** Holds the string of something in the air at `to` in the left hand, `tugs` of the way drawn back, for one update. */
	flies(to: Vector3, tugs: number): void {
		this.strings = { to, tugs };
	}

	/** Holds out what is in the right hand to cast with it, `thrust` of the way from raised to levelled, for one update. */
	brandish(at: Vector3, much: number, thrust: number): void {
		this.lifts = { at, much, thrust };
	}

	/** Turns a bone, or what a hand holds, to go `way` from where it goes. */
	private point(name: string, from: Vector3, way: Vector3, much: number): void {
		const bone = this.figure.getObjectByName(name);
		if (bone) bend(bone, new Quaternion().slerp(new Quaternion().setFromUnitVectors(from, way.normalize()), much));
	}

	/** Has the arms carry a torch, heat a sword over it, or reach for one. */
	private bear(dt: number): void {
		const ease = (from: number, to: number, rate: number) => from + (to - from) * (1 - Math.exp(-dt * rate));
		this.carries = ease(this.carries, this.brand && !this.performs?.whole ? 1 - 0.5 * (this.swing?.much ?? 0) : 0, this.performs?.whole ? 20 : 9);
		this.tempers = ease(this.tempers, this.asks && this.brand && this.item ? 1 : 0, 7);
		this.warded = ease(this.warded, this.wards && !this.swing?.out ? 1 : 0, 12);
		this.asks = this.wards = false;
		const { grabs, holds, lifts, shield, strings } = this;
		this.grabs = this.holds = this.lifts = this.strings = null;
		const pole = !!this.item?.pole;
		const strides = this.item && !this.item.torch && !this.sheathed ? (pole ? 1 : this.walks) * (1 - (this.swing?.much ?? 0)) * (1 - this.tempers) * (1 - (this.performs?.much ?? 0)) : 0;
		if (this.carries < 1e-3 && this.tempers < 1e-3 && strides < 1e-3 && this.warded < 1e-3 && !shield && !grabs && !holds && !lifts && !strings) return;
		const { y } = this.figure.rotation;
		const way = ([left, up, ahead]: Way) => new Vector3(left * Math.cos(y) + ahead * Math.sin(y), up, ahead * Math.cos(y) - left * Math.sin(y)).normalize();
		const along = (name: string) => {
			const l = this.loose.find((x) => x.limb.bone.name === name)?.limb.follow();
			return l ? l.b.clone().sub(l.a).normalize() : null;
		};
		const arm = (name: string, to: Vector3, much: number) => {
			const from = along(name);
			if (from) this.point(name, from, to, much);
		};
		const stem = ({ mesh }: Item) => new Vector3(0, 1, 0).applyQuaternion(mesh.getWorldQuaternion(new Quaternion()));
		const t = this.tempers;
		for (const name of ['upperarm_l', 'lowerarm_l'] as const) arm(name, way(CARRIES[name]).lerp(way(HEATS[name]), t), this.carries);
		if (this.brand) this.point('hand_l', stem(this.brand), way(CARRIES.torch).lerp(way(HEATS.torch), t), this.carries);
		if (t > 1e-3 && this.item) {
			for (const name of ['upperarm_r', 'lowerarm_r'] as const) arm(name, way(HEATS[name]), t);
			this.point('hand_r', stem(this.item), way(HEATS.sword), t);
		}
		if (strides > 1e-3 && this.item) this.point('hand_r', stem(this.item), way(pole ? UPRIGHT : STRIDES), strides);
		const w = this.warded;
		if (w > 1e-3 && shield) for (const name of ['upperarm_l', 'lowerarm_l'] as const) arm(name, way(WARDS[name]), w);
		else if (w > 1e-3 && this.item && !this.sheathed) {
			for (const name of ['upperarm_r', 'lowerarm_r'] as const) arm(name, way(WARDS[name]), w);
			this.point('hand_r', stem(this.item), way(WARDS.sword), w);
		}
		if (shield) this.brace(shield, way([1 - w, 0, w]));
		if (holds) for (const side of ['l', 'r'] as const) if (holds[side]) this.stretch(side, holds[side]!, way([side === 'l' ? 1 : -1, -1, -0.5]));
		const reach = (side: 'l' | 'r', at: Vector3, much: number) => {
			for (const name of [`upperarm_${side}`, `lowerarm_${side}`]) {
				const l = this.loose.find((x) => x.limb.bone.name === name)?.limb.follow();
				if (l) arm(name, at.clone().sub(l.a), much);
			}
		};
		if (grabs) reach('l', grabs.at, grabs.much);
		if (strings) {
			const to = strings.to.clone().sub(this.at).setY(0).normalize();
			const lean = Math.max(LEANS[0], Math.min(LEANS[1], to.x * Math.cos(y) - to.z * Math.sin(y)));
			for (const name of ['upperarm_l', 'lowerarm_l'] as const) {
				const [held, tugged] = STRUNG[name].map(([left, up, ahead]) => way([left + lean * 0.5, up, ahead]));
				arm(name, held.lerp(tugged, strings.tugs), 1);
			}
		}
		if (!lifts || !this.item || this.sheathed) return;
		reach('r', lifts.at, lifts.much);
		this.point('hand_r', stem(this.item), way(RAISED).lerp(way(THRUST), lifts.thrust), lifts.much);
	}

	/** Lays a shield along the left forearm, its face as near to `faces` as that lets it. */
	private brace({ mesh, grip }: NonNullable<Foe['shield']>, faces: Vector3): void {
		const [elbow, wrist] = ['lowerarm_l', 'hand_l'].map((name) => this.figure.getObjectByName(name)!.getWorldPosition(new Vector3()));
		const x = elbow.sub(wrist).normalize();
		const z = faces.addScaledVector(x, -faces.dot(x)).normalize();
		const { parent } = mesh;
		const turn = new Quaternion().setFromRotationMatrix(new Matrix4().makeBasis(x, new Vector3().crossVectors(z, x), z));
		const at = wrist.addScaledVector(x, -PALM).sub(grip.clone().applyQuaternion(turn));
		mesh.scale.setScalar(1).divide(parent!.getWorldScale(new Vector3()));
		mesh.position.copy(parent!.worldToLocal(at));
		mesh.quaternion.copy(parent!.getWorldQuaternion(new Quaternion()).invert().multiply(turn));
	}

	/** Draws the legs up under someone in the air. */
	private tuck(dt: number): void {
		this.leapt += ((this.leaps && !this.seat ? 1 : 0) - this.leapt) * (1 - Math.exp(-dt * 14));
		this.leaps = false;
		if (this.leapt < 1e-3 || !this.kicks) return;
		const { y } = this.figure.rotation;
		const ahead = new Vector3(Math.sin(y), 0, Math.cos(y));
		this.figure.updateMatrixWorld(true);
		const hips = this.hips.bone.getWorldPosition(new Vector3());
		this.kicks.forEach((k, i) => {
			const [up, on] = LEAPS[i];
			const at = new Vector3(Math.cos(y), 0, -Math.sin(y)).multiplyScalar(i ? -0.1 : 0.1).add(hips).addScaledVector(ahead, on).setY(this.at.y + up);
			k.to(at, ahead, this.leapt, ahead.clone().setY(-0.5));
		});
	}

	/** Sends the right foot out ahead. */
	private stamp(): void {
		const much = this.boots;
		this.boots = 0;
		if (much < 1e-3 || !this.kicks || this.seat) return;
		const { y } = this.figure.rotation;
		const ahead = new Vector3(Math.sin(y), 0, Math.cos(y));
		this.figure.updateMatrixWorld(true);
		this.kicks[1].to(this.at.clone().addScaledVector(ahead, BOOT.reach).setY(this.at.y + BOOT.high), ahead, much);
	}

	/** Bends an arm at the elbow so its hand comes to `at`, the elbow toward `pole`. */
	private stretch(side: 'l' | 'r', at: Vector3, pole: Vector3): void {
		const [upper, lower] = ['upperarm', 'lowerarm'].map((n) => this.loose.find((x) => x.limb.bone.name === `${n}_${side}`)?.limb);
		const hand = this.figure.getObjectByName(`hand_${side}`);
		if (!upper || !lower || !hand) return;
		const [shoulder, elbow, wrist] = [upper.bone, lower.bone, hand].map((b) => b.getWorldPosition(new Vector3()));
		const [l1, l2] = [shoulder.distanceTo(elbow), elbow.distanceTo(wrist)];
		const to = at.clone().sub(shoulder);
		const far = Math.min(to.length(), (l1 + l2) * 0.98);
		to.normalize();
		const cos = Math.min(1, Math.max(-1, (l1 * l1 + far * far - l2 * l2) / (2 * l1 * far)));
		const bow = pole.clone().addScaledVector(to, -pole.dot(to)).normalize();
		const bent = shoulder.clone().addScaledVector(to, l1 * cos).addScaledVector(bow, l1 * Math.sqrt(1 - cos * cos));
		this.point(upper.bone.name, elbow.clone().sub(shoulder).normalize(), bent.sub(shoulder), 1);
		lower.bone.getWorldPosition(elbow);
		hand.getWorldPosition(wrist);
		this.point(lower.bone.name, wrist.sub(elbow).normalize(), at.clone().sub(elbow), 1);
	}

	/** Gives up what it holds to whoever asks, still where it was. */
	release(): Item | null {
		const { item } = this;
		this.item = null;
		return item;
	}

	/** Lets go of what it held, where it is. */
	private drop(): void {
		const item = this.release()!;
		// Whoever keeps count of torches sees to theirs.
		if (item.torch) return;
		this.figure.parent?.attach(item.mesh);
		this.falling = { item, speed: 0 };
	}

	/** What was dropped comes down flat. */
	private land(dt: number): void {
		if (!this.falling) return;
		const { item: { mesh }, speed } = this.falling;
		this.falling.speed += 9.8 * dt;
		mesh.position.y = Math.max(this.at.y + LIES, mesh.position.y - speed * dt);
		const up = new Vector3(0, 1, 0).applyQuaternion(mesh.quaternion);
		// One that stands on its point falls some way too.
		const flat = new Quaternion().setFromUnitVectors(up, new Vector3(up.x + 1e-3, 0, up.z).normalize());
		mesh.quaternion.premultiply(new Quaternion().slerp(flat, 1 - Math.exp(-dt * 9)));
	}

	private turn(dt: number, to: Vector3): void {
		const off = Math.atan2(to.x, to.z) - this.figure.rotation.y;
		const round = Math.atan2(Math.sin(off), Math.cos(off));
		const most = Math.min(TURNS * dt, Math.abs(round) * (1 - Math.exp(-dt * EASES)));
		this.figure.rotation.y = heading(this.figure.rotation.y + Math.sign(round) * most);
	}

	/** Takes its step, and walks only as fast as it got on: a wall stops the legs too. */
	/** For how long it has only stood, in seconds. */
	private still = 0;
	/** Where it began to stand and which way it faced, moved on by what it was eased off itself. */
	private readonly rest = { x: 0, z: 0, yaw: 0 };
	/** Where it last walked to, and on what. */
	private readonly stood: { x: number; y: number; z: number; on: Footing | null } = { x: 0, y: 0, z: 0, on: null };

	private move(dt: number): void {
		const from = this.at.clone();
		const { going } = this;
		going.lerp(this.way ? this.way.clone().multiplyScalar(this.pace) : new Vector3(), 1 - Math.exp(-dt * (this.watch ? QUICK : GETS)));
		if (!this.way && going.lengthSq() < 1e-3) going.setScalar(0);
		const wades = wading(this.level.wade?.(this.at) ?? 0);
		// Where others have shoved it since, it goes no more through a wall than by itself.
		const { stood } = this;
		const [x, z] = [this.at.x - stood.x, this.at.z - stood.z];
		const shoved = this.level === stood.on && Math.hypot(x, z) < SHOVED && Math.abs(this.at.y - stood.y) < SHOVED;
		if (shoved) [this.at.x, this.at.z] = [stood.x, stood.z];
		creep(this.level, this.at, GIRTH, this.at.y, (going.x * wades + this.speed.x) * dt + (shoved ? x : 0), (going.z * wades + this.speed.z) * dt + (shoved ? z : 0));
		this.bars?.(shoved ? stood : from, this.at);
		Object.assign(stood, { x: this.at.x, y: this.at.y, z: this.at.z, on: this.level });
		// Off an edge it falls, and does not stand below at once.
		this.at.y = Math.max(this.level.ground(this.at, GIRTH, this.at.y), this.at.y - FALLS * dt);
		if (this.watch) this.turn(dt, this.watch.clone().sub(this.at));
		else if (this.way) this.turn(dt, this.way);
		if (!this.steps || !dt) return;
		const fast = going.length();
		const way = fast > 1e-3 ? going.clone().divideScalar(fast) : null;
		// Long legs take fewer steps for the same ground.
		const went = (way ? Math.max(0, this.at.clone().sub(from).dot(way) / dt) : 0) / this.figure.scale.y;
		this.walks += (Math.min(1, went / (STRIDE / 2)) - this.walks) * (1 - Math.exp(-dt * 9));
		this.steps.timeScale = Math.max(0.5, went / STRIDE);
		const { y } = this.figure.rotation;
		const [ahead, left] = way ? [way.x * Math.sin(y) + way.z * Math.cos(y), way.x * Math.cos(y) - way.z * Math.sin(y)] : [1, 0];
		this.jogs = !!this.jog && ahead > 0.7 && went > (this.jogs ? WALKS : JOGS);
		this.haste += ((this.jogs ? 1 : 0) - this.haste) * (1 - Math.exp(-dt * 7));
		if (this.jog) this.jog.timeScale = Math.max(0.5, went / this.style!.jog!.stride);
		for (const a of this.asides) {
			const share = Math.max(0, { back: -ahead, left, right: -left }[a.way]) ** 2;
			if (way) a.much += (share - a.much) * (1 - Math.exp(-dt * 9));
			a.action.timeScale = Math.max(0.5, went / a.stride);
		}
	}

	/** An arm hangs once any of it above the hand is past use. */
	private useless(side: 'l' | 'r'): boolean {
		return this.limbs.some((l) => l.health <= 0 && (l.name === `upperarm_${side}` || l.name === `forearm_${side}`));
	}

	private hang(dt: number): void {
		const [from, to] = [new Vector3(), new Vector3()];
		for (const side of ['l', 'r'] as const) {
			this.limp[side] += ((this.useless(side) ? 1 : 0) - this.limp[side]) * (1 - Math.exp(-dt * 7));
			if (this.limp[side] < 1e-3) continue;
			for (const [name, straight] of HANGS) {
				const l = this.loose.find((x) => x.limb.bone.name === `${name}_${side}`);
				if (!l) continue;
				l.limb.follow();
				from.copy(l.limb.b).sub(l.limb.a).normalize();
				to.copy(from).lerp(DOWN, straight * this.limp[side]).normalize();
				bend(l.limb.bone, new Quaternion().setFromUnitVectors(from, to));
			}
		}
	}

	private flinch(dt: number): void {
		const along = new Vector3();
		for (const l of this.loose) {
			const limp = /arm/.test(l.limb.name) ? this.limp[l.limb.name.endsWith('_l') ? 'l' : 'r'] : 0;
			// A limp arm swings slower and longer, and trails the body it hangs from.
			l.sway.addScaledVector(l.lean, -(190 - 130 * limp) * dt).addScaledVector(this.speed, -4 * limp * dt).multiplyScalar(Math.exp(-dt * (13 - 10 * limp)));
			l.lean.addScaledVector(l.sway, dt).clampLength(0, 0.9);
			const angle = l.lean.length();
			if (angle < 1e-3) continue;
			l.limb.follow();
			along.copy(l.limb.b).sub(l.limb.a).normalize().cross(l.lean);
			if (along.lengthSq() > 1e-8) bend(l.limb.bone, new Quaternion().setFromAxisAngle(along.normalize(), angle));
		}
	}

	/** Shares the body out between standing, walking and its blows. */
	private act(dt: number): void {
		const left = this.limbs.some((l) => l.name === 'hand_l' && l.left === 1) && !this.useless('l');
		this.kneels += ((this.picks === null ? 0 : 1) - this.kneels) * (1 - Math.exp(-dt * 12));
		if (this.pick && this.picks !== null) this.pick.time = this.picks * (this.pick.getClip().duration - 1e-3);
		this.picks = null;
		const free = this.pick ? 1 - this.kneels : 1;
		this.pick?.setEffectiveWeight(1 - free);
		const rest = free * (this.swing?.update(dt, this.armed ? this.raised : null, this.step, this.item !== null, left, this.watch !== null, this.walks, this.looses) ?? 1);
		const aside = this.asides.reduce((all, a) => all + a.much, 0);
		const ahead = rest * this.walks * Math.max(0, 1 - aside);
		this.steps?.setEffectiveWeight(ahead * (1 - this.haste));
		this.jog?.setEffectiveWeight(ahead * this.haste);
		for (const a of this.asides) a.action.setEffectiveWeight(rest * this.walks * a.much);
		this.idle.setEffectiveWeight(rest * (1 - this.walks) * (1 - (this.swing?.ready ?? 0)));
		this.show(dt);
	}

	/** Goes over from one clip it performs to the next, or back to its own. */
	private show(dt: number): void {
		const { performs } = this;
		if (performs?.action !== this.shown?.action) {
			this.faded?.action.stop();
			[this.faded, this.shown] = [this.shown, null];
		}
		const { faded } = this;
		if (faded) {
			faded.share *= Math.exp(-dt * FADES);
			faded.action.setEffectiveWeight(faded.share);
			if (faded.share < 0.01) {
				faded.action.stop();
				this.faded = null;
			}
		}
		const left = 1 - (this.faded?.share ?? 0);
		if (performs) {
			const { action, t, much } = performs;
			this.shown = { action, share: much * left };
			action.play().setEffectiveWeight(much * left);
			action.paused = true;
			action.time = Math.min(t, action.getClip().duration - 1e-3);
		}
		const rest = left - (this.shown?.share ?? 0);
		if (rest < 1) for (const a of [this.idle, this.steps, this.jog, ...this.asides.map((s) => s.action)]) a?.setEffectiveWeight(a.getEffectiveWeight() * rest);
	}

	/** Closes the hand on what it holds, and both for a blow without. */
	private grip(): void {
		const much = this.swing?.much ?? 0;
		for (const { bone, shut, own } of this.fists) {
			own.copy(bone.quaternion);
			const reins = this.holds?.[bone.name.endsWith('_l') ? 'l' : 'r'] || (this.strings && bone.name.endsWith('_l')) ? 1 : 0;
			bone.quaternion.slerp(shut, Math.max(reins, this.item ? (bone.name.endsWith('_r') ? 1 : this.carries) : this.bow && bone.name.endsWith('_l') ? 1 : much));
		}
	}

	/** Whose eyes of `all` they look into: the nearest before them, or the first when none is. */
	whom(all: readonly Vector3[]): Vector3 {
		const { y } = this.figure.rotation;
		const near = all
			.map((eyes) => ({ eyes, far: Math.hypot(eyes.x - this.at.x, eyes.z - this.at.z), round: Math.atan2(eyes.x - this.at.x, eyes.z - this.at.z) - y }))
			.filter(({ far, round }) => far < NOTICE && Math.abs(Math.atan2(Math.sin(round), Math.cos(round))) < ROUND * 1.5)
			.sort((a, b) => a.far - b.far);
		return near[0]?.eyes ?? all[0];
	}

	/** Turns the head toward `eyes`, or level and ahead when there is nobody near in front. */
	private look(dt: number, eyes: Vector3): void {
		const { bone, face } = this.facing[1];
		const [own, to, q] = [new Vector3(), new Vector3(), new Quaternion()];
		to.copy(eyes).sub(bone.getWorldPosition(own));
		let round = Math.atan2(to.x, to.z) - this.figure.rotation.y;
		round = Math.atan2(Math.sin(round), Math.cos(round));
		let tilt = Math.atan2(to.y - 0.08, Math.hypot(to.x, to.z));
		if (to.length() > NOTICE || Math.abs(round) > ROUND * 1.5) round = tilt = 0;
		round = Math.min(ROUND, Math.max(-ROUND, round)) + this.figure.rotation.y;
		tilt = Math.min(TILT, Math.max(-TILT, tilt));
		to.set(Math.sin(round) * Math.cos(tilt), Math.sin(tilt), Math.cos(round) * Math.cos(tilt));
		this.gaze.lerp(to, dt ? 1 - Math.exp(-dt * 6) : 1).normalize();
		for (const f of this.facing) {
			own.copy(bone === f.bone ? face : f.face).applyQuaternion(f.bone.getWorldQuaternion(q)).normalize();
			bend(f.bone, new Quaternion().slerp(new Quaternion().setFromUnitVectors(own, this.gaze), f.share * (1 - (this.swing?.much ?? 0)) * (1 - (this.performs?.whole ? this.performs.much : 0))));
		}
	}

	/** Lifts the hips until no foot is in the floor: between two poses that each stand on it, legs can reach below. Once down from a jump they are lowered until one is on it. */
	private plant(): void {
		const p = new Vector3();
		const low = Math.min(...this.soles.map((b) => b.getWorldPosition(p).y)) - this.at.y;
		const off = low < -SUNK ? low + SUNK : Math.max(0, low) * (this.swing?.landed ?? 0);
		if (!off) return;
		const { bone } = this.hips;
		bone.getWorldPosition(p).y -= off;
		bone.position.copy(bone.parent!.worldToLocal(p));
		bone.updateWorldMatrix(false, true);
	}

	/** Raises its whole body off the floor. */
	private lift(much: number): void {
		const { bone } = this.hips;
		const at = bone.getWorldPosition(new Vector3());
		at.y += much;
		bone.position.copy(bone.parent!.worldToLocal(at));
		bone.updateWorldMatrix(false, true);
	}

	/** Brings what has gone into a wall back out of it, and the whole body with it: a head thrown back stops there. */
	private clear(dt: number): void {
		const thrown = this.lean.length() > THROWN;
		const { at, rest } = this;
		const { y: yaw } = this.figure.rotation;
		const stirred = Math.hypot(at.x - rest.x, at.z - rest.z) > STIRRED || Math.cos(yaw - rest.yaw) < Math.cos(TURNED);
		if (thrown || this.going.lengthSq() || this.swing?.out || stirred) {
			this.still = 0;
			Object.assign(rest, { x: at.x, z: at.z, yaw });
		} else this.still += dt;
		if (this.still >= SETTLES) return;
		const near = { x: this.at.x, z: this.at.z };
		this.level.collide(near, WIDEST, this.at.y);
		if (near.x === this.at.x && near.z === this.at.z) return;
		const [least, most] = [new Vector3(), new Vector3()];
		for (const l of this.limbs) {
			// Nobody is pushed about by their own blow.
			if (this.swing?.out && /(arm|hand)_[lr]$/.test(l.name)) continue;
			l.follow();
			for (const p of [l.a, l.b]) {
				const free = { x: p.x, z: p.z };
				this.level.collide(free, l.r, p.y);
				const out = new Vector3(free.x - p.x, 0, free.z - p.z);
				least.min(out);
				most.max(out);
			}
		}
		const out = least.add(most);
		if (out.lengthSq() < 1e-8) return;
		// One thrown at a wall stops dead; one who walks or stands too near it eases off.
		const much = thrown ? 1 : (1 - Math.exp(-dt * 14)) * (1 - this.still / SETTLES);
		at.addScaledVector(out, much);
		rest.x += out.x * much;
		rest.z += out.z * much;
		out.normalize();
		for (const v of [this.lean, this.sway, this.speed]) v.addScaledVector(out, Math.max(0, -v.dot(out)) * 0.5);
		this.figure.updateWorldMatrix(false, true);
	}

	/** `eyes` is who they look at, unless they face someone. */
	update(dt: number, eyes: Vector3): void {
		if (this.shoved.lengthSq()) this.tell('hips', 0);
		this.land(dt);
		for (const l of [this.lent.armour, this.lent.cuts]) l.left = Math.max(0, l.left - dt);
		astride(this.hips.bone, this.seat?.horse ?? null);
		if (this.fallen) return this.fallen.update(dt);
		if (!this.seat) this.move(dt);
		this.speed.multiplyScalar(Math.exp(-dt * DRAG));
		if (this.dazed > 0) {
			const { y } = this.figure.rotation;
			const [back, aside] = [DAZED * Math.min(1, this.dazed * 3), Math.sin(this.dazed * 7) * 0.6];
			this.sway.add(new Vector3(-Math.sin(y) + Math.cos(y) * aside, 0, -Math.cos(y) - Math.sin(y) * aside).multiplyScalar(back * dt));
			this.dazed -= dt;
		}
		this.sway.addScaledVector(this.lean, -160 * dt).multiplyScalar(Math.exp(-dt * 14));
		this.lean.addScaledVector(this.sway, dt);
		// The mixer only writes a bone its clip has moved, so the bend is taken off before it runs.
		for (const b of this.bent) b.bone.quaternion.copy(b.own);
		for (const l of this.loose) l.limb.bone.quaternion.copy(l.own);
		for (const f of this.fists) f.bone.quaternion.copy(f.own);
		this.hips.bone.position.copy(this.hips.own);
		this.kicks?.forEach((k) => k.rest());
		const beat = (this.stopped > 0 ? dt * 0.1 : dt) * this.brisk;
		this.numb -= dt;
		this.stopped -= dt;
		this.act(beat);
		if (this.seat) this.sat(this.seat);
		else this.unsat(dt);
		this.mixer.update(beat);
		this.hips.own.copy(this.hips.bone.position);
		this.kicks?.forEach((k) => k.keep());
		if (this.seat) this.place(this.seat);
		this.grip();
		for (const b of this.bent) b.own.copy(b.bone.quaternion);
		if (this.seat) this.upright(this.seat);
		for (const l of this.loose) l.own.copy(l.limb.bone.quaternion);
		this.look(dt, (!this.glances && this.watch) || eyes);
		const shot = (this.draws = this.hex ?? (this.looses ? this.raised : null));
		this.hex = null;
		this.way = this.watch = this.raised = null;
		this.looses = false;
		const back = this.item ? RISES * this.high * (this.swing?.much ?? 0) : 0;
		const down = -back;
		if (Math.abs(down) > 1e-3) {
			const left = new Vector3(Math.cos(this.figure.rotation.y), 0, -Math.sin(this.figure.rotation.y));
			for (const { bone, share } of this.bent) if (bone.name.startsWith('spine')) bend(bone, new Quaternion().setFromAxisAngle(left, down * share * 1.5));
		}
		const angle = this.lean.length();
		if (angle > 1e-3) {
			const axis = new Vector3(0, 1, 0).cross(this.lean).normalize();
			for (const { bone, share } of this.bent) bend(bone, new Quaternion().setFromAxisAngle(axis, angle * share));
		}
		this.tuck(dt);
		this.stamp();
		this.bear(dt);
		this.hang(dt);
		this.flinch(dt);
		if (this.swing && (this.swing.out || this.swing.ready > 0.01)) this.plant();
		if (this.swing?.rises && !this.seat) this.lift(this.swing.rises);
		this.clear(dt);
		this.aim(dt, shot);
		this.performs = null;
	}
	/** Sits it in the clip `sit`, `much` of the way, and it is ready to be put somewhere. */
	astride(sit: AnimationClip, mount?: AnimationClip): void {
		this.sits ??= this.mixer.clipAction(sit).setEffectiveWeight(0).play();
		if (mount && !this.climbs) {
			this.climbs = this.mixer.clipAction(mount).setEffectiveWeight(0).play();
			this.climbs.paused = true;
		}
		this.limber();
	}

	/** Stretches its legs out side by side under its hips, as one who lies has them, until it is updated again. */
	straighten(): void {
		this.limber();
		this.figure.updateMatrixWorld(true);
		const { y } = this.figure.rotation;
		const ahead = new Vector3(Math.sin(y), 0, Math.cos(y));
		this.kicks!.forEach((k) => k.straight(ahead));
	}

	/** Lets its legs be put where they are wanted, beside what its clips do with them. */
	limber(): void {
		this.kicks ??= [new Kick(this.figure, 'l'), new Kick(this.figure, 'r')];
	}

	private sat({ much, climb }: NonNullable<Foe['seat']>): void {
		const up = climb !== undefined && this.climbs ? 1 - much : 0;
		const rest = Math.max(0, 1 - much - up);
		this.stands(rest);
		this.sits?.setEffectiveWeight(much);
		this.climbs?.setEffectiveWeight(up);
		if (up && this.climbs) this.climbs.time = climb! * this.climbs.getClip().duration;
		this.going.setScalar(0);
	}

	/** Lets go of the clips of a seat it no longer has, the sitting one within a moment. */
	private unsat(dt: number): void {
		this.climbs?.setEffectiveWeight(0);
		const left = this.sits?.getEffectiveWeight();
		if (!left) return;
		const much = left < 0.01 ? 0 : left * Math.exp(-dt * UNSITS);
		this.stands(1 - much);
		this.sits!.setEffectiveWeight(much);
	}

	/** Leaves the clips of one on their feet a share of what they have. */
	private stands(share: number): void {
		for (const a of [this.idle, this.steps, this.jog, this.pick, ...this.asides.map((s) => s.action)]) a?.setEffectiveWeight(a.getEffectiveWeight() * share);
	}

	/** Puts its hips where the seat says, facing its way. */
	private place({ hips, yaw, much, feet, stirrup = 0, climb, base }: NonNullable<Foe['seat']>): void {
		this.figure.rotation.y = yaw;
		if (climb !== undefined && base && this.climbs) {
			// The clip lifts it from its feet; near the top it is drawn onto the seat.
			this.at.copy(base);
			this.figure.updateMatrixWorld(true);
			this.at.addScaledVector(hips.clone().sub(this.hips.bone.getWorldPosition(new Vector3())), drawn(climb));
			return;
		}
		this.figure.updateMatrixWorld(true);
		this.at.add(hips.clone().sub(this.hips.bone.getWorldPosition(new Vector3())));
		if (!feet || !this.kicks) return;
		this.figure.updateMatrixWorld(true);
		const ahead = new Vector3(Math.sin(yaw), 0, Math.cos(yaw));
		const out = new Vector3(Math.cos(yaw), 0, -Math.sin(yaw));
		// The left foot may be in its stirrup before the right leg is over.
		this.kicks.forEach((k, i) => k.to(feet[i], ahead.clone().addScaledVector(out, i ? -SPLAYS : SPLAYS).normalize(), i ? much : Math.max(much, stirrup), toes(ahead, i ? out.clone().negate() : out)));
	}

	/** Sits it up: the sit clip is for a chair, and leans back further than a rider does. */
	private upright({ yaw, much }: NonNullable<Foe['seat']>): void {
		const spine = this.figure.getObjectByName('spine_02');
		const neck = this.figure.getObjectByName('neck_01');
		if (!spine?.parent || !neck) return;
		this.figure.updateMatrixWorld(true);
		const from = neck.getWorldPosition(new Vector3()).sub(spine.getWorldPosition(new Vector3())).normalize();
		const to = new Vector3(Math.sin(yaw) * RIDES, 1, Math.cos(yaw) * RIDES).normalize();
		const turn = new Quaternion().slerp(new Quaternion().setFromUnitVectors(from, to), much);
		const parent = spine.parent.getWorldQuaternion(new Quaternion());
		spine.quaternion.premultiply(parent.clone().invert().multiply(turn).multiply(parent));
	}

	dispose(): void {
		this.mixer.stopAllAction();
		this.mixer.uncacheRoot(this.figure);
		this.figure.removeFromParent();
		this.blood.dispose();
		this.stave?.mesh.geometry.dispose();
		this.falling?.item.mesh.removeFromParent();
		(this.item ?? this.falling?.item)?.blood?.dispose();
	}
}
