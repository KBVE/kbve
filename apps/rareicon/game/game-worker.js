// The game's own worker: the page hands it the canvas and the module, and the
// game runs here instead of on the page's main thread. See `src/offscreen.rs`.
//
// Copied into each build directory by `wasm.sh`, next to the glue it imports.
//
// The canvas is set before the module starts, because starting it runs `main`,
// and `main` decides from it that this is the game rather than one of the pool
// workers `bevy_tasker` starts from here.
const failed = (reason) => postMessage({ kind: 'failed', reason: String(reason) });

// The page reads the game's errors for a shader the GPU refused, which is its
// cue to start again on WebGL2; a worker's console is not the page's.
const said = console.error.bind(console);
console.error = (...args) => {
    said(...args);
    postMessage({ kind: 'log', text: args.map((arg) => String(arg)).join(' ') });
};

self.addEventListener('error', (event) => failed(event.message || event.error));
self.addEventListener('unhandledrejection', (event) => failed(event.reason));

// What the page saw of the player since the last frame, queued until the game
// takes it at the top of its next one; see `src/offscreen/input.rs`.
globalThis.__rareicon_input = [];

self.onmessage = async (event) => {
    if (event.data.input) {
        globalThis.__rareicon_input.push(...event.data.input);
        return;
    }
    // The page's menu, raised again over a game left for it, chose a way:
    // the server's tags are swapped before the game can read them for it.
    // See `asked_to_play` in `src/page.rs`.
    if (event.data.play !== undefined) {
        const page = (globalThis.__rareicon_page ??= {});
        const meta = (page.meta ??= {});
        delete meta['rareicon:server-url'];
        delete meta['rareicon:token-url'];
        Object.assign(meta, event.data.meta ?? {});
        (globalThis.__rareicon_play ??= []).push(event.data.play);
        return;
    }
    // The page's answer to the game asking for the player's session token;
    // see `token` in `src/page.rs`.
    if (event.data.token_for !== undefined) {
        const waiting = globalThis.__rareicon_waiting;
        const resolve = waiting?.get(event.data.token_for);
        waiting?.delete(event.data.token_for);
        resolve?.(event.data.token ?? null);
        return;
    }
    // And to a mail request; see `mail` in `src/page.rs`.
    if (event.data.mail_for !== undefined) {
        const waiting = globalThis.__rareicon_waiting;
        const resolve = waiting?.get(event.data.mail_for);
        waiting?.delete(event.data.mail_for);
        resolve?.(event.data.answer ?? null);
        return;
    }
    const { glue, module, canvas, build, bundle, worker, page } = event.data;
    try {
        // bevy asks for the context twice, once to pick an adapter and once
        // for the surface, and Firefox 159 throws on any second `getContext`
        // of a canvas a worker was handed. Per spec the second call returns
        // the first context anyway.
        const contexts = new Map();
        const get_context = canvas.getContext.bind(canvas);
        canvas.getContext = (kind, options) => {
            if (!contexts.has(kind)) contexts.set(kind, get_context(kind, options));
            return contexts.get(kind);
        };
        globalThis.__rareicon_canvas = canvas;
        // What the page knows that a worker cannot look up: its `rareicon:`
        // meta tags and what it keeps for this player. See `src/page.rs`.
        globalThis.__rareicon_page = page ?? {};
        // Where the pool's workers come from; see `src/threads.rs`.
        globalThis.__rareicon_build = build;
        globalThis.__rareicon_bundle = bundle;
        globalThis.__rareicon_worker = worker;
        const wasm = await import(glue);
        await wasm.default({ module_or_path: module });
    } catch (error) {
        failed(error?.stack ?? error);
    }
};
