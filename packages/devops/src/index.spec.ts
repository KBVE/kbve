import { describe, it, expect } from 'vitest';
import * as devops from './index';

describe('index.ts entrypoint exports', () => {
	it('carries no GitHub Actions client', () => {
		expect(devops).not.toHaveProperty('gha');
		expect(devops).not.toHaveProperty('withGitHubRetry');
		expect(devops).not.toHaveProperty('findActionInTitleSafe');
		expect(devops).not.toHaveProperty('ci');
		expect(devops).not.toHaveProperty('CI_FAILURE_PATTERNS');
	});
});
