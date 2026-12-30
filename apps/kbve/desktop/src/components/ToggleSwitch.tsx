import { useRef, useEffect } from 'react';

interface ToggleSwitchProps {
	checked?: boolean;
	onChange?: (checked: boolean) => void;
	label?: string;
}

// ─── ToggleSwitch ────────────────────────────────────────────────────────────
// Manages its own DOM state directly via refs. No React re-renders on toggle.

export function ToggleSwitch({
	checked = false,
	onChange,
	label,
}: ToggleSwitchProps) {
	const btnRef = useRef<HTMLButtonElement>(null);
	const dotRef = useRef<HTMLSpanElement>(null);
	const stateRef = useRef(checked);

	function applyVisual(on: boolean) {
		if (btnRef.current) {
			btnRef.current.setAttribute('aria-checked', String(on));
			btnRef.current.style.backgroundColor = on
				? 'var(--color-toggle-on)'
				: 'var(--color-toggle-off)';
		}
		if (dotRef.current) {
			dotRef.current.style.transform = on
				? 'translateX(20px)'
				: 'translateX(2px)';
		}
	}

	useEffect(() => {
		// Sync if parent changes the prop
		if (stateRef.current !== checked) {
			stateRef.current = checked;
			applyVisual(checked);
		}
	}, [checked]);

	function handleClick() {
		const next = !stateRef.current;
		stateRef.current = next;
		applyVisual(next);
		onChange?.(next);
	}

	return (
		<button
			ref={btnRef}
			type="button"
			role="switch"
			aria-checked={checked}
			aria-label={label}
			className="relative h-6 w-11 shrink-0 rounded-full transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--color-focus)]"
			style={{
				backgroundColor: checked
					? 'var(--color-toggle-on)'
					: 'var(--color-toggle-off)',
			}}
			onClick={handleClick}>
			<span
				ref={dotRef}
				className="absolute top-1 block h-4 w-4 rounded-full shadow transition-transform"
				style={{
					backgroundColor: 'var(--color-toggle-dot)',
					transform: checked ? 'translateX(20px)' : 'translateX(2px)',
				}}
			/>
		</button>
	);
}
