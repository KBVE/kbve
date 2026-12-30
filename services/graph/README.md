# graph

Builds the code graph that [kbve.com/graph](https://kbve.com/graph/) shows: every
project, what depends on what, and the symbols inside. `web/` serves the result.

```bash
moon run graph:ask -- dependents <project|path>   # who builds against it
moon run graph:ask -- deps <project|path>
moon run graph:ask -- doc <project|path>          # its owner and its docs page
moon run graph:ask -- where <symbol>              # from the published graph
moon run graph:graph                              # the whole graph, into out/
```

The first three read your checkout. `where` reads the graph on kbve.com, which GitLab
still builds, so its paths are GitLab's until that moves here.

`graph:graph` needs `cloc`. In the image, `run.sh` clones `GRAPH_REPO` at `GRAPH_REF`,
builds it into `GRAPH_DATA` and swaps `current` to it.
