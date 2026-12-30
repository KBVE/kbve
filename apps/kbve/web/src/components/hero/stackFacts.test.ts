import { existsSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { crates, findRepoRoot, fleets, plugins, postgresInstances, projectTiers } from './stackFacts';

const root = findRepoRoot();
// kube/ and unreal/ have not moved to this repository yet.
const here = (dir: string) => root !== null && existsSync(join(root, dir));

describe('stackFacts against the repo', () => {
	it('finds the workspace root', () => {
		expect(root).not.toBeNull();
	});

	it('counts every moon project into a tier', () => {
		const tiers = projectTiers(root);
		const total = tiers.reduce((n, t) => n + t.count, 0);
		expect(total).toBeGreaterThan(100);
		expect(tiers[0].count).toBeGreaterThanOrEqual(tiers.at(-1)!.count);
		expect(tiers.find((t) => t.tier === 'apps')?.count).toBeGreaterThan(0);
	});

	it('lists crates most released first', () => {
		const list = crates(root);
		expect(list.length).toBeGreaterThan(20);
		expect(list.every((c) => /^\d+\.\d+\.\d+/.test(c.version))).toBe(true);
	});

	it.skipIf(!here('unreal'))('names plugins without the house prefix', () => {
		const list = plugins(root);
		expect(list.length).toBeGreaterThan(10);
		expect(list.some((p) => p.startsWith('KBVE'))).toBe(false);
	});

	it.skipIf(!here('kube'))('leaves parked fleets out', () => {
		const list = fleets(root);
		expect(list.length).toBeGreaterThan(0);
		expect(list.some((f) => f.name === 'Minecraft')).toBe(false);
	});

	it.skipIf(!here('kube'))('reads the postgres instance count', () => {
		expect(postgresInstances(root)).toBeGreaterThan(0);
	});

	it('falls back to nothing without a tree', () => {
		expect(projectTiers(null)).toEqual([]);
		expect(crates(null)).toEqual([]);
		expect(postgresInstances(null)).toBeNull();
	});
});
