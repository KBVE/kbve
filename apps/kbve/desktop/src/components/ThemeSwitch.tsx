import { useEffect, useState } from 'react';
import { applyTheme, useSettingsStore, type Theme } from '../stores/settings';

const THEMES: { id: Theme; label: string }[] = [
	{ id: 'light', label: 'Sky' },
	{ id: 'dark', label: 'Moon' },
	{ id: 'kbve', label: 'KBVE' },
];

function Scene({ id }: { id: Theme }) {
	return (
		<span className={`theme-scene theme-scene--${id}`} aria-hidden="true">
			<span className="theme-scene__orb" />
			{id === 'light' ? (
				<svg viewBox="0 0 16 16" className="theme-scene__cloud">
					<path
						transform="matrix(.77976 0 0 .78395-299.99-418.63)"
						fill="currentColor"
						d="m391.84 540.91c-.421-.329-.949-.524-1.523-.524-1.351 0-2.451 1.084-2.485 2.435-1.395.526-2.388 1.88-2.388 3.466 0 1.874 1.385 3.423 3.182 3.667v.034h12.73v-.006c1.775-.104 3.182-1.584 3.182-3.395 0-1.747-1.309-3.186-2.994-3.379.007-.106.011-.214.011-.322 0-2.707-2.271-4.901-5.072-4.901-2.073 0-3.856 1.202-4.643 2.925"
					/>
				</svg>
			) : (
				<>
					<span className="theme-scene__star theme-scene__star--1" />
					<span className="theme-scene__star theme-scene__star--2" />
					<span className="theme-scene__star theme-scene__star--3" />
				</>
			)}
		</span>
	);
}

/** Sky, Moon or KBVE, each shown as its own little sky. */
export function ThemeSwitch() {
	const [theme, setLocal] = useState<Theme>(useSettingsStore.getState().theme);

	useEffect(() => {
		applyTheme(useSettingsStore.getState().theme);
		return useSettingsStore.subscribe((state, prev) => {
			if (state.theme !== prev.theme) {
				applyTheme(state.theme);
				setLocal(state.theme);
			}
		});
	}, []);

	return (
		<div className="theme-picker" role="radiogroup" aria-label="Theme">
			{THEMES.map((t) => (
				<button
					key={t.id}
					type="button"
					role="radio"
					aria-checked={theme === t.id}
					className="theme-option"
					onClick={() => useSettingsStore.getState().setTheme(t.id)}>
					<Scene id={t.id} />
					<span className="theme-option__label">{t.label}</span>
				</button>
			))}
		</div>
	);
}
