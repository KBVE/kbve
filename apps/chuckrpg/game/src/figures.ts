import { BufferGeometry, CanvasTexture, FrontSide, SkinnedMesh, type AnimationClip, type Material, type Matrix4, type Mesh, type Object3D, type Texture } from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { clone } from 'three/addons/utils/SkeletonUtils.js';
import type { Coat } from './blood';
import { anatomy, known, like, ready } from './cuts';
import { DRAPED, Drape, hang } from './drape';
import { HAIRS, shaped, type Look } from './looks';
import { lofted, unpacked } from './loft';
import { surface } from './psx';
import type { Anatomy, Worn } from './sever';
import { HEAD, sorted, sorts } from './sorts';

/** What someone is made of, by their row in npcdb. */
export type Kind = 'bandit' | 'skeleton';

/** A body to hang on the one skeleton. */
export interface Shape {
	body: BufferGeometry;
	/** What throws its shadow. */
	outline: BufferGeometry;
	skin: Texture;
}

export type Show = 'arms' | 'body' | 'legs';

/** What has a lining of its own, which would show through the front of it if both were drawn from both sides. */
const LINED = /^(knights-cape|long-cloak)$/;
/** What is worn as another piece is, and the light it is dyed with. */
const DYED: Record<string, { of: string; tint: readonly [number, number, number] }> = {
	'bronze-gauntlets': { of: 'iron-gauntlets', tint: [1.6, 1.08, 0.55] },
	'crystal-armor': { of: 'vanguard-breastplate', tint: [1.25, 1.85, 2.15] },
};
const cutOf = (ref: string): string => DYED[ref]?.of ?? ref;
/** What is worn on the head that leaves no hair to see. */
const SHUT = /helm|barbute|coif/;
/** How much lighter a strand's colour is laid on than it comes out, for its picture is grey. */
const STRAND = 1.7;

export const part = (figure: Object3D, name: Show) => figure.getObjectByName(name) as SkinnedMesh;

/** The character everyone is a copy of. */
export interface Figures {
	/** A copy with its own pose, showing one or more of its meshes; the arms are drawn from `place`. */
	copy(show: Show | Show[], blood: Coat, place?: Matrix4, skin?: Texture): Object3D;
	/** Puts on a copy what is worn, by its items, and takes off what was before; the skin under it is not drawn. */
	dress(figure: Object3D, worn: readonly string[], blood: Coat, place?: Matrix4): void;
	/** What someone else wears, over their whole body, and the hair they have by their look, to come apart with it; and the triangles of the skin it covers. */
	clothe(body: SkinnedMesh, worn: readonly string[], blood: Coat, look?: Look): { worn: Worn[]; covers: Set<number> };
	/** How thick what grows on a head with this look stands over it, for its skin. */
	roots(look: Look): Uint8Array[];
	/** The skin an ally has: the same, in blue clothes. */
	ally: Texture;
	shapes: Record<Kind, Shape>;
	clip(name: string): AnimationClip;
	/** Who keeps the soul realm, on a rig of their own. */
	keeper: { scene: Object3D; body: SkinnedMesh; skin: Texture; idle: AnimationClip };
	/** What lies in the great halls, on a rig of its own. */
	beast: { scene: Object3D; body: SkinnedMesh; outline: SkinnedMesh; skin: Texture; clips: AnimationClip[] };
	body: SkinnedMesh;
	/** What throws its shadow. */
	outline: SkinnedMesh;
}

/** The eye on the skin's page, whose white is as grey as the clothes. */
const EYE = { x: 256, y: 448, size: 64 };
const BLUE = [0.42, 0.66, 1.2];

/** The same skin with its clothes, which are all that is grey on it, blue. */
function dyed(skin: Texture): Texture {
	const image = skin.image as ImageBitmap;
	const canvas = document.createElement('canvas');
	[canvas.width, canvas.height] = [image.width, image.height];
	const g = canvas.getContext('2d')!;
	g.drawImage(image, 0, 0);
	const all = g.getImageData(0, 0, image.width, image.height);
	const { data } = all;
	for (let i = 0; i < data.length; i += 4) {
		const [x, y] = [(i / 4) % image.width, Math.floor(i / 4 / image.width)];
		const [most, least] = [Math.max(data[i], data[i + 1], data[i + 2]), Math.min(data[i], data[i + 1], data[i + 2])];
		if (data[i + 3] < 200 || most < 40 || most > 190 || most - least > most * 0.13) continue;
		if (x >= EYE.x && x < EYE.x + EYE.size && y >= EYE.y && y < EYE.y + EYE.size) continue;
		BLUE.forEach((k, c) => (data[i + c] *= k));
	}
	g.putImageData(all, 0, 0);
	const blue = new CanvasTexture(canvas);
	blue.flipY = skin.flipY;
	[blue.wrapS, blue.wrapT] = [skin.wrapS, skin.wrapT];
	return blue;
}

/** Which of a skin's triangles a worn thing covers, from the bits the bake gave it. */
function covered(bits: string): Set<number> {
	const bytes = Uint8Array.from(atob(bits), (c) => c.charCodeAt(0));
	const out = new Set<number>();
	for (let t = 0; t < bytes.length * 8; t++) if (bytes[t >> 3] & (1 << (t & 7))) out.add(t);
	return out;
}

/** The same skin without the triangles that are covered, or with only those, drawing from the same corners. */
function bared(whole: BufferGeometry, hidden: Set<number>, only = false): BufferGeometry {
	const index = whole.index!;
	const kept: number[] = [];
	for (let t = 0; t < index.count / 3; t++) if (hidden.has(t) === only) kept.push(index.getX(t * 3), index.getX(t * 3 + 1), index.getX(t * 3 + 2));
	const g = new BufferGeometry();
	for (const [name, a] of Object.entries(whole.attributes)) g.setAttribute(name, a);
	g.setIndex(kept);
	g.boundingSphere = whole.boundingSphere;
	return g;
}

/** How many metres the pictures of bones would be across, as they are laid on them: 130 texels to a metre, and 91. */
const ACROSS = { skeleton: 512 / 130, beast: 1024 / 91 };

/** `fights` and `rolls` are more clips for the same bones, `bones` a skeleton whose parts are numbered as they are, `beast` and `keeper` have their own, `armour` is what can be worn and `locks` what grows on a head, on the same bones. */
export async function load(url: string, fights: string, bones: string, beast: string, keeper: string, armour: string, locks: string, rolls: string): Promise<Figures> {
	void ready();
	const [gltf, more, dead, great, soul, worn, grown, tumbles] = await Promise.all([url, fights, bones, beast, keeper, armour, locks, rolls].map((u) => new GLTFLoader().loadAsync(u)));
	await Promise.all(Object.entries({ character: gltf, skeleton: dead, triceratops: great, armour: worn, hair: grown }).map(([file, of]) => known(file, of)));
	/** Each worn thing's meshes over one part of the skin, and the triangles of that part it covers. */
	const pieces = new Map<string, { meshes: SkinnedMesh[]; covers: Set<number>; draped: boolean; lifts: Record<string, Float32Array[]>; tucks: Record<string, Float32Array[]> }>();
	const piece = (name: string) => {
		const [ref, view] = name.split('@');
		if (DYED[ref]) name = `${DYED[ref].of}@${view}`;
		if (!pieces.has(name)) {
			const node = worn.scene.getObjectByName(name);
			const meshes: SkinnedMesh[] = [];
			node?.traverse((o) => (o as SkinnedMesh).isSkinnedMesh && meshes.push(o as SkinnedMesh));
			const [lifts, tucks] = ['lifts', 'tucks'].map((of) => Object.fromEntries(Object.entries((node?.userData[of] ?? {}) as Record<string, string[]>).map(([ref, each]) => [ref, each.map((bits) => unpacked(Uint8Array.from(atob(bits), (c) => c.charCodeAt(0))))])));
			pieces.set(name, { meshes, covers: covered((node?.userData.hides as string) ?? ''), draped: DRAPED.test(name), lifts, tucks });
		}
		return pieces.get(name)!;
	};
	/** A cloak, cape or pack lifted clear of what else is worn under it, as far as the most the bake found for any of that, made once for each such outfit. */
	const over = new Map<string, BufferGeometry>();
	const clear = (m: SkinnedMesh, j: number, ref: string, wearing: readonly string[]) => {
		const at = `${m.geometry.uuid} ${[...wearing].sort().join()}`;
		if (!over.has(at)) {
			const { lifts } = piece(`${ref}@body`);
			const each = wearing.map(cutOf).flatMap((r) => (lifts[r]?.[j] ? [lifts[r][j]] : []));
			const need = each.length ? each.reduce((all, one) => all.map((v, i) => Math.max(v, one[i] ?? 0))) : null;
			over.set(at, need && need.length === m.geometry.getAttribute('position').count ? like(lofted(m.geometry, need), m.geometry) : m.geometry);
		}
		return over.get(at)!;
	};
	/** Trousers drawn in under the coat or dress that is worn over them, made once for each. */
	const under = new Map<string, BufferGeometry>();
	const tucked = (m: SkinnedMesh, j: number, name: string, wearing: readonly string[]) => {
		const { tucks } = piece(name);
		const coat = wearing.map(cutOf).find((r) => tucks[r]?.[j]?.length === m.geometry.getAttribute('position').count);
		if (!coat) return m.geometry;
		const at = `${m.geometry.uuid} ${coat}`;
		if (!under.has(at)) under.set(at, like(lofted(m.geometry, tucks[coat][j].map((v) => -v)), m.geometry));
		return under.get(at)!;
	};
	/** A worn mesh on `skin`'s bones, the `j`th of `ref`'s, over the rest of what is `wearing` where the bake found it must be; a cloak or cape swings from the hips. */
	const hung = (m: SkinnedMesh, skin: SkinnedMesh, draped: boolean, look: { place?: Matrix4; blood: Coat }, on: { j: number; ref: string; wearing: readonly string[]; with: readonly string[]; view: Show }) => {
		const geometry = draped || Object.keys(piece(`${on.ref}@body`).lifts).length ? clear(m, on.j, on.ref, on.wearing) : tucked(m, on.j, `${on.ref}@${on.view}`, on.with);
		if (draped) hang(geometry, skin.skeleton, skin.bindMatrixInverse);
		const mesh = sorts(new SkinnedMesh(geometry));
		mesh.bind(skin.skeleton, skin.bindMatrix);
		const material = surface({ map: (m.material as unknown as { map: Texture }).map, smooth: true, cut: true, shine: DYED[on.ref] ? 0.6 : undefined, ...look, drape: draped ? new Drape(mesh).offsets : undefined });
		mesh.material = material;
		if (LINED.test(on.ref)) mesh.material.side = FrontSide;
		if (DYED[on.ref]) material.uniforms.uTint.value.setRGB(...DYED[on.ref].tint);
		return mesh;
	};
	/** How each worn mesh comes apart, made once. */
	const anatomies = new Map<BufferGeometry, Anatomy>();
	/** A look's hair and beard, bent as its face is, without what would come through a hat, made once for each. */
	const heads = new Map<string, { geometry: BufferGeometry; map: Texture }>();
	const growing = ({ cut, grows }: Look) => (grows ? [cut, grows] : [cut]);
	const tress = (name: string, look: Look, hat: string | undefined) => {
		const at = `${name} ${hat} ${JSON.stringify(look.face)}`;
		if (!heads.has(at)) {
			const m = grown.scene.getObjectByName(name) as SkinnedMesh;
			const bits = hat && (m.userData.under as Record<string, string>)[hat];
			const only = bits ? covered(bits) : undefined;
			const geometry = like(only ? bared(m.geometry, only, true) : m.geometry.clone(), m.geometry, only);
			geometry.setAttribute('position', shaped(m.geometry, look));
			heads.set(at, { geometry, map: (m.material as unknown as { map: Texture }).map });
		}
		return heads.get(at)!;
	};
	const hairy = (skin: SkinnedMesh, look: Look, wearing: readonly string[], blood: Coat) => {
		if (wearing.some((ref) => SHUT.test(ref))) return [];
		return growing(look).map((name) => {
			const { under } = grown.scene.getObjectByName(name)!.userData as { under: Record<string, string> };
			const { geometry, map } = tress(name, look, wearing.find((ref) => under[ref]));
			const material = surface({ map, smooth: true, cut: true, blood });
			const [r, g, b] = HAIRS[look.hair].map((v) => (v / 255) * STRAND);
			material.uniforms.uTint.value.setRGB(r, g, b);
			const mesh = sorts(new SkinnedMesh(geometry, material), HEAD);
			mesh.bind(skin.skeleton, skin.bindMatrix);
			return mesh;
		});
	};
	/** A skin uncovered, by the part and what is worn over it, made once. */
	const uncovered = new Map<string, BufferGeometry>();
	const clips = [...gltf.animations, ...more.animations, ...tumbles.animations];
	const { map } = part(gltf.scene, 'arms').material as unknown as { map: Texture };
	const [body, outline] = [part(gltf.scene, 'body'), gltf.scene.getObjectByName('outline') as SkinnedMesh];
	const [bare, shade] = ['body', 'outline'].map((name) => dead.scene.getObjectByName(name) as Mesh);
	const hulk = part(great.scene, 'body');
	for (const [mesh, across] of [[bare, ACROSS.skeleton], [hulk, ACROSS.beast]] as const) (mesh.material as unknown as { map: Texture }).map.userData.bone = across;
	for (const { scene } of [gltf, great, soul]) sorted(scene);
	const shadow = great.scene.getObjectByName('outline') as SkinnedMesh;
	shadow.removeFromParent();
	return {
		keeper: { scene: soul.scene, body: part(soul.scene, 'body'), skin: (part(soul.scene, 'body').material as unknown as { map: Texture }).map, idle: soul.animations[0] },
		beast: { scene: great.scene, body: hulk, outline: shadow, skin: (hulk.material as unknown as { map: Texture }).map, clips: great.animations },
		ally: dyed(map),
		shapes: {
			bandit: { body: body.geometry, outline: outline.geometry, skin: map },
			skeleton: { body: bare.geometry, outline: shade.geometry, skin: (bare.material as unknown as { map: Texture }).map },
		},
		copy(show, blood, place, skin = map) {
			const copy = clone(gltf.scene);
			const shows = [show].flat();
			for (const name of ['arms', 'body', 'legs', 'outline']) if (!shows.includes(name as Show)) copy.getObjectByName(name)!.removeFromParent();
			for (const name of shows) {
				const mesh = part(copy, name);
				mesh.material = surface({ map: skin, smooth: true, cut: name === 'body', place, blood });
				mesh.frustumCulled = false;
			}
			return copy;
		},
		dress(figure, wearing, blood, place) {
			for (const name of ['arms', 'body', 'legs'] as Show[]) {
				const skin = part(figure, name);
				if (!skin) continue;
				for (const was of skin.children.filter((c) => c.userData.worn)) {
					was.removeFromParent();
					((was as SkinnedMesh).material as Material).dispose();
				}
				const whole = (skin.userData.whole ??= skin.geometry) as BufferGeometry;
				const on = wearing.map((ref) => ({ ref, ...piece(`${ref}@${name}`) })).filter((p) => p.meshes.length);
				for (const { ref, meshes, draped } of on)
					for (const [j, m] of meshes.entries()) {
						const mesh = hung(m, skin, draped, { place, blood }, { j, ref, wearing: name === 'body' ? wearing : [], with: wearing, view: name });
						mesh.frustumCulled = false;
						mesh.userData.worn = true;
						skin.add(mesh);
					}
				const key = `${name} ${[...wearing].sort().join()}`;
				if (!uncovered.has(key)) uncovered.set(key, on.length ? bared(whole, new Set(on.flatMap((p) => [...p.covers]))) : whole);
				skin.geometry = uncovered.get(key)!;
			}
		},
		roots: (look) => growing(look).map((name) => Uint8Array.from(atob(grown.scene.getObjectByName(name)!.userData.scalp as string), (c) => c.charCodeAt(0))),
		clothe(skin, wearing, blood, look) {
			const on = wearing.map((ref) => ({ ref, ...piece(`${ref}@body`) })).filter((p) => p.meshes.length);
			const meshes = [...on.flatMap(({ ref, meshes, draped }) => meshes.map((m, j) => hung(m, skin, draped, { blood }, { j, ref, wearing, with: wearing, view: 'body' }))), ...(look ? hairy(skin, look, wearing, blood) : [])];
			const worn = meshes.map((mesh) => {
				if (!anatomies.has(mesh.geometry)) anatomies.set(mesh.geometry, anatomy(mesh.geometry, skin.skeleton));
				mesh.frustumCulled = false;
				skin.parent!.add(mesh);
				return { mesh, anatomy: anatomies.get(mesh.geometry)! };
			});
			return { worn, covers: new Set(on.flatMap((p) => [...p.covers])) };
		},
		clip: (name) => clips.find((a) => a.name === name)!,
		body,
		outline,
	};
}
