import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { repeat } from "./useCached";

describe("what a view asks again and again", () => {
  beforeEach(() => { vi.useFakeTimers(); });
  afterEach(() => { vi.useRealTimers(); });
  const pass = (ms: number) => vi.advanceTimersByTimeAsync(ms);

  it("is asked when the view opens and after each interval, also when it fails", async () => {
    const read = vi.fn().mockRejectedValueOnce(new Error("no")).mockResolvedValue(1);
    const r = repeat(read, 100, false);
    expect(read).toHaveBeenCalledTimes(1);
    await pass(250);
    expect(read).toHaveBeenCalledTimes(3);
    r.stop();
    await pass(500);
    expect(read).toHaveBeenCalledTimes(3);
  });
  it("is asked once in a pause, and the pause itself asks nothing", async () => {
    const read = vi.fn().mockResolvedValue(1);
    const opened = repeat(read, 100, true);
    await pass(500);
    expect(read).toHaveBeenCalledTimes(1);
    opened.hold(false);
    await pass(150);
    expect(read).toHaveBeenCalledTimes(3);
    opened.hold(true);
    await pass(500);
    expect(read).toHaveBeenCalledTimes(3);
  });
  it("does not ask twice at once when a pause ends during a read", async () => {
    let end = () => {};
    const read = vi.fn(() => new Promise<void>((ok) => { end = ok; }));
    const r = repeat(read, 100, false);
    r.hold(true);
    r.hold(false);
    expect(read).toHaveBeenCalledTimes(1);
    end();
    await pass(100);
    expect(read).toHaveBeenCalledTimes(2);
    r.hold(true);
    r.stop();
    r.hold(false);
    end();
    await pass(500);
    expect(read).toHaveBeenCalledTimes(2);
  });
});
