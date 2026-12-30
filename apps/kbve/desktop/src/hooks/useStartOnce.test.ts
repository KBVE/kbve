import { describe, expect, it } from 'vitest';
import { act, renderHook } from '@testing-library/react';
import { useStartOnce } from './useStartOnce';

describe('useStartOnce', () => {
	it('drops a second start while the first runs and just after', async () => {
		const { result } = renderHook(() => useStartOnce());
		let calls = 0;
		let finish: () => void = () => undefined;
		const start = () =>
			new Promise<void>((resolve) => {
				calls += 1;
				finish = resolve;
			});
		await act(async () => {
			const first = result.current('#7', start);
			void result.current('#7', start);
			finish();
			await first;
		});
		await act(() => result.current('#7', start));
		expect(calls).toBe(1);
		await act(async () => {
			const other = result.current('!7', start);
			finish();
			await other;
		});
		expect(calls).toBe(2);
	});
});
