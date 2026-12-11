// End-to-end tests of the built app, driven through tauri-driver and the
// system's WebDriver (WebKitWebDriver on Linux, msedgedriver on Windows).
// WebDriver does not support macOS, where docs/desktop.md D13 keeps a manual
// checklist and scripts/smoke.sh instead.
//
// Needs: the app built without a bundle (`tauri build --debug --no-bundle`),
// the `tunwarden` and `fake-tunnel` binaries next to it, and `tauri-driver`
// on PATH. CI does all of this in .github/workflows/ci.yml (job `e2e`).
//
//   pnpm --filter tunwarden-desktop e2e
import { execFileSync, spawn } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import path from "node:path";
import { PORTS, WORK_DIR } from "./shared.mjs";

const exe = process.platform === "win32" ? ".exe" : "";
const root = path.resolve(import.meta.dirname, "../../..");
const debug = path.join(process.env.CARGO_TARGET_DIR ?? path.join(root, "target"), "debug");
const bin = (name) => path.join(debug, name + exe);

// The app finds its config, state and daemon through these. They are set at the
// top level, not in a hook, because the worker that starts the app reads this
// file too. The app starts the daemon, which inherits them.
process.env.TUNWARDEN_CONFIG = path.join(WORK_DIR, "config.toml");
process.env.TUNWARDEN_STATE_DIR = path.join(WORK_DIR, "state");

/** A tunnel entry running fake-tunnel on `port`. TOML literal strings keep Windows paths as they are. */
function tunnel(name, port, extra = "") {
  return `[[tunnels]]
name = "${name}"
${extra}command = '''${"'" + bin("fake-tunnel") + "'"} --listen 127.0.0.1:${port}'''
forwards = [{ local_port = ${port} }]
`;
}

/** Waits until something accepts connections on `port`, or fails after `ms`. */
async function waitForPort(port, ms) {
  const deadline = Date.now() + ms;
  for (;;) {
    const open = await new Promise((resolve) => {
      const s = net.connect({ port, host: "127.0.0.1" }, () => (s.destroy(), resolve(true)));
      s.on("error", () => resolve(false));
    });
    if (open) return;
    if (Date.now() > deadline) throw new Error(`nothing listens on port ${port}`);
    await new Promise((r) => setTimeout(r, 200));
  }
}

let driver = null;

export const config = {
  host: "127.0.0.1",
  port: 4444,
  specs: ["./specs/**/*.e2e.mjs"],
  maxInstances: 1,
  capabilities: [{ maxInstances: 1, "tauri:options": { application: bin("tunwarden-desktop") } }],
  logLevel: "warn",
  reporters: ["spec"],
  framework: "mocha",
  mochaOpts: { ui: "bdd", timeout: 120_000 },
  waitforTimeout: 30_000,

  onPrepare() {
    for (const name of ["tunwarden-desktop", "tunwarden", "fake-tunnel"]) {
      if (!fs.existsSync(bin(name))) throw new Error(`${bin(name)} is missing; build it first (see the top of this file)`);
    }
    fs.rmSync(WORK_DIR, { recursive: true, force: true });
    fs.mkdirSync(WORK_DIR, { recursive: true });
    fs.writeFileSync(
      process.env.TUNWARDEN_CONFIG,
      `version = 1\n${tunnel("demo", PORTS.demo, 'groups = ["daily"]\n')}${tunnel("other", PORTS.other)}`,
    );
  },

  async beforeSession() {
    driver = spawn("tauri-driver", [], { stdio: [null, process.stdout, process.stderr] });
    driver.on("error", (e) => console.error(`cannot start tauri-driver: ${e.message}`));
    await waitForPort(4444, 30_000);
  },

  afterSession() {
    driver?.kill();
    driver = null;
  },

  onComplete() {
    // The daemon outlives the app by design; stop it so the runner is clean.
    try {
      execFileSync(bin("tunwarden"), ["daemon", "stop"], { env: process.env, stdio: "ignore", timeout: 30_000 });
    } catch {
      // Already stopped, or never started: the specs say which.
    }
  },
};
