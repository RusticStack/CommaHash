import fs from "fs/promises";
import { expect, open, test, type App } from "nsh/test";
import path from "path";
import process from "process";

const SLOW = { timeout: 30_000 };
const INSTALLED = { version: "1.8.0", build: 11, nshVersion: "0.11.0", packages: false };
const NEWER = { version: "1.9.0", notes: null, url: "https://example.com/app.zip", canInstall: true, shell: false };

/** The app as an installed copy, with `updater` in place of the functions of `nsh/updater`. */
async function installed(updater: Record<string, () => unknown>, settings: object = {}): Promise<{ app: App; note: string }> {
  const dir = path.resolve(".nsh", "test-vaults", `update-${Date.now()}`);
  const note = path.join(dir, "Note.md");
  await fs.mkdir(dir, { recursive: true });
  await fs.writeFile(note, "first\n");
  const app = await open("./App.tsx", {
    platform: process.platform === "linux" ? "linux" : "windows",
    width: 1320,
    height: 840,
    storage: {
      "commahash.vaultRoot": dir,
      "commahash.autosave": "false",
      "commahash.settings": JSON.stringify(settings),
    },
    modules: {
      "commahash-native": { "SystemNative.launchFileArgs": [note] },
      "nsh/updater": {
        shellInfo: INSTALLED,
        checkForUpdate: () => NEWER,
        downloadUpdate: () => undefined,
        installOnQuit: () => undefined,
        ...updater,
      },
    },
  });
  await app.waitFor("label:Close Note.md", SLOW);
  return { app, note };
}

test("a new version downloads by itself, and restarting into it asks about unsaved edits first", async () => {
  const steps: string[] = [];
  const { app, note } = await installed({
    downloadUpdate: () => void steps.push("download"),
    installOnQuit: () => void steps.push("wait for quit"),
    installAndRestart: () => void steps.push("restart"),
  });
  await app.waitFor("Restart to update", SLOW);
  expect(steps).toEqual(["download", "wait for quit"]);

  await app.press("id:mode-source");
  await app.waitFor("label:Source editor for Note.md", SLOW);
  await app.type("label:Source editor for Note.md", "second");
  await app.waitFor("id:toolbar-save-btn", SLOW);

  let answer = "Cancel";
  app.onDialog(() => answer);
  await app.press("id:status-update");
  await app.wait(300);
  expect(steps.length).toBe(2);
  expect(await fs.readFile(note, "utf8")).toBe("first\n");

  answer = "Save";
  await app.press("id:status-update");
  await app.waitUntil(() => steps.length === 3, SLOW);
  expect(steps[2]).toBe("restart");
  expect(await fs.readFile(note, "utf8")).toBe("secondfirst\n");
});

test("with automatic updates off, only the user looks for a new version", async () => {
  let checks = 0;
  const { app } = await installed({ checkForUpdate: () => (checks++, null) }, { autoUpdate: false });
  await app.wait(6_000);
  expect(checks).toBe(0);
  await app.keyboard.press("mod+,");
  await app.waitFor("Version 1.8.0", SLOW);
  await app.press("id:update-btn");
  await app.waitFor("This is the newest version.", SLOW);
  expect(checks).toBe(1);
});

test("a copy that cannot replace itself leads to the download page", async () => {
  const { app } = await installed({ checkForUpdate: () => ({ ...NEWER, canInstall: false }) });
  await app.waitFor("Update available", SLOW);
  await app.press("id:status-update");
  expect(app.openedUrls()).toEqual(["https://github.com/RusticStack/CommaHash/releases/latest"]);
});

test("a check that fails says so, and the next one can succeed", async () => {
  let online = false;
  const { app } = await installed(
    {
      checkForUpdate: () => {
        if (!online) throw new Error("no route to host");
        return NEWER;
      },
    },
    { autoUpdate: false },
  );
  await app.keyboard.press("mod+,");
  await app.press("id:update-btn");
  await app.waitFor("Could not get the newest version. Check your connection and try again.", SLOW);
  online = true;
  await app.press("id:update-btn");
  await app.waitFor("Version 1.9.0 is ready. It installs when you close CommaHash.", SLOW);
  await app.waitFor("Restart now", SLOW);
});
