import { describe, expect, it } from 'vitest';
import { moved } from './mouse';

const event = (movementX: number, movementY: number, parts?: [number, number][]) =>
	({ movementX, movementY, ...(parts && { getCoalescedEvents: () => parts.map(([x, y]) => ({ movementX: x, movementY: y })) }) }) as unknown as PointerEvent;

describe('how far the mouse went', () => {
	it('is all of the moves where a browser tells only of the last', () => {
		expect(moved(event(3, -1, [[10, 2], [7, 0], [3, -1]]))).toEqual([20, 1]);
	});

	it('is not counted twice where the browser adds them up', () => {
		expect(moved(event(20, 1, [[10, 2], [7, 0], [3, -1]]))).toEqual([20, 1]);
	});

	it('is what the event says where it has no parts', () => {
		expect(moved(event(5, 6))).toEqual([5, 6]);
		expect(moved(event(5, 6, []))).toEqual([5, 6]);
		expect(moved(event(5, 6, [[5, 6]]))).toEqual([5, 6]);
	});
});
