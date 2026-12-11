import { afterEach, describe, expect, it } from "vitest";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import { setApi, type Api } from "./api";
import { mockApi } from "./mock";
import { Logs } from "./components/TunnelSheet";
import type { LogNotice } from "./protocol";

afterEach(cleanup);

const at = (sec: number, text: string) => `2025-01-31T09:00:${String(sec).padStart(2, "0")}.000Z out ${text}`;

/** A daemon whose log can be extended, and whose stream can be fed or broken. */
function fakeDaemon() {
  const log = [at(1, "first"), at(2, "second")];
  const calls: string[] = [];
  let onLine: ((n: LogNotice) => void) | null = null;
  let onEnd: ((n: string) => void) | null = null;
  const api: Api = {
    ...mockApi({ configExists: true }),
    logsTail: async () => ({ lines: [...log] }),
    logsFollow: async (name) => (calls.push(`follow ${name}`), 7),
    logsUnfollow: async (name, id) => void calls.push(`unfollow ${name} ${id}`),
    onLogLine: async (f) => ((onLine = f), () => (onLine = null)),
    onLogEnd: async (f) => ((onEnd = f), () => (onEnd = null)),
  };
  return {
    api,
    calls,
    log,
    push: (line: string) => onLine?.({ tunnel: "db", line }),
    end: () => onEnd?.("db"),
    listening: () => onLine !== null,
  };
}

describe("the log pane", () => {
  it("shows the tail, then new lines from the stream, and stops the stream on close", async () => {
    const d = fakeDaemon();
    setApi(d.api);
    const view = render(<Logs name="db" />);
    expect(await screen.findByText("second")).toBeTruthy();
    expect(d.calls).toEqual(["follow db"]);
    // A repeat of a line already in the tail is not shown twice.
    act(() => d.push(at(2, "second")));
    act(() => d.push(at(3, "third")));
    expect(await screen.findByText("third")).toBeTruthy();
    expect(screen.getAllByText("second")).toHaveLength(1);
    view.unmount();
    await waitFor(() => expect(d.calls).toContain("unfollow db 7"));
    expect(d.listening()).toBe(false);
  });

  it("reads the tail again every second when the stream breaks", async () => {
    const d = fakeDaemon();
    setApi(d.api);
    render(<Logs name="db" />);
    await screen.findByText("second");
    d.log.push(at(5, "fifth"));
    act(() => d.end());
    expect(await screen.findByText("fifth", {}, { timeout: 3000 })).toBeTruthy();
  });

  it("falls back to polling when the stream cannot start", async () => {
    const d = fakeDaemon();
    setApi({ ...d.api, logsFollow: async () => Promise.reject(new Error("no daemon stream")) });
    render(<Logs name="db" />);
    await screen.findByText("second");
    d.log.push(at(6, "sixth"));
    expect(await screen.findByText("sixth", {}, { timeout: 3000 })).toBeTruthy();
  });
});
