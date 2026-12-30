import { describe, expect, it } from 'vitest';
import {
	driveRowHtml,
	driveSeenLine,
	driveTone,
	hostReportLine,
	hostRowHtml,
	hostTone,
	backupValues,
	toDriveReport,
	toHostReport,
	type DriveCopy,
	type HostTarget,
	type Backups,
} from './backupView';

const NOW = Date.parse('2026-11-24T06:00:00Z');
const at = (hoursAgo: number) => NOW / 1000 - hoursAgo * 3600;
const OK: Backups = { last: at(4), from: Date.parse('2026-11-16T02:00:30Z') / 1000, failed: 0, walAge: 40, walWaiting: 0, dbBytes: 651_989_375 };

describe('backupValues', () => {
	it('reads a healthy night', () => {
		const v = backupValues(OK, NOW);
		expect(v.last).toEqual({ value: '4h ago', tone: 'ok' });
		expect(v.window.value).toBe('16 Nov');
		expect(v.wal).toEqual({ value: '40s ago', tone: 'ok' });
		expect(v.failed).toEqual({ value: 'None', tone: 'ok' });
		expect(v.size.value).toBe('621.8 MiB');
	});

	it('raises a missed backup, a stalled archive and a failure with nothing since', () => {
		expect(backupValues({ ...OK, last: at(30) }, NOW).last.tone).toBe('warn');
		expect(backupValues({ ...OK, last: at(60) }, NOW).last.tone).toBe('crit');
		expect(backupValues({ ...OK, walAge: 4000, walWaiting: 9 }, NOW).wal).toEqual({ value: '9 waiting', tone: 'crit' });
		expect(backupValues({ ...OK, failed: at(1) }, NOW).failed.tone).toBe('crit');
		expect(backupValues({ ...OK, failed: at(20) }, NOW).failed.tone).toBe('muted');
	});

	it('says nothing where Prometheus has nothing', () => {
		for (const c of Object.values(backupValues(null, NOW))) expect(c.value).toBe('—');
		expect(backupValues({ ...OK, last: null }, NOW).last).toEqual({ value: '—', tone: 'muted' });
	});

	it('calls out a zero, which the barman plugin reports when no backup exists', () => {
		expect(backupValues({ ...OK, last: 0 }, NOW).last).toEqual({ value: 'None', tone: 'crit' });
	});
});

describe('host copies', () => {
	const t = (over: Partial<HostTarget> = {}): HostTarget => ({
		target: 'mc-lobby-world',
		destination: 'air',
		lastGood: at(10),
		lastRun: at(10),
		outcome: 'succeeded',
		copies: 2,
		bytes: 250 * 1024 * 1024,
		readable: true,
		...over,
	});

	it('groups the series per target and destination', () => {
		const m = (target: string) => ({ target, destination: 'air', runner: 'host' });
		const r = toHostReport(
			{
				lastGood: [{ metric: m('b'), value: at(1) }, { metric: m('a'), value: at(2) }],
				lastRun: [{ metric: m('a'), value: at(2) }],
				outcome: [{ metric: { ...m('a'), outcome: 'degraded' }, value: 1 }],
				copies: [{ metric: m('a'), value: 4 }],
				bytes: [{ metric: m('a'), value: 9 }],
				readable: [{ metric: m('b'), value: 0 }],
			},
			at(0.5),
		);
		expect(r.targets.map((x) => x.target)).toEqual(['a', 'b']);
		expect(r.targets[0]).toMatchObject({ outcome: 'degraded', copies: 4, bytes: 9, readable: true });
		expect(r.targets[1].readable).toBe(false);
		expect(toHostReport({ lastGood: [], lastRun: [], outcome: [], copies: [], bytes: [], readable: [] }, NaN).reportedAt).toBeNull();
	});

	it('tones a copy by its age and its last run, like the nightly base backup', () => {
		expect(hostTone(t(), NOW)).toBe('ok');
		expect(hostTone(t({ lastGood: at(30) }), NOW)).toBe('warn');
		expect(hostTone(t({ lastGood: at(60) }), NOW)).toBe('crit');
		expect(hostTone(t({ outcome: 'failed', lastRun: at(1) }), NOW)).toBe('warn');
		expect(hostTone(t({ lastGood: null }), NOW)).toBe('crit');
		expect(hostTone(t({ readable: false }), NOW)).toBe('crit');
	});

	it('writes a row and the report line', () => {
		const html = hostRowHtml(t({ outcome: 'failed', lastRun: at(1) }), NOW);
		expect(html).toContain('mc-lobby-world');
		expect(html).toContain('2 copies on air · 250.0 MiB · last run failed 1h ago');
		expect(hostReportLine(null, NOW)).toEqual({ text: 'No report from a backup host yet', tone: 'muted' });
		expect(hostReportLine({ reportedAt: at(3), targets: [] }, NOW).tone).toBe('warn');
		expect(hostReportLine({ reportedAt: at(7), targets: [] }, NOW).tone).toBe('crit');
	});
});

describe('drive copies', () => {
	const c = (over: Partial<DriveCopy> = {}): DriveCopy => ({
		drive: 'sandisk-extreme-1',
		target: 'member-secrets',
		member: 'mbp',
		at: at(24),
		outcome: 'succeeded',
		bytes: 13831,
		kept: 2,
		due: at(-48),
		...over,
	});

	it('groups the series per drive, target and member, and keeps a member with no copy', () => {
		const m = (member: string) => ({ drive: 'sandisk-extreme-1', target: 'member-secrets', member });
		const r = toDriveReport({
			at: [{ metric: m('mbp'), value: at(24) }],
			outcome: [{ metric: { ...m('mbp'), outcome: 'succeeded' }, value: 1 }],
			bytes: [{ metric: m('mbp'), value: 13831 }],
			kept: [
				{ metric: m('mbp'), value: 2 },
				{ metric: m('gmktec'), value: 0 },
			],
			due: [{ metric: m('mbp'), value: at(-48) }],
			free: [{ metric: { drive: 'sandisk-extreme-1' }, value: 1024 }],
			total: [{ metric: { drive: 'sandisk-extreme-1' }, value: 4096 }],
			seen: [{ metric: { drive: 'sandisk-extreme-1', member: 'gmktec' }, value: at(2) }],
		});
		expect(r.copies.map((x) => x.member)).toEqual(['gmktec', 'mbp']);
		expect(r.copies[0]).toMatchObject({ at: null, kept: 0, due: null });
		expect(r.copies[1]).toMatchObject({ at: at(24), outcome: 'succeeded', bytes: 13831, kept: 2, due: at(-48) });
		expect(r.drives).toEqual([{ drive: 'sandisk-extreme-1', member: 'gmktec', at: at(2), free: 1024, total: 4096 }]);
	});

	it('tones a copy by its due time, not its age', () => {
		expect(driveTone(c(), NOW)).toBe('ok');
		expect(driveTone(c({ at: at(24 * 9), due: at(1) }), NOW)).toBe('warn');
		expect(driveTone(c({ at: at(24 * 20), due: at(24 * 8) }), NOW)).toBe('crit');
		expect(driveTone(c({ outcome: 'failed' }), NOW)).toBe('warn');
		expect(driveTone(c({ at: null, outcome: null, kept: 0, due: null }), NOW)).toBe('crit');
	});

	it('writes a row and where each drive was last seen', () => {
		expect(driveRowHtml(c(), NOW)).toContain('on sandisk-extreme-1 · 13.5 KiB · 2 kept · next due 26 Nov');
		const late = driveRowHtml(c({ due: at(5) }), NOW);
		expect(late).toContain('>overdue<');
		expect(late).toContain('due 24 Nov, 5h ago');
		expect(driveRowHtml(c({ at: null, outcome: null, kept: 0, due: null }), NOW)).toContain('>no copy<');
		expect(driveSeenLine(null, NOW)).toEqual({ text: 'No drive reported yet', tone: 'muted' });
		expect(
			driveSeenLine(
				{ drives: [{ drive: 'sandisk-extreme-1', member: 'gmktec', at: at(2), free: null, total: null }], copies: [] },
				NOW,
			).text,
		).toBe('sandisk-extreme-1 on gmktec 2h ago');
	});
});
