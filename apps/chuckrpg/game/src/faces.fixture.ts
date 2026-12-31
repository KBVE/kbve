import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { brotliDecompressSync } from 'node:zlib';

/** WOFF2's own numbers for the tables that are read here. */
const KNOWN: Record<number, string> = { 0: 'cmap', 1: 'head', 2: 'hhea', 3: 'hmtx' };
const [GLYF, LOCA, NAMED] = [10, 11, 63];

function tables(file: Buffer): Record<string, Buffer> {
	const out: Record<string, Buffer> = {};
	if (file.toString('latin1', 0, 4) !== 'wOF2') {
		for (let i = 0, p = 12; i < file.readUInt16BE(4); i++, p += 16) out[file.toString('latin1', p, p + 4)] = file.subarray(file.readUInt32BE(p + 8), file.readUInt32BE(p + 8) + file.readUInt32BE(p + 12));
		return out;
	}
	let p = 48;
	const number = () => {
		for (let n = 0; ; ) {
			const byte = file[p++];
			n = n * 128 + (byte & 127);
			if (byte < 128) return n;
		}
	};
	const all = Array.from({ length: file.readUInt16BE(12) }, () => {
		const flags = file[p++];
		const [of, form] = [flags & 63, flags >> 6];
		const tag = of === NAMED ? file.toString('latin1', p, (p += 4)) : KNOWN[of];
		const long = number();
		const changed = of === GLYF || of === LOCA ? form !== 3 : form !== 0;
		if (changed && tag) throw new Error(`${tag} is packed in a way this does not read`);
		return { tag, long: changed ? number() : long };
	});
	const data = brotliDecompressSync(file.subarray(p, p + file.readUInt32BE(20)));
	let at = 0;
	for (const { tag, long } of all) {
		if (tag) out[tag] = data.subarray(at, at + long);
		at += long;
	}
	return out;
}

/** How wide each letter of a face is, in parts of its em; undefined for what it has not. */
function face(name: string): (code: number) => number | undefined {
	const { cmap, head, hhea, hmtx } = tables(readFileSync(join(import.meta.dirname, 'fonts', name)));
	const [em, wides] = [head.readUInt16BE(18), hhea.readUInt16BE(34)];
	const glyphs = new Map<number, number>();
	for (let i = 0; i < cmap.readUInt16BE(2); i++) {
		const t = cmap.subarray(cmap.readUInt32BE(8 + i * 8));
		if (t.readUInt16BE(0) === 12) {
			for (let k = 0, q = 16; k < t.readUInt32BE(12); k++, q += 12) for (let c = t.readUInt32BE(q); c <= t.readUInt32BE(q + 4); c++) glyphs.set(c, t.readUInt32BE(q + 8) + c - t.readUInt32BE(q));
		} else if (t.readUInt16BE(0) === 4) {
			const n = t.readUInt16BE(6);
			for (let k = 0; k < n; k += 2) {
				const [end, start, delta, far] = [14, 16 + n, 16 + 2 * n, 16 + 3 * n].map((o) => t.readUInt16BE(o + k));
				for (let c = start; c <= end && c < 0xffff; c++) {
					const g = far ? t.readUInt16BE(16 + 3 * n + k + far + (c - start) * 2) : c;
					if (g) glyphs.set(c, (g + delta) & 0xffff);
				}
			}
		}
	}
	return (code) => {
		const g = glyphs.get(code);
		return g === undefined ? undefined : hmtx.readUInt16BE(Math.min(g, wides - 1) * 4) / em;
	};
}

const FILES: Record<string, string[]> = { Alagard: ['alagard.ttf'], 'Small 12': ['small-12-latin.woff2', 'small-12-japanese.woff2'], 'Small 10': ['small-10-latin.woff2', 'small-10-japanese.woff2'], 'Small Hindi': ['small-hindi.woff2'], 'Seven Fifteen': ['hindi.woff2'] };
const faces = new Map<string, (code: number) => number | undefined>();
const known = (file: string) => faces.get(file) ?? faces.set(file, face(file)).get(file)!;

/** As much of a page as letters are measured by, from the widths in the font files. Joined Hindi letters are counted one by one, so its lines are no wider than this says. */
export function paper(): object {
	const g = {
		font: '',
		canvas: { width: 0, height: 0 },
		clearRect() {},
		fillText() {},
		getImageData: (_x: number, _y: number, w: number, h: number) => ({ data: new Uint8ClampedArray(w * h * 4) }),
		measureText(text: string) {
			const size = parseFloat(g.font);
			const files = Object.keys(FILES).filter((name) => g.font.includes(name)).flatMap((name) => FILES[name]);
			const width = [...text].reduce((n, c) => {
				const wide = files.map((file) => known(file)(c.codePointAt(0)!)).find((w) => w !== undefined);
				if (wide === undefined) throw new Error(`no face of ${g.font} has ${c} of ${text}`);
				return n + wide * size;
			}, 0);
			return { width };
		},
	};
	return { documentElement: {}, createElement: () => ({ getContext: () => g }) };
}
