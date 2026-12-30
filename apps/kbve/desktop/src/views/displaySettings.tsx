import { useCallback, useEffect, useState } from 'react';
import {
	commands,
	type DisplayPrefs,
	type DisplayState,
	type KnownScreen,
	type WindowMode,
} from '../bindings';
import { SettingsCard } from '../components/SettingsCard';
import { SettingsRow } from '../components/SettingsRow';

const muted = { color: 'var(--color-text-muted)' } as const;

const MODES: { value: WindowMode; label: string }[] = [
	{ value: 'window', label: 'Window' },
	{ value: 'fill', label: 'Full screen, windowed' },
	{ value: 'fullscreen', label: 'Full screen' },
];

export function screenLabel(s: KnownScreen, current: string | null): string {
	const kind = s.builtin ? 'Mac' : 'External';
	const notes = [
		s.id === current && 'this window',
		!s.connected && 'not connected',
	].filter(Boolean);
	return `${kind}: ${s.name || 'Unnamed screen'}, ${s.width}×${s.height} @${s.scale}x${
		notes.length ? ` (${notes.join(', ')})` : ''
	}`;
}

export function DisplaySettings() {
	const [state, setState] = useState<DisplayState | null>(null);
	const [error, setError] = useState<string | null>(null);

	const load = useCallback(async () => {
		const r = await commands.displayState();
		if (r.status === 'ok') setState(r.data);
		else setError(r.error);
	}, []);

	useEffect(() => {
		void load();
	}, [load]);

	const save = useCallback(
		async (prefs: DisplayPrefs) => {
			setState((s) => (s ? { ...s, prefs } : s));
			const r = await commands.displaySet(prefs);
			setError(r.status === 'ok' ? null : r.error);
			void load();
		},
		[load],
	);

	if (!state) return null;
	const { prefs, screens, current } = state;

	return (
		<SettingsCard title="Display">
			<SettingsRow
				label="Screen"
				description="Open the app on this screen at every launch">
				<select
					className="ui-control"
					value={prefs.screen ?? ''}
					onFocus={() => void load()}
					onChange={(e) =>
						void save({ ...prefs, screen: e.target.value || null })
					}>
					<option value="">Wherever it opens</option>
					{screens.map((s) => (
						<option key={s.id} value={s.id}>
							{screenLabel(s, current)}
						</option>
					))}
				</select>
			</SettingsRow>
			<SettingsRow
				label="Size"
				description="How the window fills that screen at every launch">
				<select
					className="ui-control"
					value={prefs.mode}
					onChange={(e) =>
						void save({ ...prefs, mode: e.target.value as WindowMode })
					}>
					{MODES.map((m) => (
						<option key={m.value} value={m.value}>
							{m.label}
						</option>
					))}
				</select>
			</SettingsRow>
			{error && (
				<p className="px-5 pb-4 text-caption" style={muted}>
					{error}
				</p>
			)}
		</SettingsCard>
	);
}
