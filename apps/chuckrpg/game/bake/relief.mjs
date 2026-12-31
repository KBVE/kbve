import { execFileSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { join } from 'node:path';
import sharp from 'sharp';

/**
 * Lays the relief of a normal map on a picture, lit from above, and darkens bright metal, which shows its colour only in what
 * it reflects: the shader has neither, and without them steel is flat pale grey and stone flat paint. Normal maps are the
 * editor's, green pointing down the picture.
 */
const LIT = [-0.35, 0.55, 0.76];
const RELIEF = 0.8;
const DULLS = 0.55;

/** `rgb` is `side` square, 3 bytes a texel, changed in place; `normal` the same, and `metal` 1 byte a texel, each or null. */
export function relieve(rgb, side, normal, metal, much = 1) {
	for (let i = 0; i < side * side; i++) {
		const m = metal ? (metal[i] / 255) * much : 0;
		let k = 1;
		if (normal) {
			const [x, y, z] = [0, 1, 2].map((c) => normal[i * 3 + c] / 127.5 - 1);
			const lit = (x * LIT[0] - y * LIT[1] + z * LIT[2]) / (Math.hypot(x, y, z) || 1);
			k *= Math.min(1.25, Math.max(0.7, 1 + (lit - LIT[2]) * RELIEF * (1 + m * 0.5)));
		}
		k *= 1 - DULLS * m * ((rgb[i * 3] + rgb[i * 3 + 1] + rgb[i * 3 + 2]) / 765);
		for (let c = 0; c < 3; c++) rgb[i * 3 + c] = Math.min(255, Math.max(0, rgb[i * 3 + c] * k));
	}
}

/** The same for `<name>.tga` in `dir`, by `<name>_normal.tga` and `<name>_metal.tga` beside it where they are; written back in place. */
export async function relieveTga(dir, name) {
	const tga = (n) => join(dir, `${n}.tga`);
	const png = (n) => {
		const out = join(dir, `${n}.relief.png`);
		execFileSync('sips', ['-s', 'format', 'png', tga(n), '--out', out], { stdio: 'ignore' });
		return out;
	};
	if (!existsSync(tga(`${name}_normal`)) && !existsSync(tga(`${name}_metal`))) return false;
	const { data, info } = await sharp(png(name)).removeAlpha().raw().toBuffer({ resolveWithObject: true });
	if (info.width !== info.height) throw new Error(`${name} is not square`);
	const read = async (n, channels) =>
		existsSync(tga(n)) ? await sharp(png(n)).resize(info.width, info.width, { fit: 'fill' })[channels === 1 ? 'extractChannel' : 'removeAlpha'](0).raw().toBuffer() : null;
	const alpha = (await sharp(png(name)).metadata()).channels === 4 ? await sharp(png(name)).extractChannel(3).raw().toBuffer() : null;
	relieve(data, info.width, await read(`${name}_normal`, 3), await read(`${name}_metal`, 1));
	let out = sharp(data, { raw: { width: info.width, height: info.width, channels: 3 } });
	if (alpha) out = out.joinChannel(alpha, { raw: { width: info.width, height: info.width, channels: 1 } });
	await out.png().toFile(join(dir, `${name}.relieved.png`));
	execFileSync('sips', ['-s', 'format', 'tga', join(dir, `${name}.relieved.png`), '--out', tga(name)], { stdio: 'ignore' });
	return true;
}
