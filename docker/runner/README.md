# runner

The image our self-hosted GitHub runners start from: the official runner plus
`buildctl`, without `sudo` or docker access. It takes trusted image builds from
`main` only. Pull requests run on GitHub's own machines.

To release, raise `version.toml` and merge to `main`. GitHub stops sending jobs to
runners that fall too far behind, so the base needs a bump with each new
[runner release](https://github.com/actions/runner/releases). Keep
`BUILDKIT_VERSION` equal to the buildkitd it talks to.
