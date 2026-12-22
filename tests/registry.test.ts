import { describe, expect, it } from "vitest";
import { accessibleScreen, SCREENS } from "@/screens/registry";

describe("accessibleScreen", () => {
  it("keeps every registered screen", () => {
    for (const { id } of SCREENS) expect(accessibleScreen(id)).toBe(id);
  });

  it("falls back to Today for an id it does not know", () => {
    for (const id of ["context", "enhanced", "remote", "", "constructor"]) {
      expect(accessibleScreen(id)).toBe("today");
    }
  });
});
