import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import {
	Avatar,
	Badge,
	Button,
	PeekMascot,
	PressableSurface,
	Stack,
	Text,
	ThemeProvider,
	initials,
	mergeTheme,
	tokens,
} from './index';

describe('theme', () => {
	it('merges an override over the base tokens', () => {
		const t = mergeTheme({ color: { primary: '#7c4dff' }, space: { md: 10 } });
		expect(t.color.primary).toBe('#7c4dff');
		expect(t.color.text).toBe(tokens.color.text);
		expect(t.space.md).toBe(10);
		expect(t.weight).toBe(tokens.weight);
	});

	it('returns the base tokens without an override', () => {
		expect(mergeTheme()).toBe(tokens);
	});
});

describe('Text', () => {
	it('sizes by variant and colours by tone from the theme', () => {
		render(
			<ThemeProvider theme={{ color: { success: 'rgb(1, 2, 3)' } }}>
				<Text variant="title" tone="success">
					hi
				</Text>
			</ThemeProvider>,
		);
		const el = screen.getByText('hi');
		expect(el.style.fontSize).toBe(`${tokens.font.title}px`);
		expect(el.style.fontWeight).toBe('700');
		expect(el.style.color).toBe('rgb(1, 2, 3)');
	});

	it('lets an explicit weight and style win', () => {
		render(
			<Text variant="body" weight="medium" style={{ color: 'rgb(9, 9, 9)' }}>
				x
			</Text>,
		);
		const el = screen.getByText('x');
		expect(el.style.fontWeight).toBe('600');
		expect(el.style.color).toBe('rgb(9, 9, 9)');
	});
});

describe('Stack', () => {
	it('lays out as a flex row with the token gap', () => {
		render(
			<Stack direction="row" gap="lg" justify="space-between" data-testid="s">
				<span>a</span>
			</Stack>,
		);
		const el = screen.getByTestId('s');
		expect(el.style.display).toBe('flex');
		expect(el.style.flexDirection).toBe('row');
		expect(el.style.gap).toBe(`${tokens.space.lg}px`);
		expect(el.style.justifyContent).toBe('space-between');
	});
});

describe('Badge', () => {
	it('renders its label', () => {
		render(<Badge label="+8%" tone="success" />);
		expect(screen.getByText('+8%').style.color).toBe('rgb(34, 197, 94)');
	});
});

describe('Avatar', () => {
	it('takes initials from the first and last word', () => {
		expect(initials('Ada Byron Lovelace')).toBe('AL');
		expect(initials('kbve')).toBe('KB');
		expect(initials('  ')).toBe('?');
	});

	it('shows an image when given a source', () => {
		render(<Avatar src="/a.png" alt="Ada" size={20} />);
		const img = screen.getByRole('img') as HTMLImageElement;
		expect(img.tagName).toBe('IMG');
		expect(img.alt).toBe('Ada');
		expect(img.style.width).toBe('20px');
	});

	it('falls back to initials', () => {
		render(<Avatar name="Ada Lovelace" />);
		expect(screen.getByRole('img', { name: 'Ada Lovelace' }).textContent).toBe(
			'AL',
		);
	});
});

describe('PressableSurface', () => {
	it('activates on click, Enter and Space', () => {
		const onClick = vi.fn();
		render(<PressableSurface onClick={onClick}>card</PressableSurface>);
		const el = screen.getByRole('button');
		fireEvent.click(el);
		fireEvent.keyDown(el, { key: 'Enter' });
		fireEvent.keyDown(el, { key: ' ' });
		expect(onClick).toHaveBeenCalledTimes(3);
	});

	it('ignores input when disabled', () => {
		const onClick = vi.fn();
		render(
			<PressableSurface disabled onClick={onClick}>
				card
			</PressableSurface>,
		);
		const el = screen.getByRole('button');
		fireEvent.click(el);
		fireEvent.keyDown(el, { key: 'Enter' });
		expect(onClick).not.toHaveBeenCalled();
		expect(el.getAttribute('aria-disabled')).toBe('true');
	});
});

describe('Button', () => {
	it('renders title or children and fires onClick', () => {
		const onClick = vi.fn();
		render(<Button title="Sign out" onClick={onClick} />);
		fireEvent.click(screen.getByRole('button', { name: 'Sign out' }));
		expect(onClick).toHaveBeenCalledOnce();
	});

	it('defaults to type=button so it does not submit forms', () => {
		render(<Button>Go</Button>);
		expect(screen.getByRole('button').getAttribute('type')).toBe('button');
	});

	it('is disabled and busy while loading', () => {
		const onClick = vi.fn();
		render(<Button title="Save" loading onClick={onClick} />);
		const el = screen.getByRole('button');
		expect((el as HTMLButtonElement).disabled).toBe(true);
		expect(el.getAttribute('aria-busy')).toBe('true');
		expect(el.textContent).toBe('');
	});

	it('sets the tooltip as the DOM title', () => {
		render(<Button title="x" tooltip="More" />);
		expect(screen.getByRole('button').getAttribute('title')).toBe('More');
	});
});

describe('PeekMascot', () => {
	it('swaps open for closed eyes while peeking', () => {
		const { container, rerender } = render(<PeekMascot peeking={false} />);
		const open = () =>
			(container.querySelector('[data-eyes="open"]') as SVGGElement).style
				.opacity;
		expect(open()).toBe('1');
		rerender(<PeekMascot peeking />);
		expect(open()).toBe('0');
	});

	it('gives each instance its own gradient id', () => {
		const { container } = render(
			<>
				<PeekMascot peeking={false} />
				<PeekMascot peeking={false} />
			</>,
		);
		const ids = [...container.querySelectorAll('linearGradient')].map(
			(g) => g.id,
		);
		expect(new Set(ids).size).toBe(2);
	});
});
