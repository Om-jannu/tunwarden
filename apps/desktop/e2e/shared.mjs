// Values the WebdriverIO config and the specs both need.
import os from "node:os";
import path from "node:path";

/** The tunnels' local ports. Fixed, because the config is written before the app starts. */
export const PORTS = { demo: 17660, other: 17661 };

/** Config, state and logs of the app under test. CI sets E2E_WORK_DIR to find them again. */
export const WORK_DIR = process.env.E2E_WORK_DIR ?? path.join(os.tmpdir(), "tunwarden-e2e");
