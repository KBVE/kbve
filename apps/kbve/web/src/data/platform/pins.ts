import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs';
import { basename, dirname, join, relative } from 'node:path';
import {
	PinSourceCodes,
	PlatformPinsSchema,
	type PlatformPin,
	type PlatformPins,
} from '@kbve/proto/platform-schema';

const {
	PIN_SOURCE_HELM_CHART,
	PIN_SOURCE_IMAGE,
	PIN_SOURCE_MANIFEST_URL,
	PIN_SOURCE_TOOLCHAIN,
	PIN_SOURCE_GIT_TAG,
	PIN_SOURCE_BUILD_ARG,
} = PinSourceCodes;

type Selector = { id: string; name: string; file: string } & (
	| { source: typeof PIN_SOURCE_IMAGE; image: string }
	| { source: typeof PIN_SOURCE_MANIFEST_URL; pattern: RegExp }
	| { source: typeof PIN_SOURCE_TOOLCHAIN; tool: string }
	| { source: typeof PIN_SOURCE_BUILD_ARG; arg: string }
);

// Argo CD sources are found on their own; these are the pins that are not one.
// A selector that stops matching fails the build rather than dropping its row.
export const SELECTORS: Selector[] = [
	{
		id: 'talos',
		name: 'Talos',
		file: '.prototools',
		source: PIN_SOURCE_TOOLCHAIN,
		tool: 'talosctl',
	},
	{
		id: 'kubernetes',
		name: 'Kubernetes',
		file: '.prototools',
		source: PIN_SOURCE_TOOLCHAIN,
		tool: 'kubectl',
	},
	{
		id: 'firecracker',
		name: 'Firecracker',
		file: 'services/firecracker/Dockerfile',
		source: PIN_SOURCE_BUILD_ARG,
		arg: 'FC_VERSION',
	},
	{
		id: 'firecracker-ctl',
		name: 'firecracker-ctl',
		file: 'kube/firecracker/manifests/firecracker-deployment.yaml',
		source: PIN_SOURCE_IMAGE,
		image: 'ghcr.io/kbve/kbve/firecracker-ctl',
	},
	{
		id: 'argo-cd',
		name: 'Argo CD',
		file: 'kube/argocd/manifests/kustomization.yaml',
		source: PIN_SOURCE_MANIFEST_URL,
		pattern: /argoproj\/argo-cd\/(v[\w.-]+)\//,
	},
	{
		id: 'cert-manager',
		name: 'cert-manager',
		file: 'kube/cert-manager/manifests/kustomization.yaml',
		source: PIN_SOURCE_MANIFEST_URL,
		pattern: /cert-manager\/releases\/download\/(v[\w.-]+)\//,
	},
	{
		id: 'cloudnative-pg-operator',
		name: 'CloudNativePG operator',
		file: 'kube/cnpg/manifests/values.yaml',
		source: PIN_SOURCE_IMAGE,
		image: 'ghcr.io/cloudnative-pg/cloudnative-pg',
	},
	{
		id: 'barman-cloud',
		name: 'barman-cloud plugin',
		file: 'kube/cnpg/plugins/barman-cloud-plugin.yaml',
		source: PIN_SOURCE_IMAGE,
		image: 'ghcr.io/cloudnative-pg/plugin-barman-cloud',
	},
	{
		id: 'coredns',
		name: 'CoreDNS',
		file: 'kube/coredns/manifests/deployment.yaml',
		source: PIN_SOURCE_IMAGE,
		image: 'registry.k8s.io/coredns/coredns',
	},
	{
		id: 'multus',
		name: 'Multus',
		file: 'kube/multus/manifests/multus-daemonset.yaml',
		source: PIN_SOURCE_IMAGE,
		image: 'ghcr.io/k8snetworkplumbingwg/multus-cni',
	},
	{
		id: 'snapshot-controller',
		name: 'snapshot-controller',
		file: 'kube/storage/manifests/snapshot/setup-snapshot-controller.yaml',
		source: PIN_SOURCE_IMAGE,
		image: 'registry.k8s.io/sig-storage/snapshot-controller',
	},
	{
		id: 'kubevirt',
		name: 'KubeVirt',
		file: 'kube/kubevirt/manifests/kubevirt-operator.yaml',
		source: PIN_SOURCE_IMAGE,
		image: 'quay.io/kubevirt/virt-operator',
	},
	{
		id: 'cdi',
		name: 'CDI',
		file: 'kube/cdi/manifests/cdi-operator.yaml',
		source: PIN_SOURCE_IMAGE,
		image: 'quay.io/kubevirt/cdi-operator',
	},
	{
		id: 'rabbitmq-cluster-operator',
		name: 'RabbitMQ cluster-operator',
		file: 'kube/rabbitmq/manifests/cluster-operator.yaml',
		source: PIN_SOURCE_IMAGE,
		image: 'ghcr.io/rabbitmq/cluster-operator',
	},
	{
		id: 'rabbitmq',
		name: 'RabbitMQ',
		file: 'kube/rabbitmq/manifests/rabbitmq-cluster.yaml',
		source: PIN_SOURCE_IMAGE,
		image: 'docker.io/rabbitmq',
	},
];

export function findRepoRoot(from = process.cwd()): string {
	for (let dir = from; ; dir = dirname(dir)) {
		if (existsSync(join(dir, '.prototools')) && existsSync(join(dir, 'pnpm-workspace.yaml')))
			return dir;
		if (dirname(dir) === dir)
			throw new Error(`no repository root above ${from}`);
	}
}

const escape = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
const unquote = (s: string) => s.trim().replace(/^['"]|['"]$/g, '');
const indentOf = (line: string) => line.length - line.trimStart().length;

export function selectVersion(text: string, s: Selector): string | undefined {
	if (s.source === PIN_SOURCE_TOOLCHAIN)
		return text.match(
			new RegExp(`^${escape(s.tool)}\\s*=\\s*"([^"]+)"`, 'm'),
		)?.[1];
	if (s.source === PIN_SOURCE_MANIFEST_URL) return text.match(s.pattern)?.[1];
	if (s.source === PIN_SOURCE_BUILD_ARG)
		return text.match(new RegExp(`^ARG ${escape(s.arg)}=(\\S+)`, 'm'))?.[1];
	return (
		text.match(new RegExp(`${escape(s.image)}:([\\w.-]+)`))?.[1] ??
		text.match(
			new RegExp(
				`repository:\\s*${escape(s.image)}\\s*\\n(?:\\s+#.*\\n)*\\s+tag:\\s*['"]?([\\w.-]+)`,
			),
		)?.[1]
	);
}

function select(root: string, s: Selector): PlatformPin {
	const version = selectVersion(readFileSync(join(root, s.file), 'utf8'), s);
	if (!version)
		throw new Error(`platform pin ${s.id}: nothing matched in ${s.file}`);
	return {
		id: s.id,
		name: s.name,
		version,
		source: s.source,
		pinned_in: s.file,
		repository: s.source === PIN_SOURCE_IMAGE ? s.image : undefined,
	};
}

export type Coverage = { name: string; paths: string[] };

// Which repository paths an Argo CD Application syncs, so a pin in a manifest
// can name the Application that applies it.
export function applicationCoverage(
	text: string,
	file: string,
): Coverage | undefined {
	if (!/^kind:\s*Application\s*$/m.test(text)) return undefined;
	const meta = text.match(/^metadata:\s*\n((?:[ \t]+.*\n?)+)/m)?.[1] ?? '';
	const name = meta.match(/^\s{4}name:\s*(\S+)/m)?.[1];
	if (!name) return undefined;
	const paths = new Set<string>([dirname(file)]);
	for (const m of text.matchAll(
		/(?:kbve\.com\/(?:manifest|source)-path|^\s*(?:- )?path):\s*(\S+)/gm,
	)) {
		const path = unquote(m[1]).replace(/\/$/, '');
		if (path.startsWith('kube')) paths.add(path);
	}
	return { name: unquote(name), paths: [...paths] };
}

export function coveringApplication(
	file: string,
	covers: Coverage[],
): string | undefined {
	let best: { name: string; len: number } | undefined;
	for (const c of covers)
		for (const p of c.paths)
			if (
				(file === p || file.startsWith(`${p}/`)) &&
				p.length > (best?.len ?? -1)
			)
				best = { name: c.name, len: p.length };
	return best?.name;
}

// Each Argo CD Application source pinned to a version rather than a branch.
export function applicationPins(text: string, file: string): PlatformPin[] {
	const app = applicationCoverage(text, file);
	if (!app) return [];
	const lines = text.split('\n');
	const category = text.match(/kbve\.com\/category:\s*(\S+)/)?.[1];
	const pins: PlatformPin[] = [];
	lines.forEach((line, i) => {
		const rev = line.match(/^\s*(?:- )?targetRevision:\s*(\S+)/);
		if (!rev || !/^v?\d+\.\d+/.test(unquote(rev[1]))) return;
		const at = indentOf(line.replace('- ', '  '));
		const keys: Record<string, string> = {};
		const take = (l: string) => {
			const kv = l.replace(/^(\s*)- /, '$1  ').match(/^(\s*)([\w]+):\s*(.*)$/);
			if (kv && kv[1].length === at) keys[kv[2]] = unquote(kv[3]);
		};
		for (let j = i; j >= 0; j--) {
			const l = lines[j];
			if (l.trim() && indentOf(l.replace('- ', '  ')) < at) break;
			take(l);
			if (/^\s*- /.test(l) && indentOf(l) === at - 2) break;
		}
		for (let j = i + 1; j < lines.length; j++) {
			const l = lines[j];
			if (!l.trim()) continue;
			if (indentOf(l) < at) break;
			take(l);
		}
		const id =
			keys.chart ??
			keys.repoURL
				?.replace(/\.git$/, '')
				.split('/')
				.pop();
		if (!id)
			throw new Error(
				`platform pin: source with neither chart nor repoURL in ${file}`,
			);
		pins.push({
			id,
			name: id,
			version: keys.targetRevision,
			source: keys.chart ? PIN_SOURCE_HELM_CHART : PIN_SOURCE_GIT_TAG,
			pinned_in: file,
			chart: keys.chart,
			repository: keys.repoURL,
			category,
			application: app.name,
		});
	});
	return pins;
}

function yamlFiles(dir: string): string[] {
	return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
		const path = join(dir, e.name);
		if (e.isDirectory()) return yamlFiles(path);
		// Vendored operator bundles run to hundreds of kilobytes and are never an Application.
		return /\.ya?ml$/.test(e.name) && statSync(path).size < 64 * 1024
			? [path]
			: [];
	});
}

export function readPlatformPins(root = findRepoRoot()): PlatformPins {
	const seen = new Set<string>();
	const pins: PlatformPin[] = [];
	const add = (pin: PlatformPin) => {
		if (seen.has(pin.id)) {
			const dir = basename(dirname(pin.pinned_in));
			pin = { ...pin, id: `${pin.id}-${dir}`, name: `${pin.name} (${dir})` };
		}
		if (seen.has(pin.id))
			throw new Error(
				`platform pin ${pin.id} is pinned twice in ${pin.pinned_in}`,
			);
		seen.add(pin.id);
		pins.push(pin);
	};
	// kube/ has not moved to this repository yet, so only the build arguments
	// of our own images are listed until it does.
	const hasKube = existsSync(join(root, 'kube'));
	const files = (hasKube ? yamlFiles(join(root, 'kube')) : [])
		.sort()
		.map((path) => ({
			file: relative(root, path),
			text: readFileSync(path, 'utf8'),
		}));
	const covers = files.flatMap(
		({ text, file }) => applicationCoverage(text, file) ?? [],
	);
	SELECTORS.filter((s) => hasKube || s.source === PIN_SOURCE_BUILD_ARG)
		.map((s) => select(root, s))
		.map((pin) => ({
			...pin,
			application: coveringApplication(pin.pinned_in, covers),
		}))
		.forEach(add);
	files
		.flatMap(({ text, file }) => applicationPins(text, file))
		.sort((a, b) => a.id.localeCompare(b.id))
		.forEach(add);
	return PlatformPinsSchema.parse({ pins });
}
