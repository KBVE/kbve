// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const toast = vi.hoisted(() => vi.fn());
vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));
vi.mock('@kbve/droid', () => ({ addToast: toast }));

import {
	VMState,
	getPhase,
	getVMState,
	kasmKey,
	kasmWorkspaceOf,
	vmKey,
	vmService as vs,
	type VirtualMachine,
	type VirtualMachineInstance,
} from './vmService';

const NAME = 'windows-builder';

const vm = (printableStatus?: string, conditions?: unknown[]) =>
	({
		metadata: { name: NAME, namespace: 'angelscript', creationTimestamp: '' },
		spec: { runStrategy: 'Manual', template: { spec: { domain: {} } } },
		status: { printableStatus, conditions },
	}) as unknown as VirtualMachine;

const vmi = (phase: string, born = '2026-12-10T00:00:00Z') =>
	({
		metadata: { name: NAME, creationTimestamp: born },
		status: { phase },
	}) as unknown as VirtualMachineInstance;

const kasmDep = (replicas: number, ready: number) => ({
	metadata: { name: 'kasm-vpn' },
	spec: { replicas, template: { spec: { containers: [{ name: 'workspace', image: 'i:1' }] } } },
	status: { readyReplicas: ready },
});

const json = (body: unknown, status = 200) =>
	new Response(JSON.stringify(body), { status });

let vms: unknown[];
let vmis: unknown[];
let calls: { url: string; init?: RequestInit }[];
let override: (url: string, init?: RequestInit) => Response | Error | undefined;

beforeEach(() => {
	vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'Date'] });
	localStorage.clear();
	toast.mockReset();
	calls = [];
	vms = [vm('Stopped')];
	vmis = [];
	override = () => undefined;
	vi.stubGlobal('fetch', async (url: string, init?: RequestInit) => {
		calls.push({ url, init });
		const o = override(url, init);
		if (o instanceof Error) throw o;
		if (o) return o;
		if (init?.method === 'PUT') return new Response('');
		if (url.endsWith('/virtualmachines')) return json({ items: vms });
		if (url.endsWith('/virtualmachineinstances')) return json({ items: vmis });
		return json({ items: [kasmDep(1, 1)] });
	});
	vs.$accessToken.set('t');
	vs.$authState.set('authenticated');
	vs.$vms.set([]);
	vs.$vmis.set([]);
	vs.$kasm.set([]);
	vs.$error.set(null);
	vs.$kasmError.set(null);
	vs.$actions.set({});
	vs.$notices.set({});
});

afterEach(() => {
	vi.useRealTimers();
	vi.unstubAllGlobals();
});

const phase = () => vs.$vmInfos.get()[0].phase;
const wait = (ms: number) => vi.advanceTimersByTimeAsync(ms);

describe('phases', () => {
	it('shows a machine shutting down as stopping while its instance still runs', () => {
		expect(getPhase(vm('Stopping'), vmi('Running'))).toBe('Stopping');
		expect(getVMState(vm('Stopping'), vmi('Running')) & VMState.CAN_STOP).toBe(0);
	});

	it('tells paused and broken machines from running and stopped ones', () => {
		expect(getPhase(vm('Paused'), vmi('Running'))).toBe('Paused');
		expect(getPhase(vm('ErrorUnschedulable'), vmi('Pending'))).toBe('Failed');
		expect(getPhase(vm('Terminating'))).toBe('Stopping');
		expect(getPhase(vm(undefined), vmi('Scheduled'))).toBe('Starting');
		expect(getPhase(vm(undefined))).toBe('Stopped');
		expect(getPhase(vm('SomethingNew'), vmi('Odd'))).toBe('Unknown');
	});

	it('lets a machine stuck on its way up be stopped', () => {
		expect(getVMState(vm('Starting'), vmi('Scheduling')) & VMState.CAN_STOP).toBeTruthy();
		expect(getVMState(vm('ErrorUnschedulable'), vmi('Pending')) & VMState.CAN_STOP).toBeTruthy();
		expect(getVMState(vm('Failed'), vmi('Failed')) & VMState.CAN_START).toBeTruthy();
	});
});

describe('reading', () => {
	it('does not call an answer without a list an empty one', async () => {
		override = () => new Response('<!doctype html>');
		await vs.fetchData();
		expect(vs.$error.get()).toBe('the cluster sent no list');
	});

	it('gates only on the dashboard refusal, not on a cluster 403', async () => {
		override = () => json({ kind: 'Status', message: 'virtualmachines is forbidden' }, 403);
		await vs.fetchData();
		expect(vs.$authState.get()).toBe('authenticated');
		expect(vs.$problems.get()[0]).toContain('virtualmachines is forbidden');

		override = () => json({ error: 'Access restricted', message: 'no' }, 403);
		await vs.fetchData();
		expect(vs.$authState.get()).toBe('forbidden');
	});

	it('says when the workspaces could not be read and still lists machines', async () => {
		override = (u) => (u.includes('/deployments') ? json({ error: 'vm upstream unreachable' }, 502) : undefined);
		await vs.fetchData();
		expect(vs.$vmInfos.get()).toHaveLength(1);
		expect(vs.$problems.get()).toEqual(['Could not read the Kasm workspaces: vm upstream unreachable.']);
	});

	it('gives the reason a machine is not up', async () => {
		vms = [vm('ErrorUnschedulable', [{ type: 'PodScheduled', status: 'False', message: 'Insufficient memory' }])];
		await vs.fetchData();
		expect(vs.$problems.get()).toEqual(['windows-builder is not up: ErrorUnschedulable (Insufficient memory).']);
	});

	it('shares one read between callers', async () => {
		await Promise.all([vs.fetchData(), vs.fetchData()]);
		expect(calls).toHaveLength(3);
	});
});

describe('actions', () => {
	it('follows a start through to running, locking only until the cluster reacts', async () => {
		await vs.fetchData();
		void vs.startVM(NAME);
		await wait(0);
		expect(phase()).toBe('Starting');
		expect(vs.$actions.get()).toEqual({ [vmKey(NAME)]: `start:${NAME}` });

		vms = [vm('Starting')];
		vmis = [vmi('Scheduling')];
		await wait(2500);
		expect(vs.$actions.get()).toEqual({});
		expect(phase()).toBe('Starting');

		await wait(60_000);
		vms = [vm('Running')];
		vmis = [vmi('Running')];
		await wait(2500);
		expect(toast).toHaveBeenLastCalledWith(
			expect.objectContaining({ message: `${NAME} is running`, severity: 'success' }),
		);
		const n = calls.length;
		await wait(60_000);
		expect(calls).toHaveLength(n);
	});

	it('leaves the machine its own grace period', async () => {
		vms = [vm('Running')];
		vmis = [vmi('Running')];
		await vs.fetchData();
		void vs.stopVM(NAME);
		await wait(0);
		const put = calls.find((c) => c.init?.method === 'PUT')!;
		expect(put.url).toMatch(/\/windows-builder\/stop$/);
		expect(put.init?.body).toBeUndefined();
	});

	it('calls a restart done only for a new instance', async () => {
		vms = [vm('Running')];
		vmis = [vmi('Running')];
		await vs.fetchData();
		void vs.restartVM(NAME);
		await wait(10_000);
		expect(toast).toHaveBeenCalledTimes(1);
		vmis = [vmi('Running', '2026-12-10T01:00:00Z')];
		await wait(2500);
		expect(toast).toHaveBeenLastCalledWith(expect.objectContaining({ message: `${NAME} is running` }));
	});

	it('keeps a refusal on screen, in the words of whoever refused', async () => {
		await vs.fetchData();
		override = (_u, init) =>
			init?.method === 'PUT'
				? json({ error: 'Access restricted', message: 'This action requires DASHBOARD_MANAGE permission' }, 403)
				: undefined;
		await vs.startVM(NAME);
		await vs.fetchData();
		expect(vs.$authState.get()).toBe('authenticated');
		expect(vs.$error.get()).toBeNull();
		expect(vs.$actions.get()).toEqual({});
		expect(vs.$problems.get()).toEqual([
			`Could not start ${NAME}: This action requires DASHBOARD_MANAGE permission.`,
		]);
	});

	it('says so when nothing happens, and drops it once something does', async () => {
		await vs.fetchData();
		void vs.startVM(NAME);
		await wait(40_000);
		expect(vs.$actions.get()).toEqual({});
		expect(vs.$problems.get()[0]).toContain('has not reacted');
		vms = [vm('Starting')];
		await wait(2500);
		expect(vs.$problems.get()).toEqual([]);
	});

	const blind = (part = '') => (u: string, init?: RequestInit) =>
		init?.method !== 'PUT' && u.includes(part) ? json({ error: 'vm upstream unreachable' }, 502) : undefined;

	it('does not say a machine ignored a stop it could not see', async () => {
		vms = [vm('Running')];
		vmis = [vmi('Running')];
		await vs.fetchData();
		void vs.stopVM(NAME);
		await wait(0);
		override = blind();
		await wait(40_000);
		expect(vs.$actions.get()).toEqual({});
		const said = vs.$problems.get().join(' ');
		expect(said).not.toContain('has not reacted');
		expect(said).toContain(`Could not see whether ${NAME} reacted to the stop`);

		override = () => undefined;
		await wait(2500);
		expect(vs.$problems.get()).toEqual([`${NAME} has not reacted to the stop yet. You can try again.`]);
		vms = [vm('Stopped')];
		vmis = [];
		await wait(2500);
		expect(vs.$problems.get()).toEqual([]);
		expect(toast).toHaveBeenLastCalledWith(expect.objectContaining({ message: `${NAME} is stopped` }));
	});

	it('does not take a failed read for a failed start', async () => {
		vms = [vm('Failed')];
		await vs.fetchData();
		void vs.startVM(NAME);
		await wait(0);
		override = blind();
		await wait(20_000);
		expect(vs.$actions.get()).toEqual({ [vmKey(NAME)]: `start:${NAME}` });
		override = () => undefined;
		vms = [vm('Running')];
		vmis = [vmi('Running')];
		await wait(2500);
		expect(toast).toHaveBeenLastCalledWith(expect.objectContaining({ message: `${NAME} is running` }));
	});

	it('drops the unseen note once a machine that is still broken is seen again', async () => {
		vms = [vm('Failed')];
		await vs.fetchData();
		void vs.startVM(NAME);
		await wait(0);
		override = blind();
		await wait(40_000);
		expect(vs.$problems.get().join(' ')).toContain('Could not see whether');
		override = () => undefined;
		await wait(2500);
		expect(vs.$problems.get()).toEqual([`${NAME} is not up: Failed.`]);
	});

	it('does not say a machine is slow when it could not be seen', async () => {
		await vs.fetchData();
		void vs.startVM(NAME);
		await wait(0);
		override = blind();
		await wait(6 * 60_000);
		const said = vs.$problems.get().join(' ');
		expect(said).not.toContain('taking longer');
		expect(said).toContain(`Could not see whether ${NAME} reacted to the start`);
	});

	it('says the same of a workspace when only the workspaces cannot be read', async () => {
		await vs.fetchData();
		void vs.scaleKasm('kasm-vpn', 0);
		await wait(0);
		override = blind('/deployments');
		await wait(40_000);
		const said = vs.$problems.get().join(' ');
		expect(said).not.toContain('has not reacted');
		expect(said).toContain('Could not see whether kasm-vpn reacted to the stop');
	});

	it('stops following on sign-out', async () => {
		await vs.fetchData();
		void vs.startVM(NAME);
		await wait(0);
		vs.$accessToken.set(null);
		await wait(2500);
		const n = calls.length;
		await wait(60_000);
		expect(calls).toHaveLength(n);
		expect(vs.$actions.get()).toEqual({});
	});

	it('locks one machine, not the board', async () => {
		await vs.fetchData();
		void vs.startVM(NAME);
		void vs.scaleKasm('kasm-vpn', 0);
		await wait(0);
		expect(Object.keys(vs.$actions.get())).toEqual([vmKey(NAME), kasmKey('kasm-vpn')]);
	});
});

describe('viewers', () => {
	const session = (vm_key: string, viewers: number) => ({
		vm_key,
		viewers,
		controller_viewer_id: null,
		has_primary: false,
		viewers_list: [],
		pending: null,
	});

	it('counts who has a machine open, and keeps the token out of the URL', async () => {
		override = () =>
			json({ sessions: [session(`angelscript/${NAME}`, 2), session('kasm::wss://kasm-vpn-service.kasm.svc.cluster.local:6901/websockify', 1)] });
		expect(await vs.viewersOf(vmKey(NAME))).toBe(2);
		expect(await vs.viewersOf(kasmKey('kasm-vpn'))).toBe(1);
		expect(await vs.viewersOf(vmKey('other'))).toBe(0);
		expect(calls[0].url).not.toContain('token');
	});

	it("counts only the workspace being stopped, not another one's viewers", async () => {
		const ws = (name: string) => `kasm::wss://${name}-service.kasm.svc.cluster.local:6901/websockify`;
		override = () => json({ sessions: [session(ws('kasm-y'), 2)] });
		expect(await vs.viewersOf(kasmKey('kasm-x'))).toBe(0);
		expect(await vs.viewersOf(kasmKey('kasm-y'))).toBe(2);
		expect(kasmWorkspaceOf(`${ws('kasm-x')}?resize=remote`)).toBe('kasm-x');
		expect(kasmWorkspaceOf('angelscript/kasm-x')).toBeNull();
	});

	it('does not take a failed check for nobody', async () => {
		override = () => json({ error: 'x' }, 502);
		expect(await vs.viewersOf(vmKey(NAME))).toBeNull();
	});
});
