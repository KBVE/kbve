import { describe, expect, it } from 'vitest';
import {
	MCPlayerBuildSchema,
	type MCPlayerBuild,
} from '@kbve/proto/mc_lot-schema';
import { buildOutcome, recentOutcomes } from './buildOutcome';

const failed: MCPlayerBuild = MCPlayerBuildSchema.parse({
	build_id: 'b1',
	lot_id: 'lot_1',
	action_kind: 0,
	schematic_id: 'cottage',
	apply_state: 2,
	price_credits: 1500,
	price_khash: 40,
	queued_at: '2026-12-24T01:00:00Z',
	applied_at: null,
	failed_at: '2026-12-24T01:05:00Z',
	refunded_at: '2026-12-24T01:05:00Z',
});

describe('buildOutcome', () => {
	it('tells a failed build with what came back', () => {
		expect(buildOutcome(failed)).toBe(
			'The build of cottage on lot_1 could not be finished. 1,500 credits and 40 khash went back to your wallet.',
		);
	});

	it('does not claim a refund that has not happened', () => {
		expect(buildOutcome({ ...failed, refunded_at: null })).toContain(
			'has not been refunded yet',
		);
	});

	it('tells a cancelled build and a failed free demolition', () => {
		expect(buildOutcome({ ...failed, apply_state: 4 })).toContain(
			'was cancelled.',
		);
		expect(
			buildOutcome({
				...failed,
				action_kind: 1,
				schematic_id: null,
				price_credits: 0,
				price_khash: 0,
				refunded_at: null,
			}),
		).toBe('The demolition on lot_1 could not be finished.');
	});

	it('says nothing of a job that is queued, running or done', () => {
		for (const apply_state of [0, 1, 3] as const)
			expect(buildOutcome({ ...failed, apply_state })).toBeNull();
	});
});

it('stops telling an old failure', () => {
	const at = Date.parse('2026-12-24T01:05:00Z');
	const day = 24 * 60 * 60 * 1000;
	expect(recentOutcomes([failed], at + day)).toHaveLength(1);
	expect(recentOutcomes([failed], at + 15 * day)).toHaveLength(0);
});
