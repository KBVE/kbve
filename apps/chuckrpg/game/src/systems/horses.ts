import { AnimationMixer, CanvasTexture, LoopRepeat, Vector3, type AnimationAction, type ShaderMaterial, type Bone, type Object3D, type Scene, type SkinnedMesh, type Texture } from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { clone } from 'three/addons/utils/SkeletonUtils.js';
import { addComponent, addEntity, query } from 'bitecs';
import { Chase } from '../chase';
import { FOLK, guide, hitch, post } from '../folk';
import { file } from '../files';
import { Bleeds, Bulk, Enemy, Hide, In, Mark, Rider, type Game, type System } from '../game';
import { COATS, GIRTH, unhoused, dyed, HEALTH, HERD, again, recolour, kept as keeping, HITCH, SULKS, fare, leave, mood, PACE, STABLE, STRIDES, foal, graze, home, belonging, saddled, wound, type Gait, type Horse } from '../horse';
import { Coat } from '../blood';
import { surface } from '../psx';
import { settles, show } from '../resting';
import { ABOUT, CUTS } from '../day';
import { LINKS, link, rerig } from '../reined';
import { gait, mounted, ride, type Ride } from '../ride';
import { fastest, tread } from '../slope';
import { View, toured } from '../view';
import type { Seat } from '../legs';
import { Rope, type Tube } from '../rope';
import { owns, stock, wears } from '../saddle';
import { turns } from '../search';
import { footing, ground } from '../valley';
import { parted } from '../closing';
import { EYE } from '../walker';
import { fit, flesh } from '../flesh';
import { words } from '../words';
import { sorted } from '../sorts';
import { HORSE } from './crowd';
import { allied, called as passing } from './foes';

/** How far off one is still moved and drawn, and beyond which its legs are moved only every fourth frame, in metres. */
const SEEN = 110;
const NEAR = 40;
/** How long one gait takes to become another, in seconds. */
const BLENDS = 0.35;
/** How far apart its feet are along it, to lean it with the slope, in metres. */
const LONG = 0.95;
/** How near the saddled horse one must be to get on, how far above its back the rider's eyes are, and where they get down, in metres. */
const REACH = 2.6;
const SEAT = 1.0;
/** How far above its back bone the rider's hips sit on the saddle, in metres. */
const SADDLE = 0.27;
/** Getting on: how far from the horse's middle they stand at the stirrup, how high over the saddle the eyes go, and how far the knees give on landing, in metres. */
const STEPS = 0.75;
/** How far a rider can turn to look round from the horse's head, in radians: the body twists, the head turns, and no further. */
const LOOKS = (130 * Math.PI) / 180;
/** How near one of the party's horses has to be for the corner to show how it is, in metres. */
const SHOWS = 8;
/** Below how fast, in metres a second, a rider can get down. */
const STOPS = 0.6;
/** The longest an ally finishes something before getting on anyway, in seconds. */
const WAITS = 12;
/** How far through the mount the player takes to come from where they stood to the foot of the climb. */
const STANDS = 0.15;
/** How far ahead of or behind a horse's middle one goes round it, in metres. */
const ROUNDS = 2.2;
/** Where the rider holds the reins: above their bones and ahead of them, in metres. */
const GRIP = { above: 0.4, ahead: 0.3 };
/** How far to its own side one hand holds both reins, in metres. */
const ONE = 0.07;
/** How fast a horse turns on the spot before it is seen to step round, and at what turn it steps at its walk's own pace, in radians a second. */
const PIVOTS = 0.25;
const STEPS_ROUND = 0.8;
/** How much longer the reins are than the gap from bit to hands that hold them. */
const HELD = 1.08;
/** And than from bit to saddle at least, while nobody holds them. */
const LOOSE = 1.15;
/** The bones down its back and neck, and down its head, that the reins lie over, and how far out from each its hide is, in metres. */
export const LIES_OVER: [string, number][][] = [
	[
		['spine_02_x', 0.32],
		['spine_03_x', 0.32],
		['c_subneck_1_x', 0.3],
		['c_subneck_2_x', 0.25],
		['c_subneck_3_x', 0.19],
		['neck_x', 0.16],
		['head_x', 0.15],
	],
	[
		['c_jawbone_x', 0.13],
		['c_nose_01_x', 0.08],
	],
];
/** An ally's inside hand in a turn: the turn that draws it fully, and how far back, out and down it goes; and how far both hands give with a canter's stride, in metres. */
const PULLS = { full: 1.2, back: 0.1, out: 0.06, up: 0.04, gives: 0.04 };
/** How much longer each rein is than the way from the bit to the saddle. */
const SLACK = 1.2;
const ASIDE = 1.3;
/** How far off the player's own horse is still shown on the compass, in metres. */
const FINDS = 80;
/** How long a dying horse takes to go down, in seconds, how far over it lies, in radians, and how high its belly is over its hooves, in metres. */
const FALLS = 0.9;
const LIES = 1.45;
const BELLY = 1.0;
/** How much nearer their horse an ally on the way to it has to come, in metres; for how long they may not before they are up on it, unseen, and before they come along on foot, seen, in seconds; and how far the player or that horse goes on before they try it again, and within which they try another till then, in metres. */
const NEARS = 0.4;
const HELD_UP = [8, 14];
const GOES_ON = 15;
/** How near the end of a leg round their horse is near enough, and how near it is where no way leads all the way, in metres. */
const ENDS = 0.35;
const AS_NEAR = 1.6;
/** Every how many frames one that stands still is looked at for room again. */
const RECHECKS = 8;
/** How far from its middle any of it is, in metres, and how much more is kept for each metre it is off, for a camera that turns fast. */
const WHOLE = 4;
const TURNED = 0.15;
/** How much heavier than a man it is to push. */
const HEAVY = 6;
/** How fast its legs may go beside how fast its clip strides, for speeds the clips were not made at. */
const QUICKEST = 1.7;

type Spot = { x: number; z: number };
const apart = (a: Spot, b: Spot): number => Math.hypot(a.x - b.x, a.z - b.z);

/** A horse for another player to be seen on, and what is needed to have it go. */
export interface Loan {
	root: Object3D;
	mixer: AnimationMixer;
	acts: Record<Gait, AnimationAction>;
	back: Object3D;
	stirrups: [Object3D, Object3D];
	free: () => void;
}

interface Shown {
	/** Its saddle and bridle, drawn while it wears them. */
	tack: Object3D[];
	horse: Horse;
	root: Object3D;
	mixer: AnimationMixer;
	acts: Record<Gait, AnimationAction>;
	playing: Gait;
	owed: number;
	back: Bone | null;
	/** Its stirrups, left and right. */
	stirrups: [Bone, Bone] | null;
	reins: [Bone, Bone] | null;
	/** The reins as they hang, from the bit, the jaw they hang from, and the bones that carry them. */
	ropes: { rope: Rope; bit: Vector3; links: Object3D[] }[];
	jaw: Object3D | null;
	/** The bones down its back and neck to its head, and down its head, which the reins lie over. */
	spine: Object3D[][];
	/** Whether it has been drawn: once wherever it is, or the first sight of it would stop the game while its coat is taken up. */
	drawn: boolean;
	/** Where it was last found to have room. */
	clear: { x: number; z: number };
	/** Its part of the world's room. */
	bulk: (typeof Bulk)[number];
	e: number;
	/** Whether it throws a shadow in the sun: only near enough to fall on the sun's map. */
	casts: boolean;
	/** How fast it is turning, right above 0, in radians a second, and its yaw when last looked at. */
	spin: number;
	was: number;
	/** Where an ally riding it holds the reins. */
	held: [Vector3, Vector3] | null;
	/** Whether it lay dead when last looked at. */
	fell: boolean;
}

/** Has it bear nothing of the horse it stands in for: neither blood, nor the arrows stuck in it, nor a dead weight. */
export function anew({ e, bulk }: { e: number; bulk: { weight: number } }): void {
	bulk.weight = HEAVY;
	Hide[e] = { ...Hide[e] };
	if (!Bleeds[e]) return;
	Bleeds[e].coat.dispose();
	Bleeds[e].coat.load = 0;
}

/** How far into the saddle they are, 0 to 1: from when they are over it getting on, to when they leave it getting off. */
const settled = ({ on, off }: { on: number; off: number | null }): number => Math.min(Math.max(0, (on - 0.75) / 0.25), off === null ? 1 : Math.max(0, 1 - off / 0.3));

/** The valley's wild herd, which grazes in a meadow and bolts from whoever runs at it, and a saddled horse by the altar. */
const FEELS = { happy: 'horse.happy', content: 'horse.content', uneasy: 'horse.uneasy', unhappy: 'horse.unhappy' } as const;
/** How a horse is called where its rider reads how it is: "Horse: uneasy, hurt". */
export const called = ({ feels, hurt }: ReturnType<typeof mood>): string => words(hurt ? 'horse.hurt' : 'horse.well', { feels: words(FEELS[feels]) });

/** An ally going to, on or getting off a horse of the party's: which, how far through getting on or off, where their hips were on the ground, and how it keeps up with the player's. */
interface Aboard {
	s: Shown;
	r: Ride;
	step: 'walk' | 'on' | 'ride' | 'off';
	t: number;
	chase: Chase;
	/** How near the horse they have been on their way to it, and how long ago. */
	near: number;
	long: number;
	/** By which end of the horse they go round it, its head, 1, or its tail, -1, and the leg they are on: 0 past that end on its left, 1 to the corner on its right, 2 to its side. */
	end: 1 | -1;
	leg: 0 | 1 | 2 | null;
}

export function horses(game: Game, scene: Scene): System {
	const { feet, keys, me, pack } = game;
	// Before they are loaded, the save keeps them as it found them.
	game.keeps.push((save) => {
		const party = game.herd.filter((h) => h.own !== undefined);
		if (save.outside) save.outside.horses = party.length ? party.map(keeping) : game.resumes?.outside?.horses;
	});
	const random = Math.random;
	const herd: Shown[] = [];
	const middle = { ...home };
	const [at, last] = [new Vector3(), new Vector3()];
	let loading = false;
	let first = true;
	let ticks = 0;
	const view = new View(game.stage.camera);
	/** The saddled horse while it is ridden: how far they are through getting on, 0 to 1, and getting off, or null; where they stood, and where they will land. */
	let riding: { s: Shown; r: Ride; on: number; off: number | null; leaves: boolean; stood: Vector3; land: Vector3 } | null = null;
	/** The allies going to, on or getting off a horse of the party's. */
	/** How long each ally called to their horse has been finishing what they were at, in seconds. */
	const waits = new Map<number, number>();
	/** The horses that allies gave up on, and where the player and the horse were then. */
	let leaves: { e: number; s: Shown; player: Spot; horse: Spot }[] = [];
	const aboard = new Map<number, Aboard>();
	const eye = new Vector3();
	const smooth = (x: number) => {
		const k = Math.max(0, Math.min(1, x));
		return k * k * (3 - 2 * k);
	};
	const held = (...codes: string[]) => (codes.some((c) => keys.has(c)) ? 1 : 0);
	/** The ground `far` out from a horse's right side. */
	const offside = (h: Horse, far: number) => {
		const at = new Vector3(h.x + Math.cos(h.yaw) * far, 0, h.z - Math.sin(h.yaw) * far);
		at.y = ground(at);
		return at;
	};

	/** One surface for each colour a horse comes in, made from the one picture. */
	let coats: Texture[] | null = null;
	let manes: ShaderMaterial[] | null = null;
	const recoloured = (map: Texture, paint: (texels: Uint8ClampedArray, coat: number) => void): ((coat: number) => Texture) => {
		const image = map.image as CanvasImageSource & { width: number; height: number };
		const canvas = document.createElement('canvas');
		[canvas.width, canvas.height] = [image.width, image.height];
		const pen = canvas.getContext('2d', { willReadFrequently: true })!;
		pen.drawImage(image, 0, 0);
		const page = pen.getImageData(0, 0, image.width, image.height);
		return (coat) => {
			const texels = new ImageData(new Uint8ClampedArray(page.data), page.width, page.height);
			paint(texels.data, coat);
			const out = document.createElement('canvas');
			[out.width, out.height] = [page.width, page.height];
			out.getContext('2d')!.putImageData(texels, 0, 0);
			const t = new CanvasTexture(out);
			[t.flipY, t.wrapS, t.wrapT] = [map.flipY, map.wrapS, map.wrapT];
			return t;
		};
	};

	async function load(): Promise<void> {
		const gltf = await new GLTFLoader().loadAsync(file('models/horse.glb'));
		sorted(gltf.scene);
		gltf.scene.traverse((o) => {
			const mesh = o as SkinnedMesh;
			if (!mesh.isSkinnedMesh) return;
			const map = (mesh.material as unknown as { map: Texture }).map;
			mesh.material = surface({ map, smooth: true });
			mesh.frustumCulled = false;
			if (mesh.name === 'mane') {
				const paint = recoloured(map, dyed);
				manes = COATS.map((_, i) => surface({ map: paint(i), smooth: true, cut: true, hair: true }));
			}
			if (mesh.name !== 'horse') return;
			const paint = recoloured(map, recolour);
			coats = COATS.map((_, i) => paint(i));
		});
		const rig = rerig(gltf.scene);
		const shape = fit(gltf.scene);
		const of = (name: string) => gltf.animations.find((a) => a.name === name)!;
		const moved = (root: Object3D) => {
			const mixer = new AnimationMixer(root);
			return { mixer, acts: Object.fromEntries((['Idle', 'Eat', 'Walk', 'Trot', 'Canter', 'Gallop'] as const).map((g) => [g, mixer.clipAction(of(g)).setLoop(LoopRepeat, Infinity)])) as Record<Gait, AnimationAction> };
		};
		const lent = manes && coats && { mane: manes[0], horse: surface({ map: coats[0], smooth: true }) };
		game.loans = () => {
			const root = clone(gltf.scene);
			root.traverse((o) => {
				if (lent && (o.name === 'horse' || o.name === 'mane')) (o as SkinnedMesh).material = lent[o.name];
				if ((o as SkinnedMesh).isSkinnedMesh) o.layers.enable(CUTS);
			});
			const [back, l, r] = ['spine_02_x', 'cc_stirrup_l', 'cc_stirrup_r'].map((name) => root.getObjectByName(name) ?? root);
			const { mixer, acts } = moved(root);
			const free = () => {
				mixer.stopAllAction();
				mixer.uncacheRoot(root);
				root.removeFromParent();
				root.traverse((o) => (o as SkinnedMesh).isSkinnedMesh && (o as SkinnedMesh).skeleton.dispose());
			};
			return { root, mixer, acts, back, stirrups: [l, r], free };
		};
		const riders = FOLK.filter((f) => f.horse !== undefined);
		for (let i = 0; i < HERD + STABLE + riders.length; i++) {
			const rider = riders[i - HERD - STABLE];
			const root = clone(gltf.scene);
			const { mixer, acts } = moved(root);
			const was = game.resumes?.outside?.horses?.find((k) => k.own === i - HERD);
			const horse = rider ? belonging(rider.id, hitch(post(rider, game.hours)), rider.horse!) : i < HERD ? foal(i, random) : was ? again(random, was) : saddled(random, i - HERD);
			const tack: Object3D[] = [];
			const blood = new Coat();
			let skin: SkinnedMesh | null = null;
			// Only the one kept by the altar is saddled.
			root.traverse((o) => {
				if (o.name === 'horse' && coats) {
					skin = o as SkinnedMesh;
					skin.material = surface({ map: coats[horse.coat ?? 0], smooth: true, blood });
				}
				if (o.name === 'mane' && manes) (o as SkinnedMesh).material = manes[horse.coat ?? 0];
				if (!o.name.startsWith('tack')) return;
				o.visible = !!horse.tame;
				tack.push(o);
			});
			acts[horse.gait].play();
			// Each starts its clip somewhere else in it, so they do not graze as one.
			mixer.update(random() * 10);
			scene.add(settles(root));
			root.updateMatrixWorld(true);
			const jaw = rig && root.getObjectByName(rig.jaw);
			const lines = (['l', 'r'] as const).map((side, i) => {
				const links = Array.from({ length: LINKS }, (_, k) => root.getObjectByName(link(side, k))!);
				if (!rig || !jaw || links.includes(undefined as never)) return null;
				const [from, to] = [links[0].getWorldPosition(new Vector3()), links[LINKS - 1].getWorldPosition(new Vector3())];
				return { rope: new Rope(from, to, LINKS, SLACK), bit: rig.bits[i], links };
			});
			let back: Bone | null = null;
			const irons: Bone[] = [];
			const ropes: Bone[] = [];
			root.traverse((o) => {
				if (o.name === 'spine_02_x') back = o as Bone;
				if (o.name === 'cc_stirrup_l') irons[0] = o as Bone;
				if (o.name === 'cc_stirrup_r') irons[1] = o as Bone;
				if (o.name === 'cc_rein_l') ropes[0] = o as Bone;
				if (o.name === 'cc_rein_r') ropes[1] = o as Bone;
			});
			const e = addEntity(game.ecs);
			addComponent(game.ecs, e, Bulk);
			addComponent(game.ecs, e, In);
			addComponent(game.ecs, e, Hide);
			if (skin) {
				addComponent(game.ecs, e, Bleeds);
				Bleeds[e] = { coat: blood, skin };
			}
			In[e] = 'valley';
			const bones: Object3D[] = [];
			root.traverse((o) => {
				if ((o as Bone).isBone) bones.push(o);
			});
			if (horse.own !== undefined) {
				addComponent(game.ecs, e, Mark);
				Mark[e] = { kind: 'mount', far: FINDS };
			}
			Hide[e] = { bones, low: 0.55, high: 2.1, dead: () => horse.down !== undefined, hurt: (harm, way) => wound(horse, harm, way), within: shape ? flesh(root, shape) : undefined };
			const bulk = (Bulk[e] = { at: new Vector3(horse.x, ground(horse), horse.z), ...HORSE, weight: HEAVY, yaw: horse.yaw });
			game.herd.push(horse);
			herd.push({ tack, horse, root, mixer, acts, playing: horse.gait, owed: 0, clear: { x: NaN, z: NaN }, drawn: false, back, bulk, e, stirrups: irons.length === 2 ? [irons[0], irons[1]] : null, reins: ropes.length === 2 ? [ropes[0], ropes[1]] : null, ropes: lines.every(Boolean) ? (lines as Shown['ropes']) : [], jaw: jaw ?? null, spine: LIES_OVER.map((chain) => chain.map(([n]) => root.getObjectByName(n)).filter((b): b is Object3D => !!b)), casts: false, spin: 0, was: horse.yaw, held: null, fell: horse.down !== undefined });
		}
	}

	const carries = (s: Shown) => [...aboard.values()].find((a) => a.s === s);
	const rides = (s: Shown) => Rider[[...aboard].find(([, a]) => a.s === s)?.[0] ?? -1];

	/** Allies take their horses when the player is up on theirs and all is quiet, and get down when they get down or a fight starts. */
	function board(dt: number, kept: Game['pack']['kept']): void {
		const want = !!riding && riding.on >= 1 && riding.off === null && (game.fray?.calm ?? true) && game.outside;
		const party = allied(game).filter((e) => !Enemy[e].fallen && !passing(e));
		for (const [e, a] of aboard) if (!party.includes(e) && !Rider[e]) alight(e, a);
		for (const e of [...waits.keys()]) if (!want || !party.includes(e) || aboard.has(e)) {
			waits.delete(e);
			game.fray?.called.delete(e);
		}
		leaves = want ? leaves.filter((l) => apart(l.player, feet) < GOES_ON && apart(l.horse, l.s.horse) < GOES_ON) : [];
		party.forEach((e) => {
			const a = aboard.get(e);
			const own = a?.s.horse.own;
			if (a && own !== undefined && (a.s.horse.down !== undefined || (a.step === 'walk' && !owns(kept, own)))) return alight(e, a);
			if (a && !want && a.step !== 'off') return a.step === 'walk' ? alight(e, a) : Object.assign(a, { step: 'off', t: 0 });
			if (a || !want) return;
			const taken = new Set([...aboard.values()].map((x) => x.s));
			const off = (x: Shown) => apart(x.horse, Enemy[e].at);
			const left = leaves.filter((l) => l.e === e);
			const free = herd.filter((x) => x.horse.own !== undefined && x !== riding?.s && !taken.has(x) && x.horse.down === undefined && owns(kept, x.horse.own) && (!left.length || (off(x) < GOES_ON && !left.some((l) => l.s === x))));
			const [s] = free.sort((x, y) => off(x) - off(y));
			if (!s) {
				waits.delete(e);
				return void game.fray?.called.delete(e);
			}
			// What they are about they finish first, and take up nothing new.
			const waited = (waits.get(e) ?? 0) + dt;
			waits.set(e, waited);
			game.fray?.called.add(e);
			if (game.fray?.busy(e) && waited < WAITS) return;
			waits.delete(e);
			game.fray?.called.delete(e);
			Enemy[e].astride(game.figures.clip('saddle'), game.figures.clip('mount'));
			Enemy[e].stow(true);
			aboard.set(e, { s, r: mounted(s.horse.yaw), step: 'walk', t: 0, chase: new Chase(), near: Infinity, long: 0, end: 1, leg: null });
			game.astride.add(e);
		});
	}

	/** Whoever else rides gets on when they mean to and their horse is there, and down when they are where they were going. */
	function saddle(): void {
		for (const e of query(game.ecs, [Rider, Enemy])) {
			const rider = Rider[e];
			const a = aboard.get(e);
			if (a?.s.horse.down !== undefined) alight(e, a!);
			else if (a?.step === 'ride' && !rider.way.length && Math.abs(a.r.speed) < STOPS / 2) Object.assign(a, { step: 'off', t: 0 });
			if (a || !rider.up || !rider.way.length) continue;
			const s = herd.find((x) => x.horse.keeper === rider.horse && x.horse.down === undefined);
			if (!s) continue;
			Enemy[e].astride(game.figures.clip('saddle'), game.figures.clip('mount'));
			aboard.set(e, { s, r: mounted(s.horse.yaw), step: 'walk', t: 0, chase: new Chase(), near: Infinity, long: 0, end: 1, leg: null });
			game.astride.add(e);
		}
	}

	function alight(e: number, a: { s: Shown }): void {
		const h = a.s.horse;
		if (Enemy[e]) {
			Enemy[e].seat = null;
			Enemy[e].stow(false);
		}
		if (Bulk[e]) Bulk[e].under = false;
		Object.assign(h, { gait: 'Idle', to: null, until: h.clock + 6, post: leave(h, h, HITCH * 3) });
		aboard.delete(e);
		game.astride.delete(e);
	}

	/** Its rider keeps beside and behind the player's horse, on its own side, at the pace that takes. */
	let sulked = false;
	/** Whether the rider's heels get a gallop: not from a horse too unhappy, which says so once each time it is asked. */
	function spurs(h: Horse, asks: boolean): boolean {
		const sulks = (h.content ?? 1) < SULKS;
		if (asks && sulks && !sulked) pack.news.push(words('news.horse_sulks'));
		sulked = asks && sulks;
		return asks && !sulks;
	}
	function follow(s: Shown, a: Aboard, dt: number, rider?: (typeof Rider)[number]): void {
		const h = s.horse;
		const { r } = a;
		if (a.step === 'ride' && rider) ride(r, dt, { ...guide(rider, h, r, dt, turns), most: fastest(h, r.yaw) });
		else if (a.step === 'ride' && riding) ride(r, dt, a.chase.reins(h, r, riding.s.horse, riding.r, dt));
		else ride(r, dt, { ahead: 0, spurs: false, looks: r.yaw });
		goes(h, r, dt);
	}

	/** Takes a ridden horse where it is going, and stops it before ground too steep for it. */
	function goes(h: Horse, r: Ride, dt: number): void {
		h.yaw = r.yaw;
		if (!tread(h, r.yaw, r.speed * dt)) r.speed = 0;
		h.gait = gait(r.speed);
	}

	/** Whether the player sees any of these places, or may in a moment: past the houses as they are drawn, as `ground` has them without a doorway. */
	const looked = (...all: Vector3[]): boolean => {
		const { position } = game.stage.camera;
		return all.some((p) => view.has(p, 0.6 + p.distanceTo(position) * TURNED) && !game.struck(position, p));
	};
	/** The head, the shoulders, the middle and the feet of who stands at `at`. */
	const body = (at: Vector3): Vector3[] => {
		const across = game.stage.camera.position.clone().sub(at).setY(0).normalize().multiplyScalar(0.4);
		return [[0, 1.7], [1, 1.35], [-1, 1.35], [0, 0.9], [0, 0.2]].map(([side, up]) => new Vector3(at.x - across.z * side, at.y + up, at.z + across.x * side));
	};
	/** The head, the rump and the middle of a horse, and the head of who sits on it. */
	const mount = (h: Horse, saddle: Vector3): Vector3[] =>
		[[1.3, 0], [-1.05, -0.4], [0, -0.5], [0, 0.8]].map(([on, up]) => new Vector3(h.x + Math.sin(h.yaw) * on, saddle.y + up, h.z + Math.cos(h.yaw) * on));

	/** Has an ally who gets no nearer to their horse be up on it while nobody looks, or else leave it and come along on foot. */
	function heldUp(e: number, a: Aboard, saddle: Vector3, dt: number): void {
		const { at } = Enemy[e];
		const { horse } = a.s;
		const far = Math.hypot(horse.x - at.x, horse.z - at.z);
		if (far < a.near - NEARS) [a.near, a.long] = [far, 0];
		a.long += dt;
		if (a.long < HELD_UP[0]) return;
		if (!parted(at, horse, game.hours) && !looked(...body(at), ...mount(horse, saddle))) a.step = 'ride';
		else if (a.long > HELD_UP[1]) {
			alight(e, a);
			leaves.push({ e, s: a.s, player: { x: feet.x, z: feet.z }, horse: { x: horse.x, z: horse.z } });
		}
	}

	/** Walks an ally to their horse's right side, up into the saddle, and down again, as the player does. */
	function seat(e: number, a: NonNullable<ReturnType<typeof aboard.get>>, dt: number): void {
		const foe = Enemy[e];
		const { s } = a;
		const h = s.horse;
		if (!foe || !s.back) return alight(e, a);
		s.root.updateMatrixWorld(true);
		const saddle = s.back.getWorldPosition(new Vector3());
		saddle.y += SADDLE;
		const feet = s.stirrups ? ([s.stirrups[0].getWorldPosition(new Vector3()), s.stirrups[1].getWorldPosition(new Vector3())] as [Vector3, Vector3]) : undefined;
		const side = offside(h, STEPS);
		if (a.step === 'walk' && !Rider[e]) heldUp(e, a, saddle, dt);
		if (!aboard.has(e)) return;
		if (a.step === 'walk') {
			// From its left, round its head or its tail rather than through it.
			const [fx, fz, rx, rz] = [Math.sin(h.yaw), Math.cos(h.yaw), Math.cos(h.yaw), -Math.sin(h.yaw)];
			const [dx, dz] = [foe.at.x - h.x, foe.at.z - h.z];
			const [across, along] = [dx * rx + dz * rz, dx * fx + dz * fz];
			if (a.leg === null) [a.end, a.leg] = [along >= 0 ? 1 : -1, 0];
			// A leg once ended stays so: chosen anew each frame, two whose ways begin on opposite sides would hold them where they stand.
			if (across >= STEPS / 2) a.leg = 2;
			else if (a.leg === 0 && along * a.end >= ROUNDS - 0.2) a.leg = 1;
			const aside = a.leg ? STEPS : Math.min(across, -STEPS);
			const goal = a.leg === 2 ? side : new Vector3(h.x + fx * a.end * ROUNDS + rx * aside, 0, h.z + fz * a.end * ROUNDS + rz * aside);
			const way = goal.clone().sub(foe.at).setY(0);
			const far = way.length();
			if (far > ENDS || a.leg !== 2) {
				const to = Rider[e] ? null : (game.route?.(foe, dt, foe.at, goal) ?? null);
				if (a.leg !== 2 && far < (to || Rider[e] ? ENDS : AS_NEAR)) a.leg = a.leg ? 2 : 1;
				return foe.walk(to ?? way.normalize(), Math.min(4, 1.5 + far));
			}
			Object.assign(a, { step: 'on', t: 0 });
		}
		// The template's mount, facing the horse's side from its right stirrup; getting down is the same, backward.
		const long = game.figures.clip('mount').duration;
		const facing = h.yaw - Math.PI / 2;
		if (a.step === 'on') {
			a.t = Math.min(1, a.t + dt / long);
			foe.seat = { hips: saddle, yaw: facing, much: 0, climb: a.t, base: side, horse: s.root };
			if (a.t >= 1) a.step = 'ride';
		} else if (a.step === 'ride') {
			foe.seat = { hips: saddle, yaw: h.yaw, much: 1, feet, horse: s.root };
			s.held = reined(s, foe.free);
			const [l, r] = foe.free.length === 1 ? (foe.free[0] === 'l' ? [s.held[0], null] : [null, s.held[1]]) : [s.held[0], s.held[1]];
			if (foe.free.length) foe.reins(l, r);
		}
		else {
			a.t = Math.min(1, a.t + dt / long);
			foe.seat = { hips: saddle, yaw: facing, much: 0, climb: 1 - a.t, base: side, horse: s.root };
			if (a.t >= 1) return alight(e, a);
		}
		Bulk[e].under = true;
	}

	/** Where an ally's hands hold the reins: up over the withers, the inside one drawn back into a turn, giving with the stride; in one fist if only one is free. */
	function reined(s: Shown, free: ('l' | 'r')[]): [Vector3, Vector3] {
		const h = s.horse;
		const ahead = new Vector3(Math.sin(h.yaw), 0, Math.cos(h.yaw));
		const right = new Vector3(Math.cos(h.yaw), 0, -Math.sin(h.yaw));
		const ends = s.reins!.map((b) => b.getWorldPosition(new Vector3()));
		const pull = Math.max(-1, Math.min(1, s.spin / PULLS.full));
		const act = s.acts[s.playing];
		const stride = s.playing === 'Canter' || s.playing === 'Gallop' ? Math.sin((act.time / act.getClip().duration) * Math.PI * 2) * PULLS.gives : 0;
		ends.forEach((e, i) => {
			const inside = i ? pull : -pull;
			e.addScaledVector(ahead, GRIP.ahead + stride - PULLS.back * Math.max(0, inside)).addScaledVector(right, (i ? 1 : -1) * PULLS.out * Math.max(0, inside)).y += GRIP.above - 0.12 - PULLS.up * Math.max(0, inside);
		});
		if (free.length === 1) {
			const one = ends[0].clone().lerp(ends[1], 0.5).addScaledVector(right, free[0] === 'r' ? ONE : -ONE);
			ends.forEach((e) => e.copy(one));
		}
		return ends as [Vector3, Vector3];
	}

	return (dt) => {
		if (!herd.length) {
			if (!loading) void load().catch((e) => console.warn('no horses', e));
			loading = true;
			return;
		}
		const speed = first ? 0 : Math.hypot(feet.x - last.x, feet.z - last.z) / (dt || 1);
		last.set(feet.x, 0, feet.z);
		first = false;
		ticks++;
		view.look(toured(game));
		const threat = { x: feet.x, z: feet.z, speed };
		const kept = game.pack.kept;
		let tame: (Shown & { own: number }) | null = null;
		let near = REACH;
		let [shown, nearest] = [null as Horse | null, SHOWS];
		for (const s of herd) {
			const own = s.horse.own;
			if (own === undefined) continue;
			stock(kept, own);
			const saddled = wears(kept, own, 'saddle');
			for (const o of s.tack) o.visible = saddled;
			// The nearest of the party's own is the one to get on, or to open the bag of.
			const far = Math.hypot(s.horse.x - feet.x, s.horse.z - feet.z);
			if (far < near && owns(kept, own)) [tame, near] = [{ ...s, own }, far];
			if (far < nearest && owns(kept, own) && s.horse.down === undefined) [shown, nearest] = [s.horse, far];
		}
		// A horse that dies throws whoever rides it.
		const thrown = riding?.s.horse.down !== undefined;
		if (game.mounts || thrown) {
			game.mounts = false;
			// Climbing on, or going faster than a walk, it is stopped first: the rider gets down where it stands.
			if (riding && !thrown && (riding.on < 1 || Math.abs(riding.r.speed) > STOPS)) riding.leaves = true;
			else if (riding && riding.off === null) {
				const h = riding.s.horse;
				// They get down on its right, where the clip has them, if there is room.
				riding.land.copy(offside(h, ASIDE));
				footing.collide(riding.land, 0.3);
				riding.land.y = ground(riding.land) + EYE;
				riding.off = thrown ? 1 : 0;
			} else if (!riding && game.steed && tame) riding = { s: herd.find((s) => s.e === tame!.e)!, r: mounted(tame.horse.yaw), on: 0, off: null, leaves: false, stood: new Vector3(feet.x, feet.y + EYE, feet.z), land: new Vector3() };
		}
		if (riding) {
			const long = game.figures.clip('mount').duration;
			if (riding.off !== null) riding.off += dt / long;
			else riding.on = thrown ? 1 : Math.min(1, riding.on + dt / long);
			if (riding.on >= 1 && riding.leaves && Math.abs(riding.r.speed) <= STOPS) [riding.leaves, game.mounts] = [false, true];
		}
		if (riding && riding.off !== null && riding.off >= 1) {
			const { s, land } = riding;
			const h = s.horse;
			[feet.x, feet.z, feet.y] = [land.x, land.z, land.y - EYE];
			const post = leave(h, h);
			Object.assign(h, { gait: 'Idle', to: null, until: h.clock + 6, post });
			if (post === h.stall) pack.news.push(words('news.horse_tied'));
			riding = null;
			game.rides = null;
		}
		const beside = game.outside ? tame : null;
		const of = riding?.s.horse ?? (game.outside ? shown : null);
		game.horse = of && { health: of.health, most: HEALTH, mood: mood(of), wind: riding ? riding.r.wind : null };
		game.steed = !riding && !!beside && beside.horse.down === undefined;
		game.saddle = riding ? { horse: riding.s.horse.own!, e: riding.s.e, mood: mood(riding.s.horse) } : beside && { horse: beside.own, e: beside.e, mood: mood(beside.horse) };
		if (riding && !game.outside) [riding, game.rides] = [null, null];
		board(dt, kept);
		saddle();
		let [sx, sz] = [0, 0];
		for (const s of herd) {
			const h = s.horse;
			if (h.own !== undefined && h.down !== undefined && !s.fell && h.down < 1 && owns(kept, h.own)) pack.news.push(words('news.horse_dead'));
			s.fell = h.down !== undefined;
			if (h.sent) {
				if (h.own !== undefined) anew(s);
				s.bulk.at.set(h.sent.x, ground(h.sent), h.sent.z);
				Object.assign(h, { post: h.sent, to: null, gait: 'Idle', sent: undefined });
			}
			// What it was pushed by since; the dead lie where they fell.
			if (h.down === undefined) [h.x, h.z] = [s.bulk.at.x, s.bulk.at.z];
			if (riding?.s === s) {
				const r = riding.r;
				r.walks = game.walks;
				const seated = riding.on >= 1 && riding.off === null && !riding.leaves;
				const steer = seated ? held('KeyD', 'ArrowRight') - held('KeyA', 'ArrowLeft') : 0;
				const turned = ride(r, dt, seated ? { ahead: held('KeyW', 'ArrowUp') - held('KeyS', 'ArrowDown'), spurs: spurs(h, !!held('ShiftLeft', 'ShiftRight')), looks: me.yaw + Math.PI, steer, most: fastest(h, r.yaw + (r.speed < 0 ? Math.PI : 0)) } : { ahead: 0, spurs: false, looks: r.yaw });
				// Steered round, the view goes round with it.
				if (steer) me.yaw += turned;
				if (seated) {
					const off = Math.atan2(Math.sin(me.yaw - r.yaw - Math.PI), Math.cos(me.yaw - r.yaw - Math.PI));
					if (Math.abs(off) > LOOKS) me.yaw -= off - Math.sign(off) * LOOKS;
				}
				goes(h, r, dt);
			} else if (carries(s)) follow(s, carries(s)!, dt, rides(s));
			else graze(h, dt, middle, threat, random);
			fare(h, dt, riding?.s === s || carries(s)?.step === 'ride' ? h.gait : null);
			// One that has not moved is where it was found to have room, unless a gate shuts on it.
			if (h.x !== s.clear.x || h.z !== s.clear.z || (ticks + s.e) % RECHECKS === 0) {
				at.set(h.x, 0, h.z);
				footing.collide(at, GIRTH);
				unhoused(at, GIRTH);
				[h.x, h.z] = [at.x, at.z];
				[s.clear.x, s.clear.z] = [h.x, h.z];
			}
			Object.assign(s.bulk, { yaw: h.yaw, under: riding?.s === s });
			s.bulk.at.set(h.x, ground(h), h.z);
			if (!h.tame) [sx, sz] = [sx + h.x / HERD, sz + h.z / HERD];
			const away = Math.hypot(h.x - feet.x, h.z - feet.z);
			// Past where its shadow is drawn, one that is not looked at is left as it stands, but for a rider's, and one that is hurt, for the arrows in it.
			const casts = away < ABOUT + 4;
			const wanted = casts || !s.drawn || riding?.s === s || !!carries(s) || Bleeds[s.e]?.coat.load > 0;
			const returns = !s.root.visible;
			show(s.root, away < SEEN && (wanted || view.has(at.set(h.x, s.bulk.at.y + BELLY, h.z), WHOLE + away * TURNED)), true);
			s.drawn ||= s.root.visible;
			if (casts !== s.casts) {
				// Only the sun's map draws by its own material: a torch's warped map lets its thin legs shade themselves, and flicker as they move.
				s.root.traverse((o) => (o as SkinnedMesh).isSkinnedMesh && o.layers[casts ? 'enable' : 'disable'](CUTS));
				s.casts = casts;
			}
			const spun = Math.atan2(Math.sin(h.yaw - s.was), Math.cos(h.yaw - s.was)) / (dt || 1);
			s.spin += (spun - s.spin) * (1 - Math.exp(-dt * 8));
			s.was = h.yaw;
			// A rider sits by the model, seen or not.
			if (!s.root.visible && !carries(s)) continue;
			// Turned where it stands, it steps round rather than spinning on still feet.
			const pivots = h.gait === 'Idle' && Math.abs(s.spin) > PIVOTS;
			// A loose one held back by a slope goes at the gait of the speed it has.
			const loose = riding?.s !== s && !carries(s) && h.to ? h.speed : undefined;
			const slowed = loose !== undefined && loose < PACE[h.gait] * 0.75;
			const paced: Gait = slowed ? (loose > PACE.Trot * 1.5 ? 'Canter' : loose > PACE.Walk * 1.2 ? 'Trot' : 'Walk') : h.gait;
			const shown: Gait = pivots ? 'Walk' : paced;
			if (shown !== s.playing) {
				const next = s.acts[shown].reset().play();
				if (returns) s.acts[s.playing].stop();
				else s.acts[s.playing].crossFadeTo(next, BLENDS, false);
				s.playing = shown;
			}
			if (pivots) s.acts.Walk.timeScale = Math.min(1.2, Math.max(0.6, Math.abs(s.spin) / STEPS_ROUND));
			else if (paced in STRIDES) {
				const pace = riding?.s === s ? riding.r.speed : (carries(s)?.r.speed ?? (slowed ? loose : PACE[h.gait]));
				const quick = Math.abs(pace) / STRIDES[paced as keyof typeof STRIDES];
				s.acts[paced].timeScale = Math.sign(pace || 1) * Math.max(0.6, Math.min(QUICKEST, quick));
			}
			s.owed += dt;
			if ((h.down ?? 0) < FALLS && (away < NEAR || returns || riding?.s === s || (ticks + herd.indexOf(s)) % 4 === 0)) {
				s.mixer.update(s.owed);
				s.owed = 0;
			}
			// It stands on the ground under its feet, leaning with the slope between them.
			const [fx, fz] = [Math.sin(h.yaw) * LONG, Math.cos(h.yaw) * LONG];
			const [front, back] = [ground({ x: h.x + fx, z: h.z + fz }), ground({ x: h.x - fx, z: h.z - fz })];
			s.root.position.set(h.x, Math.min(front, back) + Math.abs(front - back) * 0.5 - 0.02, h.z);
			const lean = riding?.s === s ? riding.r.lean : 0;
			const fell = h.down === undefined ? 0 : Math.min(1, h.down / FALLS) ** 2 * LIES;
			s.root.rotation.set(-Math.atan2(front - back, LONG * 2), h.yaw, -lean - fell, 'YXZ');
			if (fell) {
				// What takes up room lies on its side with it.
				s.root.updateMatrixWorld(true);
				const side = s.root.localToWorld(at.set(0, BELLY, 0));
				s.bulk.at.set(side.x, s.bulk.at.y, side.z);
				s.bulk.weight = 1e6;
			}
			if (riding?.s === s && s.back) {
				// The rider sits on its back as it moves under them.
				s.root.updateMatrixWorld(true);
				s.back.getWorldPosition(eye);
				const seat = eye.clone().setY(eye.y + SADDLE);
				eye.y += SEAT;
				feet.y = ground(eye);
				const stirrups: [Vector3, Vector3] = s.stirrups ? [s.stirrups[0].getWorldPosition(new Vector3()), s.stirrups[1].getWorldPosition(new Vector3())] : [seat.clone(), seat.clone()];
				const ahead = new Vector3(Math.sin(h.yaw), 0, Math.cos(h.yaw));
				const held = settled(riding);
				// The reins are drawn up to where the rider's hands hold them.
				// A torch keeps its hand, and a sword its own unless the torch has the other.
				// The bow is in the left hand, and a torch with it in the right.
				const grip = pack.bow ? (pack.torch ? 'left' : 'right') : pack.torch ? 'right' : pack.sword !== null && !game.shield.sheathed ? 'left' : 'both';
				const ends = (s.reins ?? [null, null]).map((b) => (b ? b.getWorldPosition(new Vector3()) : seat.clone()));
				if (grip !== 'both') {
					// Held in one fist, the two come together a little to that hand's side.
					const one = ends[0].clone().lerp(ends[1], 0.5).addScaledVector(new Vector3(Math.cos(h.yaw), 0, -Math.sin(h.yaw)), grip === 'right' ? ONE : -ONE);
					ends.forEach((e) => e.lerp(one, held));
				}
				const reins = ends.map((at) => {
					at.addScaledVector(ahead, GRIP.ahead * held).y += GRIP.above * held;
					return at;
				}) as [Vector3, Vector3];
				let climb: Seat['climb'];
				if (riding.on < 1 || riding.off !== null) {
					// The player climbs as an ally does, from where they stood to the foot of the climb at its start.
					const t = riding.off === null ? riding.on : 1 - riding.off;
					const from = (riding.off === null ? riding.stood : riding.land).clone();
					from.y -= EYE;
					const base = from.lerp(offside(h, STEPS), smooth(t / STANDS));
					climb = { t, base, yaw: h.yaw - Math.PI / 2 };
				}
				game.rides = { eye: eye.clone(), seat, stirrups, reins, held, grip, yaw: h.yaw, lean, climb };
			}
			if (s.jaw && s.ropes.length && s.tack.some((t) => t.visible) && away < NEAR) {
				// The reins hang from the bit to the saddle, or to the hands that hold them.
				s.root.updateMatrixWorld(true);
				const ridden = riding?.s === s && game.rides;
				const hands = ridden ? ridden.reins : carries(s)?.step === 'ride' ? s.held : null;
				const tubes: Tube[] = s.spine.flatMap((bones, c) => {
					const chain = LIES_OVER[c];
					if (bones.length !== chain.length) return [];
					const down = bones.map((b) => b.getWorldPosition(new Vector3()));
					return down.slice(1).map((b, k) => ({ a: down[k], b, ra: chain[k][1], rb: chain[k + 1][1] }));
				});
				const hang = (held: [Vector3, Vector3] | null) =>
					s.ropes.forEach(({ rope, bit, links }, i) => {
						const from = s.jaw!.localToWorld(bit.clone());
						const to = held ? held[i] : s.reins![i].getWorldPosition(new Vector3());
						// Let go, they hang from the saddle and lengthen as its head goes down to graze, rather than stretch.
						const gap = from.distanceTo(to);
						rope.update(dt, from, to, ground, held ? gap * HELD : Math.max(rope.rest, gap * LOOSE), tubes);
						links.forEach((b, k) => b.position.copy(s.root.worldToLocal(at.copy(rope.at[k]))));
					});
				// The player's are hung once their hands are posed, into their fists.
				if (ridden) ridden.hang = hang;
				else hang(hands);
			}
		}
		for (const [e, a] of aboard) seat(e, a, dt);
		// The herd keeps where it ran to, and drifts home again.
		const herding = 1 - Math.exp(-dt * 0.02);
		[middle.x, middle.z] = [middle.x + (sx - middle.x) * herding * 4, middle.z + (sz - middle.z) * herding * 4];
		[middle.x, middle.z] = [middle.x + (home.x - middle.x) * herding, middle.z + (home.z - middle.z) * herding];
	};
}
