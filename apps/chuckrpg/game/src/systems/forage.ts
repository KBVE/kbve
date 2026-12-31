import { Mesh, Quaternion, Vector3 } from 'three';
import type { Pose } from '../arms';
import { BUSH, claim } from '../claims';
import { Course } from '../course';
import type { Bed } from '../flowers';
import { BARE, bare, finds, grows, sought, whole, type Find } from '../forage';
import type { Game, System } from '../game';
import { GEAR, inks } from '../gear';
import type { Aim } from '../moves';
import { nameFor, type Ref } from '../pack';
import { surface } from '../psx';
import { footing } from '../valley';
import { EYE } from '../walker';
import { words } from '../words';
import { open } from './grip';

/** How near the eye a plant has to be to be picked, and how near the player those are that are looked through, in metres. */
const REACH = 2.3;
const NEAR = 2;
/** How near the player none grows back, in metres. */
const SEES = 14;
/** How long each part of the hand's work takes, in seconds: down to it, closing on it, up with what it picked, to the belt, and back. */
const TAKES = { reach: 0.34, close: 0.14, pull: 0.24, belt: 0.28, back: 0.26 };
const PULLED: Pose = { at: [0.12, -0.17, -0.36], point: [-0.3, 0.7, -0.6], palm: [-0.8, -0.3, 0.45], curl: 0.8 };
const BELT: Pose = { at: [0.23, -0.48, -0.18], point: [-0.1, -0.5, -0.8], palm: [-0.95, 0, 0.1], curl: 0.9 };
/** How far below the eye a hand picks without stooping, and how far the player stoops at most, in metres. */
const LOW = 0.95;
const STOOP = 0.45;
/** How far up its fingers point, as they reach in among leaves. */
const UP = 0.18;

/** Berries and mushrooms under the trees, which the player can pick. The zone tells all who are there of a bush that is bare. */
export function forage(game: Game, bed: () => Bed | null, shows: (picked: ReadonlyMap<string, number>) => void): System {
	const { feet, hands, legs, pack, skills, stage } = game;
	const { camera, near } = stage;
	const { left } = hands;
	const picked = bare(game.resumes?.outside?.picked);
	/** Those the player picked, as a save has no others. */
	const own = new Set(picked.keys());
	/** Those the player has asked the zone for. */
	const waits = new Set<string>();
	/** When each that the zone told of bears again, by its clock. */
	const till = new Map<string, number>();
	game.keeps.push((save) => void (save.outside!.picked = Object.fromEntries([...picked].filter(([spot]) => own.has(spot)).map(([spot, left]) => [spot, Math.ceil(left)]))));
	const ink = surface({ map: inks(), smooth: true, place: camera.matrixWorld });
	/** What the hand has picked, one of each that was. */
	const shown = new Map<Ref, Mesh>();
	const inHand = (item: Ref): Mesh => {
		let mesh = shown.get(item);
		if (!mesh) {
			mesh = new Mesh(GEAR[item](), ink);
			mesh.visible = false;
			mesh.frustumCulled = false;
			near.add(mesh);
			shown.set(item, mesh);
		}
		return mesh;
	};
	let about: { bed: Bed; x: number; z: number; all: Find[] } | null = null;
	let take: { course: Course; mesh: Mesh; at: Vector3; sinks: number } | null = null;
	const look = new Vector3();
	const turn = new Quaternion();
	const height = (x: number, z: number) => footing.ground(look.set(x, 0, z), 0, -Infinity);
	const mine = { aim: (): Aim => take?.course.aim ?? left.aim(BELT), out: 0 };
	let told = false;

	function begin(f: Find): void {
		const at = new Vector3(f.x, height(f.x, f.z) + f.high * (whole(f.kind) ? 0.5 : 0.75), f.z);
		const mesh = inHand(f.item);
		const picks = () => {
			if (picked.has(f.spot)) return void pack.news.push(words('news.forage_taken'));
			if (!pack.fits(f.item)) return void pack.news.push(words('news.no_room', { item: nameFor(f.item) }));
			waits.add(f.spot);
			claim(game, BUSH + f.spot, (made) => {
				waits.delete(f.spot);
				if (!made) return;
				const rest = pack.add(f.item, f.much);
				if (rest) pack.thrown.push({ ref: f.item, count: rest });
				if (take?.mesh === mesh) mesh.visible = true;
				picked.set(f.spot, BARE);
				own.add(f.spot);
				shows(picked);
				const rose = skills.gain('foraging', f.does.xp_reward);
				if (rose !== null) pack.news.push(words('news.foraging_rose', { level: rose }));
			});
		};
		const course = new Course([
			{ long: TAKES.reach, to: () => open(game, at, 0, UP) },
			{ long: TAKES.close, to: () => open(game, at, 1, UP), does: picks },
			{ long: TAKES.pull, to: () => left.aim(PULLED) },
			{ long: TAKES.belt, to: () => left.aim(BELT), does: () => void (mesh.visible = false) },
			{ long: TAKES.back },
		]);
		take = { course, mesh, at, sinks: Math.max(0, Math.min(STOOP, camera.position.y - at.y - LOW)) };
		hands.touch = mine;
	}

	return (dt, now) => {
		const asked = game.picks;
		game.picks = false;
		const land = bed();
		if (!told && land) {
			told = true;
			if (picked.size) shows(picked);
		}
		const others = game.bushes?.take();
		if (others?.size) {
			for (const [spot, left] of bare(Object.fromEntries(others))) {
				picked.set(spot, left);
				till.set(spot, now + left);
			}
			shows(picked);
		}
		for (const [spot, at] of till) picked.set(spot, Math.max(at - now, 0.001));
		if (land && grows(picked, dt, (i, j) => game.outside && Math.hypot(i * land.each - feet.x, j * land.each - feet.z) < SEES)) {
			for (const those of [own, till]) for (const spot of those.keys()) if (!picked.has(spot)) those.delete(spot);
			shows(picked);
		}
		const free = !take && land && game.outside && game.awake && !game.menu && game.life.dead === null && !game.rides && !game.led && !game.carries && !hands.touch && !hands.holding && !hands.gathers && !hands.works && !hands.move && !game.swapping;
		game.wild = null;
		if (free) {
			if (about?.bed !== land || Math.hypot(about.x - feet.x, about.z - feet.z) > 0.3) about = { bed: land, x: feet.x, z: feet.z, all: finds(land, feet.x, feet.z, NEAR + 0.3) };
			const all = about.all.filter((f) => !picked.has(f.spot) && !waits.has(f.spot));
			if (all.length) game.wild = sought(all, camera.position, camera.getWorldDirection(new Vector3()), REACH, height);
		}
		if (asked && game.wild) begin(game.wild);
		if (!take) return;
		const going = game.outside && game.life.dead === null && take.course.go(dt);
		const out = (mine.out = going ? take.course.out : 0);
		if (take.sinks) {
			// The look stays on it as the eye goes down.
			const { at } = take;
			const far = Math.hypot(at.x - camera.position.x, at.z - camera.position.z);
			const down = (sink: number) => Math.atan2(at.y - feet.y - EYE + sink, far);
			const sink = take.sinks * out;
			game.me.pitch += down(sink) - down(game.sink);
			game.sink = sink;
			legs.stoops = game.sink > 0.3;
		}
		const { mesh } = take;
		if (mesh.visible) {
			left.grip.updateWorldMatrix(true, false);
			left.grip.getWorldPosition(mesh.position);
			mesh.quaternion.copy(left.grip.getWorldQuaternion(turn));
		}
		if (going) return;
		if (hands.touch === mine) hands.touch = null;
		mesh.visible = false;
		take = null;
	};
}
