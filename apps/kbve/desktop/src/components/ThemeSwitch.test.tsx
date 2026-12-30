import { beforeEach, describe, expect, it } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { useSettingsStore } from '../stores/settings';
import { ThemeSwitch } from './ThemeSwitch';

describe('ThemeSwitch', () => {
	beforeEach(() => {
		useSettingsStore.setState({ theme: 'kbve' });
		document.documentElement.removeAttribute('data-ui-theme');
	});

	it('offers Sky, Moon and KBVE and applies the pick', () => {
		render(<ThemeSwitch />);
		expect(document.documentElement.getAttribute('data-ui-theme')).toBe('kbve');
		expect(screen.getAllByRole('radio').map((r) => r.textContent)).toEqual([
			'Sky',
			'Moon',
			'KBVE',
		]);
		fireEvent.click(screen.getByRole('radio', { name: 'Moon' }));
		expect(useSettingsStore.getState().theme).toBe('dark');
		expect(document.documentElement.getAttribute('data-ui-theme')).toBe('dark');
		expect(
			screen.getByRole('radio', { name: 'Moon' }).getAttribute('aria-checked'),
		).toBe('true');
	});
});
