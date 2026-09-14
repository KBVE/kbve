import { describe, expect, it, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { LoginButtons } from './LoginButtons';

function bridge(impl?: () => Promise<unknown>) {
	return { signInWithOAuth: vi.fn(impl ?? (async () => undefined)) };
}

describe('LoginButtons', () => {
	it('offers all three providers by default', () => {
		// The reason this component exists: Twitch was enabled on the auth
		// server and three forked sites never grew the button.
		render(<LoginButtons bridge={bridge()} />);

		expect(screen.getByText('Sign in with GitHub')).toBeTruthy();
		expect(screen.getByText('Sign in with Discord')).toBeTruthy();
		expect(screen.getByText('Sign in with Twitch')).toBeTruthy();
	});

	it('builds the class names a site already styles', () => {
		const { container } = render(
			<LoginButtons bridge={bridge()} classPrefix="ck" providers={['github']} />,
		);

		expect(container.querySelector('.ck-auth-buttons')).toBeTruthy();
		expect(
			container.querySelector('.ck-auth-btn.ck-auth-btn--github'),
		).toBeTruthy();
		expect(container.querySelector('.ck-auth-icon')).toBeTruthy();
	});

	it('lets a utility-styled site replace them outright', () => {
		const { container } = render(
			<LoginButtons
				bridge={bridge()}
				providers={['discord']}
				classes={{
					container: 'flex flex-col',
					buttonFor: (provider) => `btn btn-${provider}`,
				}}
			/>,
		);

		expect(container.querySelector('.flex.flex-col')).toBeTruthy();
		expect(container.querySelector('.btn.btn-discord')).toBeTruthy();
		expect(container.querySelector('.kbve-auth-btn')).toBeNull();
	});

	it('lets a site swap the icon while the redirect is in flight', async () => {
		render(
			<LoginButtons
				bridge={bridge(() => new Promise(() => {}))}
				providers={['github']}
				renderIcon={(_provider, isPending) =>
					isPending ? <span>spinning</span> : <span>idle</span>
				}
			/>,
		);

		expect(screen.getByText('idle')).toBeTruthy();
		fireEvent.click(screen.getByRole('button'));
		await waitFor(() => expect(screen.getByText('spinning')).toBeTruthy());
	});

	it('signs in through the bridge it was given', async () => {
		const auth = bridge();
		render(<LoginButtons bridge={auth} providers={['twitch']} />);

		fireEvent.click(screen.getByRole('button'));

		await waitFor(() =>
			expect(auth.signInWithOAuth).toHaveBeenCalledWith('twitch'),
		);
	});

	it('re-enables the buttons when the redirect never happens', async () => {
		const auth = bridge(async () => {
			throw new Error('popup blocked');
		});
		const onError = vi.fn();
		render(
			<LoginButtons
				bridge={auth}
				providers={['github', 'discord']}
				onError={onError}
			/>,
		);

		fireEvent.click(screen.getByText('Sign in with GitHub'));

		// Otherwise a failed sign-in leaves every button disabled forever.
		await waitFor(() => expect(onError).toHaveBeenCalled());
		const buttons = screen.getAllByRole('button') as HTMLButtonElement[];
		expect(buttons.every((button) => !button.disabled)).toBe(true);
	});
});
