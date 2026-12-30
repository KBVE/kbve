import { bindOnLoad } from './binder';
import { bindTelemetry } from './telemetryBind';

// Dynamic-import target: the binder pulls in browser-only auth code.
bindOnLoad('[data-tel]', (root) => bindTelemetry(root));
