import { cleanup, openUrl, signal } from "nsh";
import { checkForUpdate, downloadUpdate, installAndRestart, installOnQuit, shellInfo } from "nsh/updater";
import { settings } from "./settings";
import { setSettingsDialogOpen, settleAllEdits } from "./store";

export type UpdateState =
  | { step: "idle" }
  | { step: "checking" }
  | { step: "current" }
  | { step: "downloading"; version: string; percent: number | null }
  /** Unpacked and checked: it takes the app's place when the app quits. */
  | { step: "ready"; version: string }
  /** This copy cannot replace itself: a system package, or a folder only an administrator writes. */
  | { step: "manual"; version: string }
  /** `message` says what to do; why it failed is in the log. */
  | { step: "failed"; message: string };

const DOWNLOAD_PAGE = "https://github.com/RusticStack/CommaHash/releases/latest";
const FIRST_CHECK_MS = 5_000;
const CHECK_EVERY_MS = 4 * 60 * 60 * 1000;

const _state = signal<UpdateState>({ step: "idle" });
let checking: Promise<void> | null = null;

function fail(message: string, error: unknown): void {
  console.warn("update:", error);
  _state.set({ step: "failed", message });
}

export const updateState = (): UpdateState => _state();

/** The version that runs; `null` in a development run, which does not update. */
export const appVersion = (): string | null => shellInfo().version ?? null;

/** Looks for a newer version, downloads it, and leaves it to be installed as the app quits. */
export function checkForUpdates(): Promise<void> {
  // An update that waits stays: another check would drop its download.
  if (_state().step === "ready") return Promise.resolve();
  checking ??= findAndDownload().finally(() => (checking = null));
  return checking;
}

async function findAndDownload(): Promise<void> {
  _state.set({ step: "checking" });
  try {
    const update = await checkForUpdate();
    if (!update) {
      _state.set({ step: "current" });
      return;
    }
    const { version } = update;
    if (!update.canInstall) {
      _state.set({ step: "manual", version });
      return;
    }
    _state.set({ step: "downloading", version, percent: null });
    await downloadUpdate(({ received, total }) => {
      if (total) _state.set({ step: "downloading", version, percent: Math.floor((received / total) * 100) });
    });
    await installOnQuit();
    _state.set({ step: "ready", version });
  } catch (error) {
    fail("Could not get the newest version. Check your connection and try again.", error);
  }
}

/** Shows the version and its updates, and looks for a newer one. */
export function showUpdates(): void {
  setSettingsDialogOpen(true);
  void checkForUpdates();
}

/** Restarts into the update that waits, once the user has decided about unsaved edits. */
export async function restartToUpdate(): Promise<void> {
  if (!(await settleAllEdits())) return;
  try {
    await installAndRestart();
  } catch (error) {
    fail("Could not install the new version. Try again, or get it from the download page.", error);
  }
}

export function openDownloadPage(): void {
  void openUrl(DOWNLOAD_PAGE);
}

/** Checks soon after the start and every few hours, while the user wants updates. */
export function watchForUpdates(): void {
  if (!appVersion()) return;
  const check = () => {
    if (settings().autoUpdate) void checkForUpdates();
  };
  const first = setTimeout(check, FIRST_CHECK_MS);
  const every = setInterval(check, CHECK_EVERY_MS);
  cleanup(() => {
    clearTimeout(first);
    clearInterval(every);
  });
}
