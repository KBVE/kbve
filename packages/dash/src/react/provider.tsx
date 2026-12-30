import { createContext, useContext, useMemo, type ReactNode } from 'react';
import { createAlertsStore, type AlertsStore } from '../alerts';
import type { DashGet } from '../client';
import { createRowsTelemetryStore, type RowsTelemetryStore } from '../rowsTelemetry';

interface Dash {
	get: DashGet;
	/** The store `create` makes for this client, made on first use. */
	store: <T>(create: (get: DashGet) => T) => T;
}

const DashContext = createContext<Dash | null>(null);

function dashOf(get: DashGet): Dash {
	const made = new Map<unknown, unknown>();
	return {
		get,
		store: <T,>(create: (get: DashGet) => T): T => {
			if (!made.has(create)) made.set(create, create(get));
			return made.get(create) as T;
		},
	};
}

/** Gives the shared components their client; `get` must keep its identity, or their data starts over. */
export function DashProvider({ get, children }: { get: DashGet; children: ReactNode }) {
	const value = useMemo(() => dashOf(get), [get]);
	return <DashContext value={value}>{children}</DashContext>;
}

function useDash(): Dash {
	const dash = useContext(DashContext);
	if (!dash) throw new Error('no DashProvider above this component');
	return dash;
}

export const useDashGet = (): DashGet => useDash().get;

export const useAlerts = (): AlertsStore => useDash().store(createAlertsStore);

export const useRowsTelemetry = (): RowsTelemetryStore => useDash().store(createRowsTelemetryStore);
