# Sourced, from the repository root, by check.sh and alerts-test.sh, after they set $check
# to their name. Sets $tree to the kube tree (KUBE_POLICY_DIR, else kube) and ends the
# script with a SKIP line when that default is not in this checkout. A tree named by
# KUBE_POLICY_DIR that is missing is an error. kube_tree.py does the same for Python.
# An explicit KUBE_POLICY_WORKSPACE uses Python's bounded selector instead.
tree=${KUBE_POLICY_DIR:-kube}
if [ "${KUBE_POLICY_WORKSPACE+x}" = x ]; then
    tree=$(python3 "$(dirname "$0")/kube_tree.py") || exit 1
fi
if [ ! -d "$tree" ]; then
    if [ -n "${KUBE_POLICY_DIR:-}" ] || [ "${KUBE_POLICY_WORKSPACE+x}" = x ]; then
        echo "$check: $tree does not exist" >&2
        exit 1
    fi
    echo "SKIP $check: $tree does not exist in this checkout; set KUBE_POLICY_DIR to check another tree"
    exit 0
fi
