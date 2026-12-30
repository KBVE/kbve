import { bindOnLoad } from '../dashboard/binder';
import { bindContractDetail } from './contractDetailBind';

bindOnLoad('[data-contract-detail]', (root) => bindContractDetail(root));
