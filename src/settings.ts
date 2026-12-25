import { setTheme, signal, Storage } from "nsh";
import appTheme from "../theme.json";

/** How the page of a document looks: white as paper, or in the colors of the app. */
export type PageStyle = "white" | "app";
/** How wide the text of a note runs. */
export type TextWidth = "narrow" | "normal" | "wide" | "full";

export interface Settings {
  pageStyle: PageStyle;
  textWidth: TextWidth;
  /** The size of a note's text, in points. */
  textSize: number;
  /** Open the documents and folders of the last time again. */
  reopenTabs: boolean;
  /** Download new versions and install them as the app quits. */
  autoUpdate: boolean;
}

const DEFAULTS: Settings = {
  pageStyle: "white",
  textWidth: "normal",
  textSize: 16,
  reopenTabs: true,
  autoUpdate: true,
};

export const TEXT_SIZES = [14, 15, 16, 17, 18, 20];
export const TEXT_WIDTH_PT: Record<TextWidth, number | null> = { narrow: 600, normal: 700, wide: 900, full: null };

/** The widest a view with `px-8` gets, so that its text is as wide as the setting says. */
export function noteMaxWidth(): number | undefined {
  const text = TEXT_WIDTH_PT[settings().textWidth];
  return text === null ? undefined : text + 64;
}

const STORAGE_KEY = "commahash.settings";
const _settings = signal<Settings>(DEFAULTS);

/** The user's settings. */
export const settings = (): Settings => _settings();

/** The sizes of a note's text, for its level of heading; 0 is running text. */
export function noteTextStyle(level = 0): { fontSize: number; lineHeight: number } {
  const size = _settings().textSize;
  const fontSize = Math.round(size * ([1, 1.5, 1.25, 1.125, 1][level] ?? 1));
  return { fontSize, lineHeight: Math.round(fontSize * (level === 0 ? 1.75 : 1.5)) };
}

type CssVars = Record<string, string | number>;

/** The app color each page color takes when the page follows the app. */
function appColorOf(pageToken: string): string {
  if (pageToken === "page") return "background";
  if (pageToken === "page-code") return "code-bg";
  return pageToken.slice("page-".length);
}

function showPageStyle(style: PageStyle): void {
  if (style === "white") {
    setTheme(null);
    return;
  }
  const { theme, light, dark } = appTheme.cssVars as { theme: CssVars; light: CssVars; dark: CssVars };
  const following: CssVars = { ...dark };
  for (const name of Object.keys(dark)) {
    // The desk behind the pages is the app's either way.
    if ((name === "page" || name.startsWith("page-")) && name !== "page-desk") following[name] = dark[appColorOf(name)];
  }
  setTheme({ cssVars: { theme, light, dark: following } });
}

/** The stored settings that still make sense; the defaults for the others. */
function readStored(stored: string | null): Settings {
  if (!stored) return DEFAULTS;
  try {
    const saved = JSON.parse(stored) as Partial<Settings>;
    return {
      pageStyle: saved.pageStyle === "app" ? "app" : "white",
      textWidth: saved.textWidth && saved.textWidth in TEXT_WIDTH_PT ? saved.textWidth : DEFAULTS.textWidth,
      textSize: TEXT_SIZES.includes(Number(saved.textSize)) ? Number(saved.textSize) : DEFAULTS.textSize,
      reopenTabs: saved.reopenTabs !== false,
      autoUpdate: saved.autoUpdate !== false,
    };
  } catch {
    return DEFAULTS;
  }
}

/** Reads the stored settings and shows them. */
export async function loadSettings(): Promise<void> {
  const next = readStored(await Storage.getItem(STORAGE_KEY).catch(() => null));
  _settings.set(next);
  if (next.pageStyle !== "white") showPageStyle(next.pageStyle);
}

export function changeSettings(change: Partial<Settings>): void {
  const next = { ..._settings(), ...change };
  if (next.pageStyle !== _settings().pageStyle) showPageStyle(next.pageStyle);
  _settings.set(next);
  void Storage.setItem(STORAGE_KEY, JSON.stringify(next)).catch(() => {});
}
