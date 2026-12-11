// What a user does in the main window, against a real daemon and the real
// fake-tunnel processes. Selectors use roles, labels and visible text, which
// are what the views promise to keep (see the component tests in src/).
import net from "node:net";
import { PORTS } from "../shared.mjs";

/** The table row of a tunnel. */
const row = (name) => $(`//tr[.//button[normalize-space()="${name}"]]`);
const groupSwitch = (label) => $(`//*[@aria-label="Group tunnels by"]//button[normalize-space()="${label}"]`);

/** Whether something accepts connections on `port` right now. */
const listening = (port) =>
  new Promise((resolve) => {
    const s = net.connect({ port, host: "127.0.0.1" }, () => (s.destroy(), resolve(true)));
    s.on("error", () => resolve(false));
  });

const rowSays = (name, word) => () => row(name).getText().then((t) => t.includes(word));

describe("the main window", () => {
  before(async () => {
    // The app starts its daemon, which can take a few seconds the first time.
    await $("h2=Tunnels").waitForDisplayed({ timeout: 60_000 });
    await row("demo").waitForDisplayed({ timeout: 60_000 });
  });

  it("lists the configured tunnels, stopped", async () => {
    await expect(row("demo")).toBeDisplayed();
    await expect(row("other")).toBeDisplayed();
    await browser.waitUntil(rowSays("demo", "stopped"), { timeoutMsg: "demo should start out stopped" });
    expect(await listening(PORTS.demo)).toBe(false);
  });

  it("starts and stops a tunnel", async () => {
    await $('button[aria-label="Start demo"]').click();
    await browser.waitUntil(rowSays("demo", "running"), { timeout: 45_000, timeoutMsg: "demo never reached running" });
    expect(await listening(PORTS.demo)).toBe(true);

    await $('button[aria-label="Stop demo"]').click();
    await browser.waitUntil(rowSays("demo", "stopped"), { timeout: 45_000, timeoutMsg: "demo never stopped" });
    expect(await listening(PORTS.demo)).toBe(false);
  });

  it("groups by group, collapses a group, and starts and stops it from its header", async () => {
    await groupSwitch("Group").click();
    const collapse = $('button[aria-label="Collapse daily"]');
    await collapse.waitForDisplayed();

    const header = (button) => $(`//tr[.//button[@aria-label="Collapse daily"]]//button[normalize-space()="${button}"]`);
    await header("Start all").click();
    await browser.waitUntil(rowSays("demo", "running"), { timeout: 45_000, timeoutMsg: "the group never started" });
    expect(await listening(PORTS.demo)).toBe(true);
    // Only the group's tunnel started.
    expect(await listening(PORTS.other)).toBe(false);

    await header("Stop all").click();
    await browser.waitUntil(rowSays("demo", "stopped"), { timeout: 45_000, timeoutMsg: "the group never stopped" });

    await collapse.click();
    await $('button[aria-label="Expand daily"]').waitForDisplayed();
    await expect(row("demo")).not.toBeDisplayed();
    await $('button[aria-label="Expand daily"]').click();
    await row("demo").waitForDisplayed();

    await groupSwitch("Profile").click();
  });

  it("pins a tunnel to the top", async () => {
    await $('button[aria-label="Pin other"]').click();
    await $('button[aria-label="Unpin other"]').waitForDisplayed();
    // The first tunnel row is now "other", although demo comes first in the config.
    const rows = await $$('//tbody//tr[.//button[starts-with(@aria-label, "Pin ") or starts-with(@aria-label, "Unpin ")]]');
    expect(await rows[0].getText()).toContain("other");
    await $('button[aria-label="Unpin other"]').click();
  });

  it("switches to a group with `Only these`, which stops everything else", async () => {
    await $('button[aria-label="Start other"]').click();
    await browser.waitUntil(rowSays("other", "running"), { timeout: 45_000, timeoutMsg: "other never started" });

    await groupSwitch("Group").click();
    await $(`//tr[.//button[@aria-label="Collapse daily"]]//button[normalize-space()="Only these"]`).click();
    await browser.waitUntil(rowSays("demo", "running"), { timeout: 45_000, timeoutMsg: "the group never started" });
    await browser.waitUntil(async () => !(await listening(PORTS.other)), { timeout: 45_000, timeoutMsg: "other kept running" });

    await $(`//tr[.//button[@aria-label="Collapse daily"]]//button[normalize-space()="Stop all"]`).click();
    await browser.waitUntil(rowSays("demo", "stopped"), { timeout: 45_000 });
    await groupSwitch("Profile").click();
  });
});
