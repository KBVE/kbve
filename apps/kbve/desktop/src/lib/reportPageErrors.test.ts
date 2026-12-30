import { afterEach, describe, expect, it, vi } from 'vitest';
import { reportPageErrors } from './reportPageErrors';

describe('reportPageErrors', () => {
	let stop = () => {};
	afterEach(() => stop());

	const rejected = (reason: unknown) =>
		window.dispatchEvent(Object.assign(new Event('unhandledrejection'), { reason }));

	it('sends an uncaught error with its type and stack', () => {
		const send = vi.fn().mockResolvedValue(null);
		stop = reportPageErrors(send);
		const error = new TypeError('x is undefined');
		window.dispatchEvent(new ErrorEvent('error', { error, message: error.message }));
		expect(send).toHaveBeenCalledWith('TypeError', 'x is undefined', error.stack);
	});

	it('sends no text of a rejection that is not an error', () => {
		const send = vi.fn().mockResolvedValue(null);
		stop = reportPageErrors(send);
		rejected('Could not say: my doctor called');
		expect(send).toHaveBeenCalledWith('Error', '', '');
	});

	it('stays quiet when the backend cannot take the report', async () => {
		const send = vi.fn().mockRejectedValue(new Error('no backend'));
		stop = reportPageErrors(send);
		rejected(new Error('first'));
		await new Promise((r) => setTimeout(r));
		expect(send).toHaveBeenCalledTimes(1);
	});
});
