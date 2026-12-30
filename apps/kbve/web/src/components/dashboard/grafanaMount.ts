import { bindOnLoad } from './binder';
import { bindGrafana } from './grafanaBind';

// Dynamic-import target: grafanaService pulls in browser-only auth code.
bindOnLoad('[data-grafana]', bindGrafana);
