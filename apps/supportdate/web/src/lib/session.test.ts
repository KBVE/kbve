import assert from 'node:assert/strict';
import { test } from 'node:test';
import { describe } from './account.ts';
import {
	followStored,
	isKept,
	keepOrForget,
	patient,
	readSession,
	within,
} from './session.ts';

type Answer = object | null | Error;
const reader = (...answers: Answer[]) => ({
	getSession: async () => {
		const answer = answers.length > 1 ? answers.shift()! : answers[0];
		if (answer instanceof Error) throw answer;
		return answer;
	},
});
const silent = { getSession: () => new Promise<null>(() => {}) };

test('signed in and signed out are told apart', async () => {
	assert.deepEqual(await readSession(reader({ user: 1 })), {
		state: 'in',
		session: { user: 1 },
	});
	assert.deepEqual(await readSession(reader(null)), { state: 'out' });
});

test('a refused refresh is a sign-out, an unreachable server is not', async () => {
	assert.deepEqual(
		await readSession(reader(new Error('refresh token not found'), null)),
		{ state: 'out' },
	);
	assert.deepEqual(await readSession(reader(new Error('Failed to fetch'))), {
		state: 'unknown',
	});
	assert.deepEqual(await readSession(silent, 5), { state: 'unknown' });
});

test('a stored session found late does not break off a sign-in', async () => {
	let busy = false;
	let gone = 0;
	const follow = (answer: Answer) => {
		let give!: (answer: Answer) => void;
		const late = new Promise<Answer>((done) => (give = done));
		const end = followStored(
			{ getSession: () => late as Promise<object | null> },
			() => busy,
			() => gone++,
		);
		return () => (give(answer), end);
	};
	const idle = follow({ user: 1 });
	await idle();
	assert.equal(gone, 1);
	const during = follow({ user: 1 });
	busy = true;
	await during();
	assert.equal(gone, 1);
	const after = follow({ user: 1 });
	busy = false;
	await after();
	assert.equal(gone, 2);
	await follow(null)();
	assert.equal(gone, 2);
});

test('a sign-in held in memory only is noticed', async () => {
	assert.equal(await isKept(reader(null)), false);
	assert.equal(await isKept(reader({ user: 1 })), true);
	assert.equal(await isKept(reader(new Error('Failed to fetch'))), true);
});

test('a server that says nothing reads as unreachable', async () => {
	const error = await within(new Promise(() => {}), 5).catch(
		(e: unknown) => e,
	);
	assert.match(describe(error), /Could not reach/);
});

test('a sign-in that was not kept is forgotten here and ended nowhere else', async () => {
	const calls: string[] = [];
	const bridge = {
		destroy: async () => void calls.push('destroy'),
		signOut: async () => void calls.push('signOut'),
	};
	assert.equal(await keepOrForget(bridge, reader({ user: 1 })), true);
	assert.deepEqual(calls, []);
	assert.equal(await keepOrForget(bridge, reader(null)), false);
	assert.deepEqual(calls, ['destroy']);
});

test('a late answer to a change is waited for, and still counts', async () => {
	const said: string[] = [];
	const late = <T>(end: () => T) =>
		new Promise<void>((done) => setTimeout(done, 40)).then(end);
	assert.equal(
		await patient(
			late(() => 'in'),
			() => said.push('slow'),
			5,
		),
		'in',
	);
	assert.deepEqual(said, ['slow']);
	await assert.rejects(
		patient(
			late(() => Promise.reject(new Error('refused'))),
			() => said.push('slow'),
			5,
		),
		/refused/,
	);
	assert.deepEqual(said, ['slow', 'slow']);
});

test('an answer in time says nothing about waiting', async () => {
	let said = false;
	await patient(Promise.resolve(), () => (said = true), 5);
	await new Promise((done) => setTimeout(done, 20));
	assert.equal(said, false);
});
