import { BufferAttribute, BufferGeometry, Mesh, TextureLoader, Vector2, Vector4, type Object3D, type ShaderMaterial, type Texture } from 'three';
import { STILL } from './day';
import { file } from './files';
import { surface } from './psx';
import SHUTTERS from './shutters.json';
import WINDOWS from './windows.json';

/** From when until when there is a light behind the windows, and how long it takes to come and to go, in hours of the day. */
export const LIT = { from: 18, to: 22.5, over: 0.25 } as const;

const ease = (t: number): number => {
	const by = Math.min(1, Math.max(0, t));
	return by * by * (3 - 2 * by);
};
/** How much the windows glow at an hour, 0 to 1. */
export function glows(hours: number): number {
	const hour = ((hours % 24) + 24) % 24;
	return Math.min(ease((hour - LIT.from) / LIT.over), ease((LIT.to - hour) / LIT.over));
}

/** One window: its middle, the way out of the house, and how wide and high it is, by the house. */
export interface Window {
	at: number[];
	out: number[];
	wide: number;
	high: number;
}
export const windows = (house: string): readonly Window[] => (WINDOWS as Record<string, Window[]>)[house] ?? [];

/** What all panes share: how much they glow, and how much day there is. */
const light = { value: new Vector2(0, 1) };
/** What lights the rooms of a home while its windows glow, in full, and at this moment. */
const HEARTH = [0.62, 0.36, 0.16] as const;
const warm = { value: new Vector4(0, 0, 0, 0) };
/** Whether a kind of house is a home with windows; the inn has its candles. */
export const homes = (house: string): boolean => house !== 'inn' && windows(house).length > 0;
/** The light in the rooms of a kind of house, if its windows glow. */
export const warmth = (house: string): { value: Vector4 } | undefined => (homes(house) ? warm : undefined);
/** Has all panes, and the rooms behind them, be as they are at an hour, when the night is so deep, 0 to 1. */
export function dusk(hours: number, night: number): void {
	light.value.set(glows(hours), 1 - night);
	const [r, g, b] = HEARTH.map((v) => v * glows(hours));
	warm.value.set(r, g, b, warm.value.w);
}
/** Has the light of homes be on their roofs from under them, 0 to 1: only for who is within, or the eaves would glow in the street. */
export const roofed = (much: number): void => void (warm.value.w = much);

let look: ShaderMaterial | undefined;
/** What panes are made of. Its picture has them from without over from within, each by day beside by night. */
export const glass = (): ShaderMaterial => (look ??= surface({ map: new TextureLoader().load(file('textures/panes.png')), open: STILL, shine: 0.8, panes: light }));

/** How wide and high a pair of leaves and one leaf are in the picture, in metres. */
const PAIR = 1.6;
const HIGH = 1.4;
/** How far each face of a pane is from its middle, in metres. */
const THICK = 0.02;
/** How many panes a window has across and up. */
export const cells = ({ wide, high }: Pick<Window, 'wide' | 'high'>): [number, number] => [Math.max(1, Math.round(wide / PAIR)), Math.max(1, Math.round(high / HIGH))];

/** The panes of all windows of a kind of house, as one draw. Those of a window follow each other, for it to be changed alone. */
export function panes(all: readonly Window[]): BufferGeometry {
	const [position, normal, uv]: number[][] = [[], [], []];
	for (const { at, out, wide, high } of all) {
		const [across, up] = cells({ wide, high });
		const [w, h] = [wide / across, high / up];
		const [u0, u1] = w / h > 0.95 ? [0, 0.25] : [0.25, 0.5];
		for (const way of [1, -1])
			for (let i = 0; i < across; i++)
				for (let j = 0; j < up; j++)
					for (const [a, b] of [[0, 0], [1, 0], [1, 1], [0, 0], [1, 1], [0, 1]]) {
						// Seen from the side it faces, across runs to the right.
						const along = ((i + a) * w - wide / 2) * way;
						position.push(at[0] + out[2] * along + out[0] * THICK * way, at[1] + (j + b) * h - high / 2, at[2] - out[0] * along + out[2] * THICK * way);
						normal.push(out[0] * way, 0, out[2] * way);
						uv.push(a ? u1 : u0, (b + (way > 0 ? 1 : 0)) / 2);
					}
	}
	const n = position.length / 3;
	return new BufferGeometry()
		.setAttribute('position', new BufferAttribute(new Float32Array(position), 3))
		.setAttribute('normal', new BufferAttribute(new Float32Array(normal), 3))
		.setAttribute('uv', new BufferAttribute(new Float32Array(uv), 2))
		.setAttribute('aOpen', new BufferAttribute(new Float32Array(n).fill(1), 1));
}

/** The triangles of `index` without those of a list that goes by turns: how many are kept, then how many are not. */
export function without<T extends Uint16Array | Uint32Array>(index: T, gone: readonly number[]): T {
	const kept = index.slice(0, index.length - 3 * gone.reduce((n, run, i) => n + (i % 2 ? run : 0), 0)) as T;
	let [from, to] = [0, 0];
	for (let i = 0; i < gone.length; i += 2) {
		kept.set(index.subarray(from, from + gone[i] * 3), to);
		to += gone[i] * 3;
		from += (gone[i] + gone[i + 1]) * 3;
	}
	kept.set(index.subarray(from), to);
	return kept;
}

/** Puts panes in the windows of a kind of house in place of the boards. The shape its walls had is left as it was. */
export function glazed(house: string, scene: Object3D, walls: readonly Mesh[]): void {
	const all = windows(house);
	if (!all.length) return;
	const { triangles, gone } = SHUTTERS[house as keyof typeof SHUTTERS];
	const [wall] = walls;
	const { attributes, index, boundingBox, boundingSphere } = wall.geometry;
	// Another model than the list was made from, as an old one kept by a browser, stays boarded.
	if (gone.length && index?.count === triangles * 3) {
		wall.geometry = new BufferGeometry().setIndex(new BufferAttribute(without(index.array as Uint32Array, gone), 1));
		for (const [name, a] of Object.entries(attributes)) wall.geometry.setAttribute(name, a);
		// Worked out anew, they would take a weak machine too long on the frame the house comes.
		[wall.geometry.boundingBox, wall.geometry.boundingSphere] = [boundingBox, boundingSphere];
	}
	scene.add(new Mesh(panes(all), glass()));
}
