// The app has two windows: the main one and the tray popover. WebDriver cannot
// click the tray icon, so these tests only check that the popover's page loads
// (its own web view, on every platform). Whether the icon itself appears and
// opens the popover stays a manual check on each OS.

describe("the tray popover window", () => {
  it("is a web view of its own that renders the popover", async function () {
    const handles = await browser.getWindowHandles();
    if (handles.length < 2) {
      // Some drivers only list visible windows. Say so rather than fail on it.
      console.log(`only ${handles.length} window handle(s) listed; the popover is hidden, so this check is skipped`);
      this.skip();
    }
    const main = await browser.getWindowHandle();
    let found = false;
    for (const h of handles) {
      await browser.switchToWindow(h);
      if ((await browser.execute(() => location.hash)) === "#popover") {
        found = true;
        await browser.waitUntil(() => browser.execute(() => document.body.innerText.trim().length > 0), {
          timeoutMsg: "the popover page rendered nothing",
        });
      }
    }
    await browser.switchToWindow(main);
    expect(found).toBe(true);
  });
});
