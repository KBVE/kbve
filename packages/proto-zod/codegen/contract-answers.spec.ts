import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { ContractDetailSchema, ContractListSchema } from '../src/wallet-schema.ts';

// Answers of the wallet's, from its route tests on the production image.
const answer = (name: string) =>
	JSON.parse(readFileSync(new URL(`../../../crates/kbve-proto/tests/fixtures/${name}.json`, import.meta.url), 'utf8'));

it('a contract whose dispute the deadline sweep escalated is read', () => {
	const last = ContractDetailSchema.parse(answer('contract_swept')).events?.at(-1);
	expect(last).toMatchObject({ kind: 'escalated', reason: 'dispute_deadline passed' });
	expect(last).not.toHaveProperty('actor_id');
	expect(last).not.toHaveProperty('actor_role');
});

it('a proposal whose arbiter declined is read, alone and in a list', () => {
	const declined = answer('contract_declined');
	const { contract, events } = ContractDetailSchema.parse(declined);
	expect(contract).toMatchObject({ status: 'proposed', terms_version: 2 });
	expect(contract).not.toHaveProperty('arbiter_id');
	expect(events?.at(-1)).toMatchObject({ kind: 'arbiter_declined', actor_role: 'arbiter' });
	expect(ContractListSchema.parse({ contracts: [declined.contract] }).contracts).toEqual([contract]);
});
