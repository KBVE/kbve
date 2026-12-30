import { existsSync, readFileSync } from 'fs';
import { resolve } from 'path';

const crateFile = (root: string, crate: string, path: string[]): string => {
	const base = resolve(root, 'crates', crate, 'src', ...path);
	const file = path.length === 0 ? resolve(base, 'lib.rs') : `${base}.rs`;
	return existsSync(file) ? file : resolve(base, 'mod.rs');
};

/// A numeric `pub const` as the crate compiles it, followed through `pub use` re-exports.
export const rustConst = (root: string, file: string, name: string): number => {
	const path = resolve(root, file);
	const source = readFileSync(path, 'utf-8');
	const value = source.match(new RegExp(`^\\s*pub const ${name}: \\w+ = ([^;]*);`, 'm'))?.[1];
	if (value !== undefined) {
		const literal = value.trim().match(/^(\d[\d_]*(?:\.[\d_]*)?)(?:_?[uif]\d+)?$/)?.[1];
		if (literal === undefined)
			throw new Error(`${file}: pub const ${name} = ${value.trim()} is not a literal`);
		return Number(literal.replaceAll('_', ''));
	}

	for (const used of source.matchAll(/^\s*pub use ([\w:]+)::(?:\{([^}]*)\}|(\w+));/gm)) {
		const listed = (used[2] ?? used[3]).split(',').map((item) => item.trim());
		if (!listed.includes(name)) continue;
		const [crate, ...rest] = used[1].split('::');
		const own = crate === 'crate' ? path.split('/crates/')[1].split('/')[0] : crate;
		return rustConst(root, crateFile(root, own, rest), name);
	}
	throw new Error(`${file} no longer defines or re-exports pub const ${name}`);
};
