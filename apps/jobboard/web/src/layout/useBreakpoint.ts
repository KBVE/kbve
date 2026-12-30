import { useSyncExternalStore } from 'react';

export type Breakpoint = 'phone' | 'tablet' | 'desktop';

const subscribe = (onChange: () => void) => {
	window.addEventListener('resize', onChange);
	return () => window.removeEventListener('resize', onChange);
};

// phone < 768 <= tablet < 1024 <= desktop
export function useBreakpoint(): {
	bp: Breakpoint;
	width: number;
	isDesktop: boolean;
	isTablet: boolean;
	isPhone: boolean;
} {
	const width = useSyncExternalStore(
		subscribe,
		() => window.innerWidth,
		() => 1024,
	);
	const bp: Breakpoint =
		width >= 1024 ? 'desktop' : width >= 768 ? 'tablet' : 'phone';
	return {
		bp,
		width,
		isDesktop: bp === 'desktop',
		isTablet: bp === 'tablet',
		isPhone: bp === 'phone',
	};
}
