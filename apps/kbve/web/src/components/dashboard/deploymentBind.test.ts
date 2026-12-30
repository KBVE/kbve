// @vitest-environment jsdom
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { atom } from 'nanostores';

vi.mock('./vmService', () => ({
	vmService: { $accessToken: atom<string | null>(null) },
}));

import { vmService } from './vmService';
import { deploymentHistoryService as svc } from './deploymentHistoryService';
import { bindDeploymentHistory } from './deploymentBind';

const FRAME = `
<section>
	<div data-dh-controls hidden>
		<input type="checkbox" data-dh-live-only />
		<button data-dh-refresh disabled><svg></svg></button>
	</div>
	<div data-dh-stat="total">—</div><div data-dh-stat="live">—</div>
	<div data-dh-stat="credits">—</div><div data-dh-stat="latest">—</div>
	<div data-dh-error hidden></div>
	<table><tbody data-dh-rows></tbody></table>
</section>`;

const tick = () => new Promise((r) => setTimeout(r, 0));

describe('bindDeploymentHistory', () => {
	let root: HTMLElement;
	let refresh: ReturnType<typeof vi.spyOn>;

	beforeEach(() => {
		document.body.innerHTML = FRAME;
		root = document.body.firstElementChild as HTMLElement;
		vmService.$accessToken.set(null);
		svc.$error.set(null);
		svc.$rows.set([]);
		svc.$stats.set(null);
		svc.$liveOnly.set(false);
		refresh = vi.spyOn(svc, 'refresh').mockResolvedValue();
	});

	it('keeps controls hidden and does not fetch while signed out', async () => {
		const off = bindDeploymentHistory(root);
		expect(root.querySelector<HTMLElement>('[data-dh-controls]')!.hidden).toBe(true);
		expect(refresh).not.toHaveBeenCalled();
		off();
	});

	it('fetches once a token arrives and shows the controls', async () => {
		const off = bindDeploymentHistory(root);
		vmService.$accessToken.set('tok');
		await tick();
		expect(refresh).toHaveBeenCalledWith('tok');
		expect(root.querySelector<HTMLElement>('[data-dh-controls]')!.hidden).toBe(false);
		off();
	});

	it('refetches on the refresh button and on the live-only toggle', async () => {
		vmService.$accessToken.set('tok');
		const off = bindDeploymentHistory(root);
		refresh.mockClear();
		root.querySelector<HTMLButtonElement>('[data-dh-refresh]')!.click();
		expect(refresh).toHaveBeenCalledTimes(1);
		const box = root.querySelector<HTMLInputElement>('[data-dh-live-only]')!;
		box.checked = true;
		box.dispatchEvent(new Event('change'));
		expect(svc.$liveOnly.get()).toBe(true);
		expect(refresh).toHaveBeenCalledTimes(2);
		off();
	});

	it('surfaces errors and disables refresh while loading', async () => {
		const off = bindDeploymentHistory(root);
		svc.$error.set('stats 500: boom');
		svc.$loading.set(true);
		await tick();
		const err = root.querySelector<HTMLElement>('[data-dh-error]')!;
		expect(err.hidden).toBe(false);
		expect(err.textContent).toBe('stats 500: boom');
		expect(root.querySelector<HTMLButtonElement>('[data-dh-refresh]')!.disabled).toBe(true);
		svc.$loading.set(false);
		off();
	});

	it('does not call the history empty after a failed fetch or under the live filter', async () => {
		const off = bindDeploymentHistory(root);
		const rows = root.querySelector('[data-dh-rows]')!;
		expect(rows.textContent).toContain('No deployments yet');
		svc.$error.set('deployments 500: boom');
		await tick();
		expect(rows.textContent).toBe('');
		svc.$error.set(null);
		svc.$liveOnly.set(true);
		await tick();
		expect(rows.textContent).toContain('No live deployments');
		off();
	});

	it('stops reacting after unbind', async () => {
		const off = bindDeploymentHistory(root);
		off();
		refresh.mockClear();
		vmService.$accessToken.set('tok');
		await tick();
		expect(refresh).not.toHaveBeenCalled();
	});
});
