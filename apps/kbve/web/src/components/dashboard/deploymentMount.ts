import { bindOnLoad } from './binder';
import { bindDeploymentHistory } from './deploymentBind';

// Dynamic-import target: vmService pulls in browser-only auth code.
bindOnLoad('[data-deploy-history]', bindDeploymentHistory);
