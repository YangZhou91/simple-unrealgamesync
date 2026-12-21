import { describe, it, expect, vi, beforeEach } from "vitest";
import { renderHook, act } from "@testing-library/react";
import { useBehindCheck } from "@/hooks/useBehindCheck";
import * as commands from "@/lib/commands";

vi.mock("@/lib/commands", () => ({
  checkSyncBehind: vi.fn(),
  cancelSyncBehind: vi.fn(() => Promise.resolve()),
}));

describe("Perforce behind check failure", () => {
  beforeEach(() => vi.clearAllMocks());
  it("invalidates a previous clean result when the server becomes unreachable", async () => {
    vi.mocked(commands.checkSyncBehind).mockResolvedValueOnce({ behind: 0 }).mockRejectedValueOnce(new Error("offline"));
    const { result } = renderHook(useBehindCheck);
    await act(async () => { await result.current.runCheck("example"); });
    expect(result.current.behindInfo?.behind).toBe(0);
    await act(async () => { await result.current.runCheck("example"); });
    expect(result.current.behindInfo).toBeNull();
    expect(result.current.behindFailed).toBe(true);
  });
  it("recovers on the next successful check and clears status when cancelled", async () => {
    vi.mocked(commands.checkSyncBehind).mockRejectedValueOnce(new Error("offline")).mockResolvedValueOnce({ behind: 2 });
    const { result } = renderHook(useBehindCheck);
    await act(async () => { await result.current.runCheck("example"); });
    expect(result.current.behindFailed).toBe(true);
    await act(async () => { await result.current.runCheck("example"); });
    expect(result.current.behindFailed).toBe(false);
    expect(result.current.behindInfo?.behind).toBe(2);
    act(() => result.current.cancel());
    expect(result.current.behindFailed).toBe(false);
    expect(result.current.behindInfo).toBeNull();
  });
});
