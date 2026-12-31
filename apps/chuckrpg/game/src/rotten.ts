import { CanvasTexture, type Texture } from 'three';
import { dice } from './dungeon';

/** Where on the picture of a wolf's hide its skin is gone: how far along and down, how long and wide, in texels of 512. The hide is laid out as it is seen from the side. */
const OPEN = { x: 318, y: 238, long: 80, wide: 46, turn: 0.66 };
const RAW: readonly [x: number, y: number, r: number][] = [[196, 128, 21], [434, 318, 24], [96, 82, 12], [92, 420, 17], [330, 96, 18], [250, 446, 20]];
const EYE = { x: 153, y: 51 };
const RIBS = 6;
const FLESH = [58, 14, 14] as const;
const BONE = '#b9ad8c';
const SOOT = '#140606';

const made = new WeakMap<Texture, Texture>();

/** The picture of a hide whose wolf has been dead for a while: the fur grey and thin, raw where it has gone, and the ribs bare. */
export function rotten(skin: Texture): Texture {
	const had = made.get(skin);
	if (had) return had;
	const image = skin.image as ImageBitmap;
	const canvas = document.createElement('canvas');
	[canvas.width, canvas.height] = [512, 512];
	const g = canvas.getContext('2d')!;
	g.drawImage(image, 0, 0, 512, 512);
	const all = g.getImageData(0, 0, 512, 512);
	const { data } = all;
	const roll = dice(29);
	const some = () => roll(1000) / 1000;
	// Coarse noise, for the edge of what is gone.
	const grain = Array.from({ length: 65 * 65 }, some);
	const ragged = (x: number, y: number) => grain[(y >> 3) * 65 + (x >> 3)] * 0.6 + grain[((y >> 2) % 65) * 65 + ((x >> 2) % 65)] * 0.4;
	const [c, s] = [Math.cos(OPEN.turn), Math.sin(OPEN.turn)];
	for (let y = 0; y < 512; y++)
		for (let x = 0; x < 512; x++) {
			const i = (y * 512 + x) * 4;
			const [r, gr, b] = [data[i], data[i + 1], data[i + 2]];
			// What is not hide is black, and its teeth and tongue stay as they are.
			if (r + gr + b < 24 || Math.max(r, gr, b) - Math.min(r, gr, b) > 60) continue;
			const light = (r + gr + b) / 3;
			const worn = 50 + light * 0.34 + (ragged(x, y) - 0.5) * 34;
			[data[i], data[i + 1], data[i + 2]] = [worn * 1.04, worn, worn * 0.88];
			const [dx, dy] = [x - OPEN.x, y - OPEN.y];
			const open = Math.hypot((dx * c + dy * s) / OPEN.long, (-dx * s + dy * c) / OPEN.wide);
			const bare = Math.min(open, ...RAW.map(([rx, ry, far]) => Math.hypot(x - rx, y - ry) / far)) + (ragged(x, y) - 0.5) * 0.7;
			if (bare > 1) continue;
			const wet = (bare > 0.86 ? 0.45 : 1) * (0.7 + 0.6 * grain[(x * 7 + y * 13) % grain.length]);
			FLESH.forEach((f, k) => (data[i + k] = f * wet + light * 0.12));
		}
	g.putImageData(all, 0, 0);
	g.save();
	g.translate(OPEN.x, OPEN.y);
	g.rotate(OPEN.turn);
	g.lineCap = 'round';
	for (let k = 0; k < RIBS; k++) {
		const at = ((k + 0.5) / RIBS - 0.5) * 1.62 * OPEN.long;
		const half = OPEN.wide * 0.86 * Math.sqrt(Math.max(0.1, 1 - (at / OPEN.long) ** 2));
		for (const [wide, ink, off] of [[11, SOOT, 2], [7, BONE, 0], [2, '#e2d8b8', -1.5]] as const) {
			[g.lineWidth, g.strokeStyle] = [wide, ink];
			g.beginPath();
			g.moveTo(at + off + 5, -half);
			g.quadraticCurveTo(at + off - 9, 0, at + off + 3, half);
			g.stroke();
		}
	}
	g.restore();
	for (const [r, ink] of [[14, SOOT], [9, '#2fd8a0'], [5, '#d8fff0']] as const) {
		g.fillStyle = ink;
		g.beginPath();
		g.arc(EYE.x, EYE.y, r, 0, Math.PI * 2);
		g.fill();
	}
	const look = new CanvasTexture(canvas);
	[look.flipY, look.colorSpace, look.magFilter, look.minFilter, look.wrapS, look.wrapT] = [skin.flipY, skin.colorSpace, skin.magFilter, skin.minFilter, skin.wrapS, skin.wrapT];
	look.userData = { ...skin.userData };
	made.set(skin, look);
	return look;
}
