import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import ReactTacticsApp from './ReactTacticsApp';

afterEach(cleanup);

describe('ReactTacticsApp', () => {
	it('draws an 8x8 battlefield', () => {
		render(<ReactTacticsApp />);
		expect(screen.getAllByRole('gridcell')).toHaveLength(64);
	});

	it('restarts without losing the board', () => {
		render(<ReactTacticsApp />);
		fireEvent.click(screen.getByRole('button', { name: 'Restart' }));
		expect(screen.getAllByRole('gridcell')).toHaveLength(64);
		expect(screen.getByText('Frontline Grid')).toBeTruthy();
	});
});
