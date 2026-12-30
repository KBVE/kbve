import { atom, computed } from 'nanostores';
import { initSupa, getSupa } from '@/lib/supa';
import { loadedGateway } from '@/lib/supa-config';
import { addToast } from '@kbve/droid';
import type { UpstreamProbe } from '@kbve/proto/platform-schema';
import {
	MachineListSchema,
	VncControlResponseSchema,
	VncSessionSchema,
	VncSessionsSchema,
	type MachineCard,
	type VncActionValue,
	type VncControlRequest,
	type VncSession,
} from '@kbve/proto/vm-schema';

function capitalize(s: string): string {
	return s.length === 0 ? s : s[0].toUpperCase() + s.slice(1);
}

export type AuthState =
	| 'loading'
	| 'authenticated'
	| 'unauthenticated'
	| 'forbidden';

export type VMPhase =
	| 'Running'
	| 'Stopped'
	| 'Starting'
	| 'Stopping'
	| 'Paused'
	| 'Migrating'
	| 'Failed'
	| 'Unknown';

export const VMState = {
	EXISTS: 0b0000_0001,
	RUNNING: 0b0000_0010,
	TRANSITIONING: 0b0000_0100,
	CAN_START: 0b0000_1000,
	CAN_STOP: 0b0001_0000,
	CAN_RESTART: 0b0010_0000,
	CAN_CONNECT: 0b0100_0000,
	ERROR: 0b1000_0000,
} as const;

export type VMStateFlags = number;

/** VM `printableStatus` values, then the VMI phases that stand in without one. */
const PHASES: Record<string, VMPhase> = {
	Running: 'Running',
	Stopped: 'Stopped',
	Starting: 'Starting',
	Provisioning: 'Starting',
	WaitingForVolumeBinding: 'Starting',
	Stopping: 'Stopping',
	Terminating: 'Stopping',
	Paused: 'Paused',
	Migrating: 'Migrating',
	WaitingForReceiver: 'Migrating',
	CrashLoopBackOff: 'Failed',
	ErrorUnschedulable: 'Failed',
	ErrImagePull: 'Failed',
	ImagePullBackOff: 'Failed',
	ErrorPvcNotFound: 'Failed',
	DataVolumeError: 'Failed',

	Pending: 'Starting',
	Scheduling: 'Starting',
	Scheduled: 'Starting',
	Succeeded: 'Stopped',
	Failed: 'Failed',
};

const PHASE_STATE: Record<VMPhase, VMStateFlags> = {
	Running:
		VMState.EXISTS |
		VMState.RUNNING |
		VMState.CAN_STOP |
		VMState.CAN_RESTART |
		VMState.CAN_CONNECT,
	Stopped: VMState.EXISTS | VMState.CAN_START,
	Starting: VMState.EXISTS | VMState.TRANSITIONING,
	Stopping: VMState.EXISTS | VMState.TRANSITIONING,
	Paused:
		VMState.EXISTS |
		VMState.RUNNING |
		VMState.CAN_STOP |
		VMState.CAN_RESTART,
	Migrating:
		VMState.EXISTS |
		VMState.RUNNING |
		VMState.TRANSITIONING |
		VMState.CAN_CONNECT,
	Failed: VMState.EXISTS | VMState.ERROR,
	Unknown: VMState.EXISTS,
};

export interface VirtualMachine {
	metadata: {
		name: string;
		namespace: string;
		creationTimestamp: string;
		labels?: Record<string, string>;
	};
	spec: {
		running?: boolean;
		runStrategy?: string;
		template: {
			spec: {
				domain: {
					cpu?: {
						cores?: number;
						sockets?: number;
						threads?: number;
					};
					resources?: {
						requests?: { memory?: string; cpu?: string };
						limits?: { memory?: string; cpu?: string };
					};
					memory?: { guest?: string };
					machine?: { type?: string };
					devices?: {
						disks?: Array<{
							name: string;
							disk?: { bus?: string };
							cdrom?: { bus?: string };
							bootOrder?: number;
						}>;
					};
					features?: {
						hyperv?: Record<string, unknown>;
						acpi?: { enabled?: boolean };
					};
				};
				volumes?: Array<{
					name: string;
					persistentVolumeClaim?: { claimName: string };
					containerDisk?: { image: string };
					dataVolume?: { name: string };
				}>;
			};
		};
	};
	status?: {
		created?: boolean;
		ready?: boolean;
		printableStatus?: string;
		conditions?: VMCondition[];
	};
}

export interface VMCondition {
	type: string;
	status: string;
	reason?: string;
	message?: string;
	lastTransitionTime?: string;
}

export interface VirtualMachineInstance {
	metadata: {
		name: string;
		namespace: string;
		creationTimestamp: string;
	};
	status: {
		phase: string;
		conditions?: VMCondition[];
		nodeName?: string;
		guestOSInfo?: {
			name?: string;
			id?: string;
			version?: string;
			prettyName?: string;
		};
		interfaces?: Array<{
			ipAddress?: string;
			mac?: string;
			name: string;
		}>;
		migrationState?: {
			completed?: boolean;
			targetNode?: string;
		};
	};
	spec: {
		domain: {
			cpu?: { cores?: number; sockets?: number; threads?: number };
			resources?: {
				requests?: { memory?: string; cpu?: string };
				limits?: { memory?: string; cpu?: string };
			};
			memory?: { guest?: string };
		};
	};
}

export interface VMInfo {
	vm: VirtualMachine;
	vmi?: VirtualMachineInstance;
	phase: VMPhase;
	state: VMStateFlags;
	osType: 'windows' | 'macos' | 'linux' | 'unknown';
	uptimeMinutes?: number;
	/** Runner label from VM labels (e.g. "UE5-Win") — signals KEDA-managed */
	runnerLabel?: string;
	isKedaManaged: boolean;
	mayHaveActiveJob: boolean;
}

export interface KasmDeployment {
	metadata: { name: string };
	spec: {
		replicas?: number;
		template: { spec: { containers: { name: string; image: string }[] } };
	};
	status?: { readyReplicas?: number };
}

export type KasmPhase = 'Running' | 'Stopped' | 'Starting';

export interface KasmInfo {
	name: string;
	image: string;
	phase: KasmPhase;
	vpn: boolean;
}

export function kasmInfo(d: KasmDeployment): KasmInfo {
	const containers = d.spec.template.spec.containers;
	const replicas = d.spec.replicas ?? 0;
	const ready = d.status?.readyReplicas ?? 0;
	return {
		name: d.metadata.name,
		image: containers.find((c) => c.name === 'workspace')?.image ?? '',
		phase: replicas === 0 ? 'Stopped' : ready > 0 ? 'Running' : 'Starting',
		vpn: containers.some((c) => c.name === 'gluetun'),
	};
}

interface CachedData {
	ts: number;
	vms: VirtualMachine[];
	vmis: VirtualMachineInstance[];
}

const CACHE_KEY = 'cache:kubevirt:vms';
const CACHE_TTL_MS = 30 * 1000;
const PROXY_BASE = '/dashboard/vm/proxy';
const VM_NAMESPACE = 'angelscript';
const KASM_NAMESPACE = 'kasm';
const REFRESH_INTERVAL_MS = 15 * 1000;
const POLL_MS = 2500;
/** The longest an action holds its machine's buttons without KubeVirt reacting. */
const LOCK_MS = 30 * 1000;
/** A machine that was Failed when asked to start still reads Failed for a while. */
const SETTLE_MS = 15 * 1000;
const FOLLOW_MS = 5 * 60 * 1000;
const VIBESHINE_STATUS = '/api/v1/vibeshine/status';

class ApiError extends Error {
	constructor(
		message: string,
		/** The dashboard's own permission check refused, not the cluster. */
		readonly restricted: boolean,
		readonly status: number,
	) {
		super(message);
		this.name = 'ApiError';
	}
}

async function refusal(resp: Response): Promise<ApiError> {
	const text = await resp.text().catch(() => '');
	let j: { message?: string; error?: string } | null = null;
	try {
		j = JSON.parse(text);
	} catch {
		/* not JSON */
	}
	const why =
		resp.status === 401
			? 'your session has expired'
			: j?.message || j?.error || `HTTP ${resp.status}`;
	return new ApiError(
		why,
		resp.status === 403 && j?.error === 'Access restricted',
		resp.status,
	);
}

export function reasonOf(e: unknown): string {
	if (!(e instanceof Error)) return 'unknown error';
	if (e.name === 'TimeoutError') return 'no answer after 15 seconds';
	if (e instanceof TypeError) return 'the network request failed';
	return e.message;
}

export async function request(
	token: string,
	url: string,
	method = 'GET',
	body?: unknown,
): Promise<string> {
	const headers: Record<string, string> = {
		Authorization: `Bearer ${token}`,
	};
	const opts: RequestInit = {
		method,
		headers,
		signal: AbortSignal.timeout(15000),
	};
	if (body !== undefined) {
		headers['Content-Type'] = 'application/json';
		opts.body = JSON.stringify(body);
	}
	const resp = await fetch(url, opts);
	if (!resp.ok) throw await refusal(resp);
	return resp.text();
}

/** `path` with a one-use ticket: the session token itself never goes in a URL. */
export async function ticketed(token: string, path: string): Promise<string> {
	const { ticket } = JSON.parse(await request(token, '/dashboard/tickets', 'POST', { path }));
	if (!ticket) throw new Error('the server gave no ticket');
	return `${path}?ticket=${encodeURIComponent(ticket)}`;
}

async function list<T>(token: string, path: string): Promise<T[]> {
	const text = await request(token, `${PROXY_BASE}${path}`);
	let items: unknown;
	try {
		items = JSON.parse(text).items;
	} catch {
		/* not JSON */
	}
	if (!Array.isArray(items)) throw new Error('the cluster sent no list');
	return items as T[];
}

const fetchVMs = (token: string) =>
	list<VirtualMachine>(
		token,
		`/apis/kubevirt.io/v1/namespaces/${VM_NAMESPACE}/virtualmachines`,
	);

const fetchVMIs = (token: string) =>
	list<VirtualMachineInstance>(
		token,
		`/apis/kubevirt.io/v1/namespaces/${VM_NAMESPACE}/virtualmachineinstances`,
	);

const fetchKasm = (token: string) =>
	list<KasmDeployment>(
		token,
		`/apis/apps/v1/namespaces/${KASM_NAMESPACE}/deployments?labelSelector=app.kubernetes.io/part-of=kasm`,
	);

export function detectOS(vm: VirtualMachine): VMInfo['osType'] {
	const name = vm.metadata.name.toLowerCase();
	const labels = vm.metadata.labels ?? {};
	const osLabel = (
		labels['os'] ??
		labels['kubevirt.io/os'] ??
		''
	).toLowerCase();

	if (
		name.includes('windows') ||
		name.includes('win') ||
		osLabel === 'windows'
	)
		return 'windows';
	if (name.includes('mac') || name.includes('darwin') || osLabel === 'macos')
		return 'macos';
	if (name.includes('linux') || osLabel === 'linux') return 'linux';
	return 'unknown';
}

/** Whether an instance is up or coming up, so a stop has something to act on. */
const live = (vmi?: VirtualMachineInstance) =>
	!!vmi && vmi.status?.phase !== 'Succeeded' && vmi.status?.phase !== 'Failed';

/** The VM's own status leads: while a machine shuts down its instance still
 *  reads Running. */
export function getPhase(
	vm: VirtualMachine,
	vmi?: VirtualMachineInstance,
): VMPhase {
	const status = PHASES[vm.status?.printableStatus ?? ''];
	if (status) return status;
	const phase = PHASES[vmi?.status?.phase ?? ''];
	if (phase) return phase;
	if (vmi) return 'Unknown';
	if (vm.spec.running === false) return 'Stopped';
	if (vm.spec.runStrategy === 'Manual' && !vm.status?.ready) return 'Stopped';
	return 'Unknown';
}

export function getVMState(
	vm: VirtualMachine,
	vmi?: VirtualMachineInstance,
): VMStateFlags {
	const phase = getPhase(vm, vmi);
	const state = PHASE_STATE[phase];
	if (phase === 'Starting' && live(vmi)) return state | VMState.CAN_STOP;
	if (phase === 'Failed')
		return state | (live(vmi) ? VMState.CAN_STOP : VMState.CAN_START);
	return state;
}

/** Why a machine is not up, in KubeVirt's words. */
export function failureReason(
	vm: VirtualMachine,
	vmi?: VirtualMachineInstance,
): string {
	const all = [
		...(vm.status?.conditions ?? []),
		...(vmi?.status?.conditions ?? []),
	];
	const said = (type: string, status: string) =>
		all.find((c) => c.type === type && c.status === status && c.message)
			?.message;
	return (
		said('Failure', 'True') ??
		said('PodScheduled', 'False') ??
		said('Ready', 'False') ??
		''
	);
}

export function phaseColor(phase: VMPhase): string {
	switch (phase) {
		case 'Running':
			return '#22c55e';
		case 'Stopped':
			return '#6b7280';
		case 'Starting':
		case 'Migrating':
			return '#f59e0b';
		case 'Stopping':
			return '#ef4444';
		case 'Paused':
			return '#8b5cf6';
		default:
			return '#6b7280';
	}
}

export function getCPUCores(vm: VirtualMachine): number {
	const cpu = vm.spec.template.spec.domain.cpu;
	return (cpu?.cores ?? 1) * (cpu?.sockets ?? 1) * (cpu?.threads ?? 1);
}

export function getMemory(vm: VirtualMachine): string {
	return (
		vm.spec.template.spec.domain.memory?.guest ??
		vm.spec.template.spec.domain.resources?.requests?.memory ??
		'?'
	);
}

export function getDisks(
	vm: VirtualMachine,
): Array<{ name: string; type: string; source: string }> {
	const disks = vm.spec.template.spec.domain.devices?.disks ?? [];
	const volumes = vm.spec.template.spec.volumes ?? [];

	return disks.map((d) => {
		const vol = volumes.find((v) => v.name === d.name);
		let type = 'unknown';
		let source = '';
		if (vol?.persistentVolumeClaim) {
			type = 'PVC';
			source = vol.persistentVolumeClaim.claimName;
		} else if (vol?.containerDisk) {
			type = 'Container';
			source =
				vol.containerDisk.image.split('/').pop() ??
				vol.containerDisk.image;
		} else if (vol?.dataVolume) {
			type = 'DataVolume';
			source = vol.dataVolume.name;
		}
		return { name: d.name, type, source };
	});
}

function loadCache(): CachedData | null {
	try {
		const raw = localStorage.getItem(CACHE_KEY);
		if (!raw) return null;
		const parsed: CachedData = JSON.parse(raw);
		if (Date.now() - parsed.ts > CACHE_TTL_MS) return null;
		return parsed;
	} catch {
		return null;
	}
}

function saveCache(
	vms: VirtualMachine[],
	vmis: VirtualMachineInstance[],
): void {
	try {
		localStorage.setItem(
			CACHE_KEY,
			JSON.stringify({ ts: Date.now(), vms, vmis }),
		);
	} catch {
		// ignore
	}
}

/** A machine's key in the maps below; a Kasm workspace may share a VM's name. */
export const vmKey = (name: string) => `vm/${name}`;
export const kasmKey = (name: string) => `kasm/${name}`;

/** desktop-proxy keys a Kasm session `kasm::{upstream url}`; the upstream is `<workspace>-service`. */
export function kasmWorkspaceOf(sessionKey: string): string | null {
	if (!sessionKey.startsWith('kasm::')) return null;
	try {
		const host = new URL(sessionKey.slice('kasm::'.length)).hostname;
		return host.split('.')[0].replace(/-service$/, '') || null;
	} catch {
		return null;
	}
}

interface Notice {
	text: string;
	/** Shown only while the machine is still in this phase. */
	phase: string;
}

/** What a follow-up poll found: nothing yet, on its way, there, or broken. */
type Step = 'waiting' | 'moving' | 'done' | 'failed';

/** `status` 0 is no answer; 200 without `ok` is this connection being refused. */
export interface ControlAnswer {
	ok: boolean;
	status: number;
	why: string;
}

class VMService {
	public readonly $authState = atom<AuthState>('loading');
	public readonly $accessToken = atom<string | null>(null);

	public readonly $vms = atom<VirtualMachine[]>([]);
	public readonly $vmis = atom<VirtualMachineInstance[]>([]);
	public readonly $kasm = atom<KasmDeployment[]>([]);
	/** True only on the initial load (before any data arrives). */
	public readonly $loading = atom<boolean>(true);
	/** True whenever a background poll is in flight. Drives the top bar. */
	public readonly $refreshing = atom<boolean>(false);
	public readonly $error = atom<string | null>(null);
	public readonly $lastUpdated = atom<Date | null>(null);
	/** By machine key: "<action>:<name>" until the cluster reacts. */
	public readonly $actions = atom<Record<string, string>>({});
	public readonly $notices = atom<Record<string, Notice>>({});
	public readonly $kasmError = atom<string | null>(null);
	/** The physical host's reachability; undefined until asked, null unknown. */
	public readonly $host = atom<UpstreamProbe | null | undefined>(undefined);
	/** The inventory's Vibeshine hosts; null until the first answer. */
	public readonly $hosts = atom<MachineCard[] | null>(null);
	public readonly $hostsError = atom<string | null>(null);
	public readonly $vncTarget = atom<string | null>(null);
	public readonly $guacTarget = atom<string | null>(null);

	public readonly $vmInfos = computed(
		[this.$vms, this.$vmis, this.$actions],
		(vms, vmis, actions): VMInfo[] =>
			vms.map((vm) => {
				const vmi = vmis.find(
					(i) => i.metadata.name === vm.metadata.name,
				);
				let state = getVMState(vm, vmi);
				let phase = getPhase(vm, vmi);

				const action =
					actions[vmKey(vm.metadata.name)]?.split(':')[0];
				if (action) {
					phase = action === 'stop' ? 'Stopping' : 'Starting';
					state = PHASE_STATE[phase];
				}

				const labels = vm.metadata.labels ?? {};
				const runnerLabel =
					labels['runner'] ??
					labels['github-actions-runner'] ??
					labels['actions-runner'] ??
					undefined;
				const isKedaManaged = !!runnerLabel;

				let uptimeMinutes: number | undefined;
				if (vmi?.metadata.creationTimestamp && phase === 'Running') {
					const created = new Date(
						vmi.metadata.creationTimestamp,
					).getTime();
					uptimeMinutes = Math.floor((Date.now() - created) / 60000);
				}

				// A KEDA-managed VM running for < 30 min likely has an active job
				const mayHaveActiveJob =
					isKedaManaged &&
					phase === 'Running' &&
					uptimeMinutes !== undefined &&
					uptimeMinutes < 30;

				return {
					vm,
					vmi,
					phase,
					state,
					osType: detectOS(vm),
					uptimeMinutes,
					runnerLabel,
					isKedaManaged,
					mayHaveActiveJob,
				};
			}),
	);

	public readonly $kasmInfos = computed([this.$kasm], (ds) => ds.map(kasmInfo));

	public readonly $runningCount = computed(
		[this.$vmInfos],
		(infos) => infos.filter((i) => i.phase === 'Running').length,
	);

	public readonly $totalCount = computed(
		[this.$vmInfos],
		(infos) => infos.length,
	);

	/** What is wrong right now, one line each, worst first. */
	public readonly $problems = computed(
		[
			this.$error,
			this.$kasmError,
			this.$hostsError,
			this.$vmInfos,
			this.$kasmInfos,
			this.$notices,
		],
		(error, kasmError, hostsError, vms, kasm, notices): string[] => {
			const out: string[] = [];
			if (error)
				out.push(
					`Could not read the machines: ${error}. Anything below may be out of date.`,
				);
			else if (kasmError)
				out.push(`Could not read the Kasm workspaces: ${kasmError}.`);
			if (hostsError)
				out.push(`Could not read the machine inventory: ${hostsError}.`);
			for (const i of vms) {
				if (i.phase !== 'Failed') continue;
				const why = failureReason(i.vm, i.vmi);
				out.push(
					`${i.vm.metadata.name} is not up: ${i.vm.status?.printableStatus ?? 'Failed'}${why ? ` (${why})` : ''}.`,
				);
			}
			const phases = new Map<string, string>([
				...vms.map((i) => [vmKey(i.vm.metadata.name), i.phase] as const),
				...kasm.map((k) => [kasmKey(k.name), k.phase] as const),
			]);
			for (const [key, n] of Object.entries(notices))
				if (phases.get(key) === n.phase) out.push(n.text);
			return out;
		},
	);

	private _inFlight: Promise<void> | null = null;
	private _runs = new Map<string, number>();
	private _refreshInterval: ReturnType<typeof setInterval> | undefined;

	public async initAuth(): Promise<void> {
		try {
			await initSupa();
			// initSupa leaves the gateway unloaded only when the peek proved no
			// session is stored; getSession() would load it just to say so.
			if (!loadedGateway.current) {
				this.$authState.set('unauthenticated');
				return;
			}
			const supa = getSupa();
			const sessionResult = await supa.getSession().catch(() => null);
			const session = sessionResult?.session ?? null;

			if (!session?.access_token) {
				this.$authState.set('unauthenticated');
				return;
			}

			this.$accessToken.set(session.access_token as string);
			this.$authState.set('authenticated');
		} catch {
			this.$authState.set('unauthenticated');
		}
	}

	/** Calls made while a read is out share it, so answers cannot land out of order. */
	public fetchData(): Promise<void> {
		this._inFlight ??= this._fetch().finally(() => {
			this._inFlight = null;
		});
		return this._inFlight;
	}

	private async _fetch(): Promise<void> {
		const token = this.$accessToken.get();
		if (!token) return;

		this.$refreshing.set(true);
		try {
			let kasmError: string | null = null;
			const [vms, vmis, kasm] = await Promise.all([
				fetchVMs(token),
				fetchVMIs(token),
				fetchKasm(token).catch((e) => {
					kasmError = reasonOf(e);
					return this.$kasm.get();
				}),
			]);
			if (!this.$accessToken.get()) return;
			this.$vms.set(vms);
			this.$vmis.set(vmis);
			this.$kasm.set(kasm);
			this.$kasmError.set(kasmError);
			this.$error.set(null);
			this.$lastUpdated.set(new Date());
			saveCache(vms, vmis);
		} catch (e: unknown) {
			if (e instanceof ApiError && e.restricted) {
				this.$authState.set('forbidden');
				return;
			}
			this.$error.set(reasonOf(e));
		} finally {
			this.$loading.set(false);
			this.$refreshing.set(false);
		}
	}

	public async fetchHost(): Promise<void> {
		const token = this.$accessToken.get();
		if (!token) return;
		try {
			const probe = JSON.parse(await request(token, VIBESHINE_STATUS));
			this.$host.set(typeof probe?.reachable === 'boolean' ? probe : null);
		} catch {
			this.$host.set(null);
		}
	}

	public async fetchHosts(): Promise<void> {
		try {
			const { machines } = MachineListSchema.parse(
				await getSupa().rpc('kbve_machine_list'),
			);
			this.$hosts.set(machines.filter((m) => m.kind === 'vibeshine_host'));
			this.$hostsError.set(null);
		} catch (e) {
			this.$hostsError.set(reasonOf(e));
		}
	}

	/** How many browsers have the machine's screen open; null if it cannot be told.
	 *  Kasm viewers are counted together: the hub does not know their workspace. */
	public async viewersOf(key: string): Promise<number | null> {
		const token = this.$accessToken.get();
		if (!token) return null;
		try {
			const { sessions } = VncSessionsSchema.parse(
				JSON.parse(await request(token, '/dashboard/vm/vnc-sessions')),
			);
			const mine = key.startsWith('kasm/')
				? (k: string) => kasmWorkspaceOf(k) === key.slice('kasm/'.length)
				: (k: string) => k === `${VM_NAMESPACE}/${key.slice('vm/'.length)}`;
			return sessions
				.filter((s) => mine(s.vm_key))
				.reduce((n, s) => n + s.viewers, 0);
		} catch {
			return null;
		}
	}

	private _vm(name: string) {
		const vm = this.$vms.get().find((v) => v.metadata.name === name);
		const vmi = this.$vmis.get().find((i) => i.metadata.name === name);
		return {
			phase: vm ? getPhase(vm, vmi) : null,
			born: vmi?.metadata.creationTimestamp,
		};
	}

	private _kasmPhase(name: string): KasmPhase | null {
		return (
			this.$kasmInfos.get().find((k) => k.name === name)?.phase ?? null
		);
	}

	public loadCacheAndFetch(): void {
		const token = this.$accessToken.get();
		if (!token) return;

		const cached = loadCache();
		if (cached) {
			this.$vms.set(cached.vms);
			this.$vmis.set(cached.vmis);
			this.$lastUpdated.set(new Date(cached.ts));
			this.$loading.set(false);
		}

		void this.fetchData();
		void this.fetchHost();
		void this.fetchHosts();
		this._startAutoRefresh();
	}

	public refresh(): void {
		const token = this.$accessToken.get();
		if (token) {
			this.$loading.set(true);
			void this.fetchData();
			void this.fetchHost();
			void this.fetchHosts();
		}
	}

	public async startVM(name: string): Promise<void> {
		await this._vmAction(name, 'start');
	}

	public async stopVM(name: string): Promise<void> {
		await this._vmAction(name, 'stop');
	}

	public async restartVM(name: string): Promise<void> {
		await this._vmAction(name, 'restart');
	}

	private async _vmAction(
		name: string,
		action: 'start' | 'stop' | 'restart',
	): Promise<void> {
		const before = this._vm(name);
		await this._act(
			vmKey(name),
			name,
			action,
			`${action}:${name}`,
			// No body: a grace period here would override the machine's own.
			(token) =>
				request(
					token,
					`${PROXY_BASE}/apis/subresources.kubevirt.io/v1/namespaces/${VM_NAMESPACE}/virtualmachines/${name}/${action}`,
					'PUT',
				),
			() => {
				const now = this._vm(name);
				const reborn = !!now.born && now.born !== before.born;
				if (action === 'stop' && now.phase === 'Stopped') return 'done';
				if (action === 'start' && now.phase === 'Running') return 'done';
				if (action === 'restart' && reborn && now.phase === 'Running')
					return 'done';
				if (action !== 'stop' && now.phase === 'Failed') return 'failed';
				return now.phase === before.phase ? 'waiting' : 'moving';
			},
			() => this._vm(name).phase,
			() => !this.$error.get(),
		);
	}

	public async scaleKasm(name: string, replicas: 0 | 1): Promise<void> {
		const before = this._kasmPhase(name);
		const action = replicas ? 'start' : 'stop';
		await this._act(
			kasmKey(name),
			name,
			action,
			`kasm-${action}:${name}`,
			(token) =>
				request(token, `/dashboard/kasm/scale/${name}`, 'PUT', {
					replicas,
				}),
			() => {
				const now = this._kasmPhase(name);
				if (now === (replicas ? 'Running' : 'Stopped')) return 'done';
				return now === before ? 'waiting' : 'moving';
			},
			() => this._kasmPhase(name),
			() => !this.$error.get() && !this.$kasmError.get(),
		);
	}

	private async _act(
		key: string,
		name: string,
		action: 'start' | 'stop' | 'restart',
		label: string,
		send: (token: string) => Promise<unknown>,
		step: () => Step,
		phase: () => string | null,
		/** Whether the last read reached this machine; `step` means nothing without it. */
		seen: () => boolean,
	): Promise<void> {
		const token = this.$accessToken.get();
		if (!token || this.$actions.get()[key]) return;

		const run = (this._runs.get(key) ?? 0) + 1;
		this._runs.set(key, run);
		this._notice(key, null);
		this.$actions.set({ ...this.$actions.get(), [key]: label });
		const toast = (
			message: string,
			severity: 'info' | 'success' | 'error',
		) =>
			addToast({
				id: `${key}-${action}-${severity}-${Date.now()}`,
				message,
				severity,
				duration: severity === 'error' ? 5000 : 3000,
			});

		try {
			await send(token);
		} catch (e) {
			const text = `Could not ${action} ${name}: ${reasonOf(e)}.`;
			toast(text, 'error');
			this._unlock(key);
			this._notice(key, { text, phase: phase() ?? '' });
			void this.fetchData();
			return;
		}
		toast(`${capitalize(action)} sent to ${name}`, 'info');

		const unseen = () =>
			this._notice(key, {
				text: `Could not see whether ${name} reacted to the ${action}: the last read of the cluster failed.`,
				phase: phase() ?? '',
			});

		let blind = false;
		const t0 = Date.now();
		while (Date.now() - t0 < FOLLOW_MS) {
			await new Promise((r) => setTimeout(r, POLL_MS));
			if (this._runs.get(key) !== run) return;
			if (!this.$accessToken.get()) return this._unlock(key);
			await this.fetchData();
			if (this._runs.get(key) !== run) return;

			const waited = Date.now() - t0;
			if (!seen()) {
				blind = true;
				if (waited > LOCK_MS) {
					this._unlock(key);
					unseen();
				}
				continue;
			}
			if (blind) this._notice(key, null);
			blind = false;
			const s = step();
			if (s === 'failed' && waited < SETTLE_MS) continue;
			if (s !== 'waiting' || waited > LOCK_MS) this._unlock(key);
			if (s === 'failed') return;
			if (s === 'done') {
				this._notice(key, null);
				toast(`${name} is ${action === 'stop' ? 'stopped' : 'running'}`, 'success');
				return;
			}
			if (waited > LOCK_MS && s === 'waiting')
				this._notice(key, {
					text: `${name} has not reacted to the ${action} yet. You can try again.`,
					phase: phase() ?? '',
				});
		}
		if (!seen()) return unseen();
		this._notice(key, {
			text: `${name} is taking longer than ${FOLLOW_MS / 60_000} minutes to ${action}.`,
			phase: phase() ?? '',
		});
	}

	private _unlock(key: string): void {
		const { [key]: was, ...rest } = this.$actions.get();
		if (was) this.$actions.set(rest);
	}

	private _notice(key: string, notice: Notice | null): void {
		const { [key]: was, ...rest } = this.$notices.get();
		if (notice) this.$notices.set({ ...rest, [key]: notice });
		else if (was) this.$notices.set(rest);
	}

	public openVNC(name: string): void {
		this.$vncTarget.set(name);
	}

	public closeVNC(): void {
		this.$vncTarget.set(null);
	}

	public openGuac(name: string): void {
		this.$guacTarget.set(name);
	}

	public closeGuac(): void {
		this.$guacTarget.set(null);
	}

	public async getVNCSessionInfo(name: string): Promise<VncSession | null> {
		const token = this.$accessToken.get();
		if (!token) return null;
		try {
			return VncSessionSchema.parse(
				JSON.parse(await request(token, `/dashboard/vm/vnc-info/${name}`)),
			);
		} catch {
			return null;
		}
	}

	/** Why the server refuses this caller the screen: '' if it does not, null if it cannot be told. */
	public async vncRefusal(token: string, name: string): Promise<string | null> {
		try {
			await request(token, `/dashboard/vm/vnc-info/${encodeURIComponent(name)}`);
			return '';
		} catch (e) {
			return e instanceof ApiError ? e.message : null;
		}
	}

	public async vncControl(
		name: string,
		action: VncActionValue,
		viewerId: string,
	): Promise<ControlAnswer> {
		const token = this.$accessToken.get();
		if (!token) return { ok: false, status: 0, why: '' };
		try {
			const text = await request(
				token,
				`/dashboard/vm/vnc-control/${name}`,
				'POST',
				{ action, viewer_id: viewerId } satisfies VncControlRequest,
			);
			const { ok } = VncControlResponseSchema.parse(JSON.parse(text));
			return { ok, status: 200, why: '' };
		} catch (e) {
			return e instanceof ApiError
				? { ok: false, status: e.status, why: e.message }
				: { ok: false, status: 0, why: '' };
		}
	}

	private _startAutoRefresh(): void {
		this.stopAutoRefresh();
		this._refreshInterval = setInterval(() => {
			if (
				document.visibilityState === 'visible' &&
				this.$authState.get() === 'authenticated'
			) {
				void this.fetchData();
				void this.fetchHost();
				void this.fetchHosts();
			}
		}, REFRESH_INTERVAL_MS);
	}

	public stopAutoRefresh(): void {
		if (this._refreshInterval) clearInterval(this._refreshInterval);
		this._refreshInterval = undefined;
	}
}

export const vmService = new VMService();
