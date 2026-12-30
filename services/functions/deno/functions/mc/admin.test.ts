// `deno test functions/mc/admin.test.ts`

import { commandRefusal, isValidPlayerName } from "./admin.ts";

function assert(cond: unknown, message: string): asserts cond {
  if (!cond) throw new Error(message);
}

Deno.test("allowlisted verbs pass, with or without slash and namespace", () => {
  for (
    const cmd of [
      "list",
      "say hello",
      "/give Steve diamond 1",
      "minecraft:tp Steve 0 64 0",
      "KICK Steve",
    ]
  ) {
    assert(commandRefusal(cmd) === null, `expected '${cmd}' to pass`);
  }
});

Deno.test("verbs outside the allowlist are refused", () => {
  for (
    const cmd of [
      "op Steve",
      "minecraft:op Steve",
      "minecraft:stop",
      "/stop",
      "deop Steve",
      "whitelist off",
      "reload",
      "bukkit:stop",
      "function evil:x",
      "",
    ]
  ) {
    assert(commandRefusal(cmd) !== null, `expected '${cmd}' to be refused`);
  }
});

Deno.test("execute is refused however it is spelled", () => {
  for (
    const cmd of [
      "execute run op Steve",
      "/execute as @a run stop",
      "minecraft:execute run op Steve",
      "  EXECUTE run say hi",
    ]
  ) {
    assert(commandRefusal(cmd) !== null, `expected '${cmd}' to be refused`);
  }
});

Deno.test("a command cannot smuggle a second line", () => {
  assert(commandRefusal("say hi\nop Steve") !== null, "newline refused");
  assert(commandRefusal("say hi\u0000op Steve") !== null, "nul refused");
});

Deno.test("player names are Minecraft names only", () => {
  for (const name of ["Steve", "abc", "a_b_c_1234567890", "___"]) {
    assert(isValidPlayerName(name), `expected '${name}' to be valid`);
  }
  for (
    const name of [
      "ab",
      "a_very_long_name_17",
      "Steve diamond 64",
      "@a",
      "Steve;op",
      "",
      42,
      undefined,
    ]
  ) {
    assert(
      !isValidPlayerName(name),
      `expected '${String(name)}' to be invalid`,
    );
  }
});
