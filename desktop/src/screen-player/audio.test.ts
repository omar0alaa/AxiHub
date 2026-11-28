import { describe, expect, it } from "vitest";
import { nextStart } from "./audio";

describe("audio scheduling", () => {
  it("plays blocks back to back while the buffer is healthy", () => {
    expect(nextStart(10.1, 10.0, 0.06, 0.25)).toEqual({ at: 10.1, underrun: false, catchUp: false });
  });

  it("starts a little ahead when the buffer ran dry", () => {
    expect(nextStart(9.9, 10.0, 0.06, 0.25)).toEqual({ at: 10.06, underrun: true, catchUp: false });
    // The very first block is not an underrun.
    expect(nextStart(0, 10.0, 0.06, 0.25)).toEqual({ at: 10.06, underrun: false, catchUp: false });
  });

  it("drops the backlog when it grows past the limit", () => {
    expect(nextStart(10.5, 10.0, 0.06, 0.25)).toEqual({ at: 10.06, underrun: false, catchUp: true });
  });
});
