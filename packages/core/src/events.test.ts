import { describe, expect, it, vi } from 'vitest';
import { createEventBus, createSignal } from './events';

describe('createSignal', () => {
	it('notifies on change but not on identical value', () => {
		const s = createSignal(1);
		const fn = vi.fn();
		s.subscribe(fn);
		s.set(1);
		expect(fn).not.toHaveBeenCalled();
		s.set(2);
		expect(fn).toHaveBeenCalledTimes(1);
		expect(s.get()).toBe(2);
		expect(s.peek()).toBe(2);
	});

	it('accepts an updater function', () => {
		const s = createSignal(1);
		s.set((p) => p + 1);
		expect(s.get()).toBe(2);
	});

	it('unsubscribe stops notifications', () => {
		const s = createSignal(0);
		const fn = vi.fn();
		const off = s.subscribe(fn);
		off();
		s.set(1);
		expect(fn).not.toHaveBeenCalled();
	});
});

describe('createEventBus', () => {
	type Ev = { a: number; b: string };

	it('delivers payloads to matching listeners only', () => {
		const bus = createEventBus<Ev>();
		const a = vi.fn();
		const b = vi.fn();
		bus.on('a', a);
		bus.on('b', b);
		bus.emit('a', 1);
		expect(a).toHaveBeenCalledWith(1);
		expect(b).not.toHaveBeenCalled();
	});

	it('on returns an unsubscribe; off removes a listener', () => {
		const bus = createEventBus<Ev>();
		const fn = vi.fn();
		const fn2 = vi.fn();
		bus.on('a', fn)();
		bus.on('a', fn2);
		bus.off('a', fn2);
		bus.emit('a', 1);
		expect(fn).not.toHaveBeenCalled();
		expect(fn2).not.toHaveBeenCalled();
	});

	it('once fires a single time and can be cancelled', () => {
		const bus = createEventBus<Ev>();
		const fn = vi.fn();
		bus.once('a', fn);
		bus.emit('a', 1);
		bus.emit('a', 2);
		expect(fn).toHaveBeenCalledTimes(1);

		const cancelled = vi.fn();
		bus.once('a', cancelled)();
		bus.emit('a', 3);
		expect(cancelled).not.toHaveBeenCalled();
	});

	it('a listener removing itself mid-emit does not skip others', () => {
		const bus = createEventBus<Ev>();
		const second = vi.fn();
		bus.once('a', () => undefined);
		bus.on('a', second);
		bus.emit('a', 1);
		expect(second).toHaveBeenCalledTimes(1);
	});

	it('clear removes everything', () => {
		const bus = createEventBus<Ev>();
		const fn = vi.fn();
		bus.on('a', fn);
		bus.clear();
		bus.emit('a', 1);
		expect(fn).not.toHaveBeenCalled();
	});
});
