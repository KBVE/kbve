import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { checkBackupTarget } from '../src/platform-schema.ts';

const fixture = (name: string) =>
	JSON.parse(
		readFileSync(new URL(`../../../crates/kbve-proto/tests/fixtures/${name}`, import.meta.url), 'utf8'),
	);

describe('backup rows read as kbve_proto::backup::check reads them', () => {
	it('every case in backup_cases.json', () => {
		const wrong: string[] = [];
		for (const c of fixture('backup_cases.json').cases) {
			const got = checkBackupTarget(c.row).problems;
			const ok = c.refused
				? got.length === 1 && got[0].startsWith('schema: ')
				: JSON.stringify(got) === JSON.stringify(c.problems);
			if (!ok) wrong.push(`${c.name}: ${JSON.stringify(got)}`);
		}
		expect(wrong).toEqual([]);
	});

	it('the fixture rows hold', () => {
		for (const row of fixture('backup_targets.json').targets) {
			expect(checkBackupTarget(row).problems, row.name).toEqual([]);
		}
	});
});
