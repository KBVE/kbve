import { useMemo } from 'react';
import { useDevOpsStore } from '@/stores/devopsStore';
import { workedNumbers, workedRefs, type RefKind } from '@/lib/agentRefs';

export function useWorkedRefs() {
	const sessions = useDevOpsStore((s) => s.sessions);
	return useMemo(() => workedRefs(sessions), [sessions]);
}

export function useWorked(repo: string, kind: RefKind) {
	const refs = useWorkedRefs();
	return useMemo(() => workedNumbers(refs, repo, kind), [refs, repo, kind]);
}
