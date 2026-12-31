import { describe, expect, it } from 'vitest';
import { Sense, State, next } from './mind';

const { Prey, Sees, Close, Near, Rested, Armed, Turn, Struck, Danger, Busy, Called, Lure, Aims, Cold } = Sense;
const able = Prey | Sees | Rested | Armed | Turn;

describe('what someone does next', () => {
	it('is to strike only when all of it holds', () => {
		expect(next(State.Hunt, able | Near | Close)).toBe(State.Strike);
		for (const without of [Sees, Rested, Armed, Turn, Near]) expect(next(State.Hunt, (able | Near | Close) & ~without), String(without)).not.toBe(State.Strike);
	});

	it('is to stand off without a turn, and to come on with one', () => {
		expect(next(State.Hunt, (able | Close) & ~Turn)).toBe(State.Guard);
		expect(next(State.Guard, able | Close)).toBe(State.Hunt);
		expect(next(State.Hunt, able & ~Turn)).toBe(State.Hunt);
	});

	it('is to end a blow once begun, unless it is struck, in danger or loses its arm', () => {
		expect(next(State.Strike, Prey | Armed | Busy)).toBe(State.Strike);
		expect(next(State.Strike, Prey | Sees | Close | Armed | Busy | Struck)).toBe(State.Reel);
		expect(next(State.Strike, Prey | Armed | Busy | Danger)).toBe(State.Dodge);
		expect(next(State.Strike, Prey | Sees | Close | Busy)).toBe(State.Guard);
	});

	it('is to reel and to dodge for as long as that takes', () => {
		for (const s of [State.Reel, State.Dodge]) {
			expect(next(s, able | Near | Busy)).toBe(s);
			expect(next(s, able | Near)).toBe(State.Strike);
		}
	});

	it('is to keep up with the player, or stand, when there is nobody', () => {
		expect(next(State.Strike, Called | Armed)).toBe(State.Follow);
		expect(next(State.Guard, Armed | Rested)).toBe(State.Idle);
	});

	it('is to heat a sword while there is time, and to fetch a torch in peace', () => {
		expect(next(State.Hunt, able | Called | Cold)).toBe(State.Temper);
		expect(next(State.Temper, able | Called)).toBe(State.Hunt);
		expect(next(State.Temper, able | Called | Cold | Danger)).toBe(State.Dodge);
		expect(next(State.Follow, Called | Armed | Lure)).toBe(State.Fetch);
	});

	it('is to fetch a torch before coming on, but never instead of a blow that is there to strike', () => {
		expect(next(State.Hunt, able | Lure)).toBe(State.Fetch);
		expect(next(State.Hunt, able | Near | Close | Lure)).toBe(State.Strike);
		expect(next(State.Fetch, able | Near | Busy)).toBe(State.Fetch);
		expect(next(State.Fetch, able | Busy | Struck)).toBe(State.Reel);
	});

	it('is to throw from afar and to strike from near', () => {
		expect(next(State.Hunt, able | Aims)).toBe(State.Hurl);
		expect(next(State.Hunt, able | Aims | Near | Close)).toBe(State.Strike);
		expect(next(State.Hunt, (able | Aims) & ~Turn)).toBe(State.Hunt);
	});

	it('is something whatever holds', () => {
		for (const s of Object.values(State)) for (let on = 0; on < 8192; on++) expect(next(s, on)).toBeGreaterThan(0);
	});
});
