import { Hunts as Bounties } from './bounty';
import { createWorld, query } from 'bitecs';
import type { Horse, mood } from './horse';
import { Rage } from './rage';
import { quiver } from './tips';
import type { Loan } from './systems/horses';
import { BufferGeometry, Mesh, SkinnedMesh, Vector2, Vector3, type Object3D, type Texture } from 'three';
import { Arm, GRIPPING } from './arms';
import { Arrows } from './arrows';
import { SEAMS, type Left } from './beast';
import { Bearing } from './bearing';
import { Boons } from './boons';
import { breath } from './breath';
import { Coat, Spray, Stains } from './blood';
import { Brands, type Glow } from './brands';
import { Archer } from './bow';
import { Burning } from './burn';
import type { Blot } from './blots';
import { Bones, plan } from './bones';
import { MORNING } from './clock';
import type { Trade } from './craft';
import type { Wrought } from './smithing';
import { CELL, type Spot } from './dungeon';
import { eyed } from './eyed';
import { Ferns } from './ferns';
import type { Blaze } from './wary';
import type { Figures, Kind } from './figures';
import { fire } from './fire';
import type { Leaf } from './doorways';
import { FOLK, type Fear, type Hurt, type Post, type Rider as Rides, type Villager, type Walk } from './folk';
import type { Blade, Foe } from './foe';
import type { Find } from './forage';
import type { Fray } from './fray';
import { Ossuary, aired, type Rising } from './heap';
import { Tapers } from './inn';
import { STRING } from './kite';
import { inks } from './gear';
import { Gore } from './gore';
import { Life } from './health';
import type { Dodge } from './roll';
import { SPELLS, type Spell } from './sorcery';
import { Store } from './store';
import { cold } from './hilt';
import { FRIENDS, STRANGERS, seeming, stranger, type Seeming } from './looks';
import { Drops } from './loot';
import type { Talk } from './keeper';
import { Legs, type Seat } from './legs';
import { Lying } from './lying';
import type { Limb } from './limbs';
import { Guard } from './guard';
import { Hands } from './moves';
import type { Open } from './bookpage';
import { dress } from './menu';
import { quick } from './quick';
import { Rod } from './staff';
import { ARROW, BOW, Pack, type Ref, type Tip } from './pack';
import type { Place } from './place';
import { Polaroids } from './polaroid';
import { surface } from './psx';
import { exhibit } from './painting';
import type { Husk } from './hound';
import type { RaisedWolf } from './spells/raised-wolf';
import type { Wolf } from './wolf';
import { page, relief, seats, type Stones, type Struck as Strikes } from './room';
import { npcdb } from './rows';
import { anatomy } from './cuts';
import { flesh, marrow, type Piece, type Remains } from './sever';
import { ghost, type Light } from './shadow';
import type { Herd } from './online/herd';
import { fit, owned, SHARED, type Save } from './save';
import { paused, Picker } from './screens';
import { Soaked } from './soak';
import { Shards } from './shards';
import type { Stage } from './stage';
import type { Target } from './target';
import { CHOKE, EDGE, HANDLE, SLANT, sword, swordPage } from './sword';
import { style } from './swing';
import type { Offer } from './systems/fixtures';
import type { Entrance } from './systems/rival';
import type { Spears } from './spears';
import type { Made } from './systems/foes';
import type { Cage } from './online/cage';
import type { Foes } from './online/foes';
import type { Lodes } from './online/veins';
import type { Haunts } from './haunts';
import type { Dropped } from './systems/sword';
import { inHand } from './systems/torch';
import { EYE, Walker, type Footing } from './walker';
import { Chambers } from './chambers';
import type { Prop } from './props';
import { GATES } from './valley';
import type { Laid } from './grid';
import type { Lens, Pins } from './map';
import { Trod } from './trod';
import { Walked } from './walked';
import { Warren } from './warren';
import { Wreck } from './wreck';
import type { Arbiter } from './claims';
import type { Barter } from './online/barter';
import type { Ledger } from './ledger';
import type { Other } from './trade';
import { Skills } from './skill';
import { words } from './words';

const OWN = npcdb.wayfarer.stats;

/** Components: each holds its part of an entity, by the entity's number. */
export const Enemy: Foe[] = [];
export const Body: Remains[] = [];
/** Whatever can be struck: everyone in Enemy, and what is not shaped as they are. */
export const Struck: Target[] = [];
/** Whom each fights for; the player is on the allies'. */
export const Side: ('foe' | 'ally')[] = [];
/** Where each is. The valley's own coordinates overlap the dungeon's, whose floors lie side by side in one. */
export const In: ('dungeon' | 'valley')[] = [];
/** A foe that goes after the player through a doorway, until it is through. */
export const Hunts: true[] = [];
/** What the dead had on them, once someone has looked. */
export const Carries: Pack[] = [];
/** Who lives in the valley: where they are, where they are to be and which house they are in, their way there, how far they have sat down, 0 to 1, and how long their body has not moved for, in seconds. */
export const Folk: { who: Villager; at: Spot; to: Post; house?: number; walk: Walk | null; down: number; owed: number; fear?: Fear; hurt?: Hurt }[] = [];
/** Whose side a body is on. */
export const sideOf = (e: number): 'foe' | 'ally' | 'folk' => Side[e] ?? 'folk';
/** Whoever rides a horse that is not the party's. */
export const Rider: Rides[] = [];
/** What arrows stick in that is not shaped as people are: the bones they hold to, how high off the ground it is hit, in metres, and what a wound does. */
export const Hide: { bones: Object3D[]; low: number; high: number; dead(): boolean; hurt(harm: number, way: Vector3): void; within?(at: Vector3): Object3D | null }[] = [];
/** The blood on a skin that is not shaped as people are, and the skin. */
export const Bleeds: { coat: Coat; skin: Mesh }[] = [];
/** What the compass shows wherever it is, out to how far, in metres: the player's own horse. */
export const Mark: { kind: 'mount'; far: number }[] = [];
/** What takes up room on the floor: where it stands, how wide it is, how far it reaches ahead and behind along `yaw`, and how hard it is to move beside others. `under` is what the player sits on, `gives` another player, who steps aside when walked into. */
export const Bulk: { at: Vector3; r: number; weight: number; long?: number; yaw?: number; under?: boolean; gives?: boolean }[] = [];

/** Runs once a frame. What only it needs, it keeps to itself. */
export type System = (dt: number, now: number) => void;

/** Where something goes through a doorway, which place that leads to, where a point is there and back, and how a way turns. */
export interface Doorway {
	at: Vector3;
	to: (typeof In)[number];
	there: (at: Vector3) => Vector3;
	back: (at: Vector3) => Vector3;
	turns: (way: Vector3) => Vector3;
}

export interface Lies {
	arrows: Arrows;
	brands: Brands;
	dropped: Dropped[];
	drops: Drops;
	/** What of a save lies where no floor is known yet. */
	lain?: () => Save['drops'];
	/** Lays more there, once the floors where it is to lie are known. */
	relays?: (all: Save['drops']) => void;
	ground: Footing;
	/** What blood flies through there and lands on, what of it lies there, and what has come off bodies. */
	struck: Strikes;
	spray: Spray;
	stains: Stains;
	gore: Gore;
}

/** What systems share. */
export type Game = Awaited<ReturnType<typeof create>>;

/** How far about a heap that was struck its bones lie, in metres. */
const SCATTER = 1.6;
/** How many arrows the player starts with. */
const QUIVER = 20;

/** Everything in the game, made in steps with a breath between them, as the title is in use meanwhile. */
export async function create(stage: Stage, figures: Figures, stones: Stones, seed: number, lair = false, save: Save | null = null) {
	const { camera, world, near } = stage;
	const walls = page(stones);
	exhibit(walls);
	const warren = new Warren(seed, seats(stones, CELL * 2), lair);
	await breath();
	const { save: resumes, moved } = save ? fit(save, warren) : { save: null, moved: false };
	if (resumes) warren.restore(resumes.warren, resumes.altar ?? resumes.at);
	const { footing: ground } = warren;
	const start = resumes?.at ?? warren.start;
	const sunk = relief(stones);
	const stuff = surface({ map: walls, relief: sunk });
	const { skin: grey, body: remains } = figures.shapes.skeleton;
	const bleached = aired(grey, remains, figures.body.skeleton);
	const dead = new Ossuary(remains, figures.body.skeleton, figures.body.bindMatrix, surface({ map: bleached, smooth: true, cut: true }));
	await breath();
	const wrought = surface({ map: walls, relief: sunk, wrought: true });
	const chambers = new Chambers(warren, stuff, fire(), dead, wrought, new Ferns(surface({ map: walls, relief: sunk, burns: true })));
	await breath();
	chambers.update(start, Infinity);
	await breath();
	const shards = new Shards(walls);
	const wreck = new Wreck(ground, stuff, surface({ map: walls, relief: sunk, wrought: { flame: 1, size: 1 } }));
	const stains = new Stains(chambers.skin, sunk);
	const soot = new Stains(chambers.skin, sunk, true);
	const thrown: Rising[] = [];
	const soaked = new Soaked(
		(blood) => surface({ map: bleached, smooth: true, cut: true, blood }),
		(at) => [...chambers.lying(at, 1).map((mesh) => ({ mesh, at: mesh.position, wide: mesh.geometry.boundingSphere?.radius ?? 0.3 })), ...thrown.map(({ mesh, at }) => ({ mesh, at, wide: SCATTER }))],
	);
	chambers.worn = (id) => soaked.look(id);
	const spray = new Spray(ground.struck, stains, (at, way, size) => soaked.land(at, way, size));
	world.add(chambers.group, shards.mesh, wreck.mesh, wreck.stubs.group, stains.mesh, soot.mesh, spray.mesh);

	/** The player's hands and the body they look down at are one skin, so one coat. */
	const mine = new Coat();
	const legs = new Legs(figures.copy(['legs', 'arms'], mine), figures.clip);
	const shade = ghost(figures.outline, legs.figure);
	world.add(legs.figure, shade);
	const own = figures.copy('arms', mine, camera.matrixWorld);
	// The character faces +Z and the camera -Z; its eyes go where the camera is.
	own.rotation.y = Math.PI;
	own.position.set(0, -EYE, 0.02);
	near.add(own);
	const hands = new Hands(new Arm(own, 'l'), new Arm(own, 'r', GRIPPING));
	const steel = new Coat(128, 128, 2.5e-4);
	const blade = new Mesh(sword(), surface({ map: swordPage(), smooth: true, shine: 1.4, place: camera.matrixWorld, blood: steel, heats: true }));
	hands.right.hold(blade, HANDLE, SLANT);
	blade.position.y = -CHOKE;
	// Before the leaf of a door that hides the other hand.
	blade.renderOrder = -2;
	/** The staff, where the sword would be. */
	const rod = new Rod('ash-staff', surface({ map: inks(), smooth: true, shine: 0.3, place: camera.matrixWorld }));
	rod.group.position.copy(blade.position);
	rod.wood.renderOrder = -2;
	rod.wood.frustumCulled = false;
	blade.parent!.add(rod.group);
	const bearing = new Bearing(own, legs.figure, blade);
	/** Puts what the pack has on onto the body looked down at and the hands. */
	const outfit = (worn: readonly string[]) => {
		figures.dress(legs.figure, worn, mine);
		figures.dress(own, worn, mine, camera.matrixWorld);
	};
	world.add(bearing.sword);

	const roams = fire(undefined, true);
	const brands = new Brands(world, ground, { stick: wrought, fire: roams }, bearing.held);
	const lone = brands.figure();
	lone.position.y = -9;
	world.add(lone);

	const { beast } = figures;
	const { skeleton: rig } = figures.body;
	/** One kind's body, cut once here and the same for all of them, and what a cut shows of its inside. */
	const made = (kind: Kind, inside: Texture) => {
		const { body, outline, skin } = figures.shapes[kind];
		return { body: anatomy(body, rig), outline: anatomy(outline, rig), skin, inside: surface({ map: inside, smooth: true }) };
	};
	const dry = marrow();
	await breath();
	const bandit = made('bandit', flesh());
	await breath();
	const kinds = { bandit, skeleton: made('skeleton', dry) };
	await breath();
	/** How each of the village looks, and the few looks that strangers and friends share. */
	const looks = new Map<string, Seeming>();
	const friend = { ...bandit, skin: figures.ally };
	for (const [id, of, look] of [
		...FOLK.map((f) => [f.id, bandit, f.look] as const),
		...Array.from({ length: STRANGERS }, (_, n) => [`stranger ${n}`, bandit, stranger(n)] as const),
		...Array.from({ length: FRIENDS }, (_, n) => [`friend ${n}`, friend, stranger(STRANGERS + n)] as const),
	]) {
		looks.set(id, seeming(of, look, figures.roots(look)));
		await breath();
	}
	const hulk = anatomy(beast.body.geometry, beast.body.skeleton, SEAMS);
	await breath();
	const bones = new Bones(world, ground);
	// Worked out and compiled now, or the first bone to fly would stop the game.
	plan({ anatomy: hulk, body: beast.body });
	const bare = new SkinnedMesh(figures.shapes.skeleton.body);
	bare.bind(rig, figures.body.bindMatrix);
	plan({ anatomy: kinds.skeleton.body, body: bare });
	await breath();
	const wet = new Coat();
	const few = new Mesh(dead.litter[0], surface({ map: bleached, smooth: true, cut: true, blood: wet }));
	few.position.y = -9;
	few.visible = false;
	const early = new Mesh(new BufferGeometry().copy(blade.geometry), bones.look(kinds.skeleton.skin));
	early.frustumCulled = early.visible = false;
	const stirs = dead.raise(0, new Vector3(0, -9, 0), 0, figures.body).mesh;
	stirs.visible = false;
	world.add(early, stirs, few);
	const game = {
		ecs: createWorld(),
		seed,
		/** The save this game goes on from, what each system adds to the next one, and which slot that goes in, if any. */
		resumes,
		aside: resumes?.aside,
		keeps: [] as ((save: Save) => void)[],
		slot: null as number | null,
		/** What the player calls whoever they play. */
		called: undefined as string | undefined,
		/** What is shown while nobody plays. */
		rest: new Picker(paused()),
		stage,
		figures,
		looks,
		/** How everyone fights. */
		fights: style(figures.clip),
		warren,
		walls,
		stuff,
		ground: ground as Footing,
		struck: ground.struck as Strikes,
		chambers,
		shards,
		wreck,
		stains,
		/** What fire has left black. */
		soot,
		spray,
		gore: new Gore(world, spray, ground),
		bones,
		dead,
		/** The heaps that are getting up, by their ids, and those that were struck and thrown about. */
		rising: new Map<string, { made: Made; heap: Rising; side?: 'ally' }>(),
		thrown,
		/** The blood on bones that lie about. */
		soaked,
		/** How much blood the dead have been given to drink, by who they are, and the bodies that are no longer to lie there. */
		fed: new Map<string, number>(),
		claims: [] as number[],
		/** What those have on them who are hauled up and stand nowhere yet. */
		hauled: new Set<Pack>(),
		kinds,
		beast: { body: hulk, outline: anatomy(beast.outline.geometry, beast.body.skeleton, SEAMS), inside: surface({ map: dry, smooth: true }) },
		/** What has become of those that lie in the halls, by the hall. */
		lairs: new Map<string, Left>(resumes?.lairs),
		mine,
		legs,
		own,
		outfit,
		hands,
		steel,
		blade,
		rod,
		bearing,
		/** What of the player is in the room, and goes where they go. */
		self: [legs.figure, shade, bearing.sword] as Object3D[],
		feet: new Walker(start.x, start.z, ground),
		me: { yaw: resumes?.yaw ?? warren.outlook, pitch: 0 },
		keys: new Set<string>(),
		arrows: new Arrows(surface({ map: inks(), smooth: true, shine: 0.25 }), ground),
		/** The bow: how far it is drawn, whether it is asked to be, has just been or is to be let down, and the arm that holds it out. */
		aims: { archer: new Archer(), held: false, fresh: false, lets: false, reach: null as Hands['touch'] },
		life: new Life(),
		/** What helps the player for a while of what they ate and drank, and what ails them. */
		boons: new Boons(),
		/** The inn's candles, which the innkeeper sees to. */
		tapers: new Tapers(),
		/** How far the player's eyes have gone over from the night to a room lit by them, 0 to 1. */
		homely: 0,
		/** Spent running and jumping, and given back by rest and food. */
		energy: new Store(OWN.max_ep, OWN.ep_regen, 1),
		mana: new Store(OWN.max_mp, OWN.mp_regen, 0),
		/** What has been let fall. */
		drops: new Drops(ground),
		/** Whether the player has just spoken to the clerk of a lift or one of the village, or left them, which answer they gave, and what is said. */
		desk: { asks: false, answers: null as number | null, talk: null as Talk | null, /** Whoever has just caught the player at their pocket, by number. */ caught: null as number | null },
		/** The same with an ally. */
		speaks: { asks: false, answers: null as number | null, talk: null as Talk | null },
		/** The same with an altar of the dungeon, and whether it is to take the player out. */
		altar: { asks: false, answers: null as number | null, talk: null as Talk | null, opens: false, /** Seconds since the last blow that was told of, or hurt. */ fought: Infinity },
		/** What of it the zone holds, for all who are near. */
		lying: null! as Lying,
		/** What the player carries and wears. */
		pack: new Pack(resumes?.kept),
		/** Where the pointer is while the pack is open, in the picture's pixels, or null while it is shut. All else stands still while it is open. `ware` is what of a shop's the button is down on. */
		menu: null as { x: number; y: number; with?: Other; ware?: Laid; /** Whether one after another is being laid out of the hand. */ lays?: boolean } | null,
		/** What the map is held over while it is open. All else stands still then too. */
		map: null as Lens | null,
		/** The book of spells and professions, the same. */
		book: null as Open | null,
		/** The places of the valley that had to be found and were, by their ids, and what has been seen of the dungeon. */
		found: new Set<string>(resumes?.chart?.found),
		walked: new Walked(resumes?.chart?.walked),
		/** What has been seen of the land outside, and where the player has put pins in the map. */
		trod: new Trod(resumes?.chart?.land),
		pins: { ...resumes?.chart?.pins } as Pins,
		/** Which picture out of the pack is being looked at. */
		photo: null as { of: Ref; print: number } | null,
		polaroids: new Polaroids(),
		blocking: false,
		/** Whether someone is playing. Until then nobody comes for them. */
		awake: false,
		/** Whether the player has gone from one level to another this frame. Where anything was before is then no guide to how fast it goes. */
		crossed: false,
		/** The door the player has just asked to move by hand. */
		asked: null as Prop | null,
		/** The fixture they have just asked to work, and whether it can be from where they are. */
		works: null as Offer | null,
		/** The altar the player has just prayed at. */
		prays: null as Prop | null,
		/** The altar a way to the soul realm is to open by. */
		calls: null as Prop | null,
		/** The soul realm: whether the player is there, has just spoken or answered, what they could do, and what is said. */
		realm: { in: false, asks: false, answers: null as number | null, prompts: [] as [key: string, what: string][], talk: null as Talk | null },
		/** Whether the player is out in the valley, and has just prayed there. */
		outside: false,
		/** How many hours have gone by since the first midnight. */
		hours: resumes?.hours ?? MORNING,
		/** Which way the wind blows over the valley, how hard, 0 to 1, how fast that is each way, in metres a second, and how far the air has gone, in metres. */
		wind: { way: new Vector2(1, 0), strength: 0.5, blows: new Vector2(), drift: new Vector2() },
		/** The kite the player flies, if any. */
		flies: null as Ref | null,
		/** How much string they would have out, in metres. */
		string: STRING,
		kneels: false,
		/** What lies about in each place, and what it lies on. All of these beside it are those of the place the player is in. */
		lies: {} as Record<(typeof In)[number], Lies>,
		/** Whether the player has just asked to take what lies before them, or to throw what they carry. */
		takes: false,
		/** Whether the player has just asked to take a torch, put one up or throw it; whether they need the hand it is in for a bow; how much of the light of the one in hand there is, 0 to 1, and where; how far it is up; and whether its light comes or goes at once. Then whether the player has asked to put it away, and what is seen of it. */
		torch: { asked: false, drops: false, lit: 0, at: new Vector3(), out: 0, snaps: false, stows: false, held: inHand(walls, camera) },
		/** Whether the shield is up and free, the torch is still in the hand that is to have it, and the sword is at the hip meanwhile; whether the right hand is at work on it; how much is left of the last blow it met, 0 to 1; and whether the player has just asked to shove with it, and how far that has got, 0 to 1, of how many seconds. */
		shield: { up: false, waits: false, sheathed: false, busy: false, struck: 0, asks: false, shove: null as { t: number; long: number; landed: boolean } | null },
		guard: new Guard(),
		/** The torches that are on no wall and not in the player's hand, and who is on fire. */
		brands,
		burning: new Burning(world, roams),
		/** All light that goes about this frame. */
		fires: [] as Glow[],
		/** Where fire has just burst, off what, and how far round it lights what grows. */
		blasts: [] as { at: Vector3; normal: Vector3; r: number }[],
		/** What spells are to leave on the ground where the player is. */
		blots: [] as Blot[],
		/** The spell that Q casts. */
		spell: SPELLS.find((s) => s === resumes?.spell) ?? (SPELLS[0] as Spell),
		/** Those at the number keys, and how much longer they are shown, in seconds. */
		quick: quick(resumes?.quick),
		choosing: 0,
		/** How long until one that rests can be cast again, in seconds. */
		rests: {} as Partial<Record<Spell, number>>,
		/** How far it has gathered in the hand, 0 to 1. */
		gathered: 0,
		/** What comes of fighting, and Bloodrage is paid with. */
		rage: new Rage(),
		/** What is on how many arrows of the quiver: they are shot first. */
		tipped: quiver(resumes?.tipped),
		/** Whom the cold slows, and for how much longer, in seconds. */
		numb: new Map<object, number>(),
		/** Has what is on a point or an edge tell on someone, by number, at a limb and coming that way. */
		taints: null as ((e: number, of: Tip, limb: Limb, at: Vector3, way: Vector3) => void) | null,
		/** Told of whom a blow of the player's sword lands on, and where, while a spell asks for it. */
		wounds: null as ((e: number, limb: Limb) => void) | null,
		/** What the player has raised to fight for them that is no person: its number, where it is, and what a blow does to it. */
		minions: [] as { e: number; at: Vector3; guards?: boolean; hurt(harm: number, way: Vector3): void }[],
		/** The wolves among them. */
		hounds: [] as RaisedWolf[],
		/** The player's golem: how much it has left of its health and of its time, 0 to 1, and what lets go of it. */
		golem: null as { at: Vector3; left(): number; stays(): number; falls(): void } | null,
		/** The dead wolves there are, and what takes one of them or makes another like it. Null until their model is there. */
		wolves: null as { scene: Object3D; dead(): Wolf[]; takes(wolf: Wolf): Husk; bears(coat: number, gone: number): Husk } | null,
		/** Whom the player looks at, by number. */
		sights: null as number | null,
		/** How far down the picture what is told at its top reaches, in pixels. */
		brow: 0,
		/** What burns on the floor and hurts whoever walks there. */
		blazes: [] as Blaze[],
		/** How long until the player feels the burn of a torch that hit them, in seconds. */
		scorch: null as number | null,
		/** How hot the sword in hand is, and whether it is held over a torch. */
		heat: cold(),
		heating: false,
		/** The swords on the floor, and whether the player has just asked to take one up. */
		dropped: [] as Dropped[],
		regains: false,
		/** The dead beast whose skin the player has just asked to take, by its entity. */
		flays: null as number | null,
		/** What the player carries in their left hand. */
		carries: null as Piece | null,
		/** Whether the player has just asked for what is in their wand. */
		flicks: false,
		/** Whether the player has just reached for a fire flask to throw. */
		flings: false,
		/** Whether the player has just asked to kick. */
		kick: false,
		/** Whether the player has just asked to roll, and the roll they are in: its way, the yaw of that, and how long it has gone on, in seconds. */
		dodges: false,
		rolls: null as { kind: Dodge; way: Vector3; yaw: number; t: number } | null,
		/** Where they were in the valley when the game was saved, while the floors there are yet to be known: that is still how high a save has them. */
		due: null as (Spot & { y?: number }) | null,
		/** Where the player is being walked instead of where they ask to go, in metres a second. */
		led: null as { x: number; z: number } | null,
		/** How much of their walk the player has, 0 to 1, and how far their knees have given, in metres. */
		pace: 1,
		sink: 0,
		/** How far ahead of their feet the player leans, in metres, and which way, in radians, if not where they look. */
		leans: 0,
		leansTo: null as number | null,
		/** Where the player's eyes are while they ride, and how far the horse leans them, in radians; null on foot. */
		rides: null as Seat | null,
		/** Whether the saddled horse is within reach, and whether the player has just asked to get on or off it. */
		steed: false,
		/** The allies who are going to, on or getting off a horse, which the horses have rather than the fray or the walk. */
		astride: new Set<number>(),
		/** Which way a body is to walk from one place to another, round what is in the way, or null if it is there. */
		route: null as ((who: object, dt: number, at: Vector3, to: Vector3) => Vector3 | null) | null,
		/** Where the player went on to from near a place where they have been, or null. */
		after: null as ((at: Vector3) => { x: number; z: number } | null) | null,
		/** The saddlebag in reach: of the horse ridden, or one of the party's beside them. */
		saddle: null as { horse: number; e: number; mood: ReturnType<typeof mood> } | null,
		/** How the horse ridden, or the nearest of the party's, is: health, mood, and while ridden its wind, 0 to 1. */
		horse: null as { health: number; most: number; mood: ReturnType<typeof mood>; wind: number | null } | null,
		/** The valley's horses, the party's among them. */
		herd: [] as Horse[],
		mounts: false,
		/** Makes another horse to be ridden, once there are any, for a player who shares the valley. */
		loans: null as (() => Loan) | null,
		/** The creatures that are the same for all who share the valley, and which moment of it is shown; null for a player alone, whose own page has them. */
		flock: null as { of: Herd; now: number } | null,
		/** The foes that are the same for all who are near them, or null for a player alone; and who lives where in the dungeon. */
		host: null as Foes | null,
		/** The cage of the lift while others may be in it too. */
		cage: null as Cage | null,
		/** The worked-out veins of ore while others are in the valley too. */
		lodes: null as Lodes | null,
		/** The same of what grows wild and is picked, and of the bushes of the woods. */
		picked: null as Lodes | null,
		bushes: null as Lodes | null,
		/** The floors between which the player rides in it. */
		stops: null as readonly number[] | null,
		haunts: null as Haunts | null,
		/** The raiders who are on the road and in no fight, for a player alone. */
		marches: new Set<number>(),
		/** What the raiders searched without a line still have on them: the zone's of the same name carry the same. */
		robbed: new Map<string, Pack>(),
		/** Those who are on their way up or out, and do nothing else until they are. */
		entrances: new Map<Foe, Entrance>(),
		/** The spears of bone that are thrown at the player. */
		spears: null as Spears | null,
		/** The doors of the village that stand open for someone. */
		ajar: new Set<Leaf>(),
		/** Where those who share the valley are. */
		fellows: [] as Vector3[],
		/** Where those among them are who only go with another player. */
		trains: [] as Vector3[],
		/** The eyes of the other players among them. */
		eyes: [] as Vector3[],
		/** All who share the valley, however far off, for the map. */
		others: [] as { id: number; x: number; y: number; z: number; name: string; dead: boolean }[],
		/** Trade with them, while there is a line and the player's things are the zone's. */
		barter: null as Barter | null,
		/** The cobweb in view and in reach, of `WEBS`, and whether the player has just asked to pull it down. */
		web: null as number | null,
		tears: false,
		/** The plant in view and in reach with something to pick, and whether the player has just asked to. */
		wild: null as Find | null,
		picks: false,
		/** The thing within a house in view and in reach, by its entity, and whether the player has just asked to take it. */
		thing: null as number | null,
		lifts: false,
		puts: false,
		/** Who says what is taken and put down in the village's houses while the zone does; the save's own ledger when null. */
		ledger: null as Ledger | null,
		/** Who says whose a thing is that all share, while there is a line to the zone; and whether there is none though the player's valley is the zone's. */
		arbiter: null as Arbiter | null,
		apart: false,
		/** The face of ore looked at, of those the player is among, and where on it; whether the player has asked to set to it or leave it, and to strike; whether the pick is out; and what can be done. */
		dig: { at: null as { i: number; u: number; h: number } | null, asks: false, strikes: false, out: false, says: [] as [key: string, what: string][] },
		/** What the player has set to at the smithy: whether they have asked to begin or leave, for one of the choices, for a blow or a push of the bellows, or to put the metal back in the fire; and what is seen of it. */
		smith: { asks: false, answers: null as number | null, strikes: false, heats: false, out: false, at: false, talk: null as Talk | null, says: [] as [key: string, what: string][], work: null as Wrought | null },
		/** The forge's fire: how hot the player has it, 0 to 1, and how often they have pushed the bellows. */
		forge: { heat: 0, blown: 0 },
		/** Whether the player has just set out to scrape a mossy stone, and the rune they have just opened to read. */
		scrapes: false,
		reads: null as Ref | null,
		/** What else is worked at with the hands, each kept by its own system. */
		trades: [] as Trade[],
		/** What the government owes the player for its lifts' upkeep, in coins. */
		owed: Math.max(0, Math.floor(Number(resumes?.owed) || 0)),
		/** What the player has learnt of each profession. */
		skills: new Skills(resumes?.skills),
		/** Whom the player is after for the bounty board, and the ways the compass shows to them, each with how far off it may be to either side, in radians. */
		hunts: new Bounties(resumes?.hunts),
		scents: [] as { dx: number; dz: number; wide: number }[],
		/** The chests whose locks the player opened, by dungeon and id; whose pockets are empty and who is wary of them, each by their id in `FOLK` until what hour; and how often each pick was strained. */
		thefts: { opened: new Set(resumes?.thefts?.opened), emptied: new Map(resumes?.thefts?.emptied), wary: new Map(resumes?.thefts?.wary), worn: { ...resumes?.thefts?.worn } as Partial<Record<Ref, number>> },
		/** Whether R has just been pressed to change between sword and bow, and the bow while it is at the shoulder: in the hand there, or just slung. */
		swaps: false,
		/** Whether X or a swing has just asked for the sword to be put to the hip, or drawn from it. */
		sheathes: null as 'put' | 'draw' | null,
		/** R was pressed and the hands are changing what they hold, or waiting to: the reins are let go for it. */
		swapping: false,
		slung: null as 'held' | 'gone' | null,
		/** Whether W walks the horse rather than trots it. */
		walks: false,
		/** Whether the player runs, which Shift asks of them and only ahead. */
		runs: false,
		/** Which way the player walks, or would if nothing held them, in metres a second. */
		strides: new Vector3(),
		/** How far the player's eyes still are from where a doorway set them down, in metres. */
		slip: new Vector3(),
		/** How far the compass is turned from how the place lies, in radians: below, north is where it was at the door they came in by. */
		north: resumes?.north ?? 0,
		/** The doorway to another place that lies between two points of one, if any does. */
		doorway: (() => null) as (place: (typeof In)[number], from: Vector3, to: Vector3) => Doorway | null,
		/** How far the body has thrown the view off where it looks, in radians: up, left, and over to the left. */
		jolt: new Vector3(),
		/** Who is fighting whom, once there is anyone to. */
		fray: null as Fray | null,
		/** How long the hands are still held up by a blow, in seconds. */
		stopped: 0,
		/** How far the torches of a great hall have flared up, 0 to 1. */
		flare: 0,
		/** The torches as the lamps have them, nearest first. */
		lit: [] as Light[],
		/** What can be bled on, and what is not seen until later: all of it is drawn once at the start. */
		coats: [[wet, few]] as [Coat, Mesh][],
		later: [early, stirs, few, lone] as Object3D[],
	};
	game.lying = new Lying(game);
	// An account's character has what the zone says, once it is played.
	if (!(owned() && resumes) && !game.pack.bow && !game.pack.count(BOW)) {
		game.pack.add(BOW);
		game.pack.add(ARROW, QUIVER);
		game.pack.news.length = 0;
	}
	if (resumes) {
		dress(game);
		game.life.resumes(resumes.health, game.pack.total('health'));
		game.energy.now = Math.min(game.energy.most, resumes.energy ?? game.energy.most);
		game.mana.now = Math.min(game.mana.most, resumes.mana ?? game.mana.most);
		if (moved) game.pack.news.push(words('news.changed'));
		if (resumes.comes) game.pack.news.push(words(seed === SHARED ? 'news.shared' : 'news.alone'));
	}
	return game;
}

export const here = ({ outside }: Game) => (outside ? 'valley' : 'dungeon');
/** Everyone there is in a place, by number. */
export const those = (game: Game, place: (typeof In)[number]): number[] => Array.from(query(game.ecs, [Enemy, Body, Side, In])).filter((e) => In[e] === place);

/** The same where the player is, and those of them the player fights. */
export const bodies = (game: Game): number[] => those(game, here(game));
/** All that takes up room where the player is, but the fallen. */
export const bulks = (game: Game): number[] => Array.from(query(game.ecs, [Bulk, In])).filter((e) => In[e] === here(game) && !Enemy[e]?.fallen);
export const foes = (game: Game): number[] => (game.realm.in ? [] : bodies(game).filter((e) => Side[e] === 'foe'));

/** All the player can strike, by number. */
export const targets = (game: Game, place = here(game)): number[] => (game.realm.in ? [] : Array.from(query(game.ecs, [Struck, Body, Side, In])).filter((e) => Side[e] === 'foe' && In[e] === place));

/** The door the player looks at, in whichever place they are. */
export const entry = ({ feet, me, outside, warren }: Game, reach = 2.2): Prop | null => warren.ahead(feet, me.yaw, reach, 'door', outside ? GATES : undefined);

/** Whether nothing of the level is between the player and `at`; `sight` goes between bars. */
export const seen = (game: Game, at: Vector3, sight = false) => !game.ground.struck(game.stage.camera.position, at, sight);

/** The breakable thing the player looks at and could strike. */
export function looked(game: Game): Prop | null {
	if (game.outside) return null;
	const { camera } = game.stage;
	return eyed(camera.position, camera.getWorldDirection(new Vector3()), game.warren, targets(game).flatMap((e) => Struck[e].limbs));
}

/** The blade in the room, where the player sees it. */
export function edge({ blade, stage }: Game): Blade {
	blade.updateWorldMatrix(true, false);
	const [base, tip] = EDGE.map((y) => {
		const p = new Vector3(0, y, 0).applyMatrix4(blade.matrixWorld);
		p.x *= stage.spread;
		p.y *= stage.spread;
		return p.applyMatrix4(stage.camera.matrixWorld);
	});
	return { base, tip };
}

/** Draws once all that comes out later, or the game would stop to compile it when it did. The graphics card's driver compiles what it can meanwhile. */
export async function warm(game: Game, elsewhere: Place[] = []): Promise<void> {
	const { stage, coats, later } = game;
	const nothing = { at: new Vector3(0, -99, 0), along: new Vector3(0, 1, 0), size: 0, drip: 0, flecks: 0.01 };
	for (const [coat, mesh] of coats) {
		coat.paint(stage.renderer, mesh, { ...nothing, from: new Vector3(0, 1, 0), on: mesh });
		coat.char(stage.renderer, mesh, { a: nothing.at, b: nothing.at, reach: 0.01 });
		for (const m of coat.marks) coat.source(stage.renderer, m).take(m.left / 2);
		coat.take(stage.renderer, 1);
		coat.marks = [];
	}
	for (const m of later) m.visible = true;
	for (const e of bodies(game)) Body[e].show(1);
	// A room is drawn on a texture and not to the screen, which takes other programs.
	stage.renderer.setRenderTarget(stage.view);
	const room = stage.renderer.compileAsync(stage.world, stage.camera);
	stage.renderer.setRenderTarget(null);
	await Promise.all([room, stage.renderer.compileAsync(stage.near, stage.lens)]);
	stage.shade.render(stage.world, stage.camera);
	stage.outline.show(later, 1);
	stage.outline.render(stage.shade.depth);
	stage.outline.show([], 0);
	for (const place of elsewhere) {
		await breath();
		stage.show(place);
		stage.renderer.setRenderTarget(stage.view);
		const all = stage.renderer.compileAsync(place.scene, stage.camera);
		stage.renderer.setRenderTarget(null);
		await all;
		stage.shade.render(place.scene, stage.camera, stage.view);
	}
	stage.show();
	for (const m of later) m.visible = false;
	for (const e of bodies(game)) Body[e].show(Enemy[e].gone);
}
