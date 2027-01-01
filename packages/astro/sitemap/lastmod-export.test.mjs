// @vitest-environment node
import { execFileSync } from 'node:child_process';
import { cpSync, mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, it } from 'vitest';

it('a file unchanged since the move keeps its old date, an edited one takes the commit', () => {
	const dir = mkdtempSync(join(tmpdir(), 'lastmod-'));
	const git = (...args) =>
		execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@example.com', ...args], {
			cwd: dir,
			encoding: 'utf8',
			env: { ...process.env, GIT_COMMITTER_DATE: '2027-01-05T00:00:00Z' },
		}).trim();
	try {
		git('init', '-q');
		mkdirSync(join(dir, 'docs'));
		writeFileSync(join(dir, 'docs/kept.md'), 'kept\n');
		writeFileSync(join(dir, 'docs/edited.md'), 'edited\n');
		git('add', '.');
		git('commit', '-qm', 'x');
		cpSync(new URL('./lastmod-export.sh', import.meta.url), join(dir, 'export.sh'));
		const blob = git('rev-parse', 'HEAD:docs/kept.md').slice(0, 12);
		writeFileSync(join(dir, 'moved-dates.txt'), `# note\n2026-10-02 000000000000 ${blob}\n`);
		execFileSync('sh', ['export.sh', 'out.json', 'docs'], { cwd: dir });
		const dates = JSON.parse(readFileSync(join(dir, 'out.json'), 'utf8'));
		expect(dates['docs/kept.md']).toBe('2026-10-02');
		expect(dates['docs/edited.md']).toMatch(/^2027-01-05/);
	} finally {
		rmSync(dir, { recursive: true, force: true });
	}
});
