# runner

The image our self-hosted GitHub runners start from: the official runner plus
`buildctl`, without `sudo` or docker access. It takes trusted image builds from
`main` only. Pull requests run on GitHub's own machines.

`kbve-web-image.yml` uses this runner after a kbve.com version reaches protected
`main`. Its short registry check runs on a GitHub-hosted runner and skips a tag
that already exists. The runner pod receives `BUILDKIT_HOST` from the
`buildkit-endpoint` Secret, copied by External Secrets from the sealed value in
`arc-systems`. Allow the workflow in the runner group before dispatching a
build. A `build_only` dispatch tests the full build without pushing a tag.

To release, raise `version.toml` and merge to `main`. GitHub stops sending jobs to
runners that fall too far behind, so the base needs a bump with each new
[runner release](https://github.com/actions/runner/releases). Keep
`BUILDKIT_VERSION` equal to the buildkitd it talks to.
