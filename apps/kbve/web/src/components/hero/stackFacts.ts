import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { dirname, join } from 'node:path';

// Read from the tree at build, so the stack board cannot drift from what is
// in the repo; each reader returns its fallback where the tree is not there.

export function findRepoRoot(from = process.cwd()): string | null {
	let dir = from;
	for (let i = 0; i < 8; i++) {
		if (existsSync(join(dir, '.moon', 'workspace.yml'))) return dir;
		const up = dirname(dir);
		if (up === dir) break;
		dir = up;
	}
	return null;
}

const dirs = (path: string): string[] => {
	try {
		return readdirSync(path, { withFileTypes: true })
			.filter((e) => e.isDirectory())
			.map((e) => e.name)
			.sort();
	} catch {
		return [];
	}
};

const read = (path: string): string => {
	try {
		return readFileSync(path, 'utf8');
	} catch {
		return '';
	}
};

export interface Tier {
	tier: string;
	label: string;
	count: number;
}

const TIER_LABELS: Record<string, string> = {
	crates: 'Rust crates',
	unreal: 'Unreal plugins',
	services: 'Services',
	tools: 'Tools',
	packages: 'Packages',
	apps: 'Apps',
	schemas: 'Schemas',
	docker: 'Base images',
	hardware: 'Firmware',
};

/** Projects per tier: every directory one level down with a moon.yml, plus
 *  the nested projects `.moon/workspace.yml` names one by one. */
export function projectTiers(root: string | null): Tier[] {
	if (!root) return [];
	const counts = new Map<string, number>();
	for (const tier of Object.keys(TIER_LABELS)) {
		const n = dirs(join(root, tier)).filter((d) =>
			existsSync(join(root, tier, d, 'moon.yml')),
		).length;
		if (n) counts.set(tier, n);
	}
	const ws = read(join(root, '.moon', 'workspace.yml'));
	const block = ws.match(/^(\s*)sources:\s*\n((?:\1\s+.*\n|\s*\n)*)/m)?.[2] ?? '';
	for (const m of block.matchAll(/^\s+[\w-]+:\s*'([\w./-]+)'\s*$/gm)) {
		const tier = m[1].split('/')[0];
		if (tier in TIER_LABELS && existsSync(join(root, m[1], 'moon.yml')))
			counts.set(tier, (counts.get(tier) ?? 0) + 1);
	}
	return [...counts]
		.map(([tier, count]) => ({ tier, label: TIER_LABELS[tier], count }))
		.sort((a, b) => b.count - a.count);
}

export interface Crate {
	name: string;
	version: string;
}

const semver = (v: string) => v.split('.').map((n) => Number.parseInt(n, 10) || 0);

/** Crates in `crates/`, furthest along first. */
export function crates(root: string | null): Crate[] {
	if (!root) return [];
	return dirs(join(root, 'crates'))
		.map((d) => {
			const toml = read(join(root, 'crates', d, 'Cargo.toml'));
			const pkg = toml.split(/^\[package\]\s*$/m)[1]?.split(/^\[/m)[0] ?? '';
			const name = pkg.match(/^name\s*=\s*"([^"]+)"/m)?.[1];
			const version = pkg.match(/^version\s*=\s*"([^"]+)"/m)?.[1];
			return name && version ? { name, version } : null;
		})
		.filter((c): c is Crate => c !== null)
		.sort((a, b) => {
			const [x, y] = [semver(a.version), semver(b.version)];
			for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return (y[i] ?? 0) - (x[i] ?? 0);
			return a.name.localeCompare(b.name);
		});
}

/** Unreal plugins, by the name each `.uplugin` gives, without the house
 *  prefix every one of them shares. */
export function plugins(root: string | null): string[] {
	if (!root) return [];
	return dirs(join(root, 'unreal'))
		.filter((d) => {
			try {
				return readdirSync(join(root, 'unreal', d)).some((f) => f.endsWith('.uplugin'));
			} catch {
				return false;
			}
		})
		.map((d) => d.replace(/^KBVE(?=[A-Z])/, ''))
		.sort((a, b) => a.localeCompare(b, 'en', { sensitivity: 'base' }));
}

export interface Fleet {
	name: string;
	version: string | null;
}

const FLEET_NAMES: Record<string, string> = {
	rareicon: 'RareIcon',
	mc: 'Minecraft',
	'chuckrpg-prod': 'ChuckRPG',
	'chuckrpg-beta': 'ChuckRPG beta',
	herbmail: 'Herbmail',
	arpg: 'ARPG',
};

/** Agones fleets Argo deploys with an autoscaler beside them; a parked
 *  autoscaler means the fleet is held at zero and is left out. */
export function fleets(root: string | null): Fleet[] {
	if (!root) return [];
	const base = join(root, 'kube', 'agones');
	const homes = [
		...dirs(base).map((d) => [d, join(base, d)] as const),
		...dirs(join(base, 'rows-tenants')).map((d) => [d, join(base, 'rows-tenants', d)] as const),
	];
	return homes
		.filter(([, dir]) => /^kind: Fleet$/m.test(read(join(dir, 'manifests', 'fleet.yaml'))))
		.filter(([, dir]) => existsSync(join(dir, 'manifests', 'fleet-autoscaler.yaml')))
		.map(([id, dir]) => {
			const yaml = read(join(dir, 'manifests', 'fleet.yaml'));
			const images = [...yaml.matchAll(/image:\s*\S+\/([\w.-]+):([\w.-]+)/g)];
			const own = images.find(([, img]) => img === id || img.startsWith(`${id}-`));
			return { name: FLEET_NAMES[id] ?? id, version: own?.[2] ?? null };
		})
		.sort((a, b) => a.name.localeCompare(b.name));
}

/** Instances in the Kilobase Postgres cluster: one primary, the rest
 *  streaming replicas. */
export function postgresInstances(root: string | null): number | null {
	if (!root) return null;
	const yaml = read(join(root, 'kube', 'kilobase', 'manifests', 'postgres-cluster.yaml'));
	const n = Number(yaml.match(/^\s{2,4}instances:\s*(\d+)/m)?.[1]);
	return n > 0 ? n : null;
}
