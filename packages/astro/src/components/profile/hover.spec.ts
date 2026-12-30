import { describe, expect, it } from "vitest";
import { parseUsernameFromHref } from "./hover";

describe("parseUsernameFromHref", () => {
  it("parses relative profile links", () => {
    expect(parseUsernameFromHref("/@h0lybyte")).toBe("h0lybyte");
  });

  it("stops at path/query/fragment boundaries", () => {
    expect(parseUsernameFromHref("/@h0lybyte/threads")).toBe("h0lybyte");
    expect(parseUsernameFromHref("/@h0lybyte?tab=1")).toBe("h0lybyte");
    expect(parseUsernameFromHref("/@h0lybyte#top")).toBe("h0lybyte");
  });

  it("parses absolute profile links", () => {
    expect(parseUsernameFromHref("https://kbve.com/@al_1")).toBe("al_1");
  });

  it("rejects non-profile hrefs", () => {
    expect(parseUsernameFromHref("/forum/t/hello")).toBeNull();
    expect(parseUsernameFromHref("/docs")).toBeNull();
    expect(parseUsernameFromHref("")).toBeNull();
    expect(parseUsernameFromHref(null)).toBeNull();
    expect(parseUsernameFromHref(undefined)).toBeNull();
  });

  it("rejects empty or oversized usernames", () => {
    expect(parseUsernameFromHref("/@")).toBeNull();
    expect(parseUsernameFromHref("/@" + "a".repeat(65))).toBeNull();
  });

  it("rejects disallowed characters", () => {
    expect(parseUsernameFromHref("/@bad name")).toBeNull();
    expect(parseUsernameFromHref("/@bad.name")).toBeNull();
  });

  it("round-trips valid usernames", () => {
    for (const name of ["a", "A_b-9", "_", "-", "x".repeat(64), "h0lybyte"]) {
      expect(parseUsernameFromHref(`/@${name}`)).toBe(name);
      expect(parseUsernameFromHref(`/@${name}/x`)).toBe(name);
    }
  });
});
