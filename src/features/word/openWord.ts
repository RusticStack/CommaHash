import { WordDocument, type NativeWordPage, type NativeWordStyle } from "commahash-native";
import { signal, untracked, type Signal } from "nsh";
import type { RichEditorSession } from "nsh/base";
import type { OfficeDocument } from "../../lib/office";
import { indexStyles, type WordStyles } from "./wordLook";
import { wordNodeViews } from "./wordNodeViews";
import { createWordSession } from "./wordSchema";

/** A Word document that is open: the file it came from, and what the user makes of it. */
export class OpenWord implements OfficeDocument {
  readonly session: RichEditorSession;
  readonly page: Signal<NativeWordPage>;
  readonly zoom = signal(1);
  /** The styles in the file's own order. */
  readonly styleList: NativeWordStyle[];
  readonly styles: WordStyles;
  /** What the file has that the editor does not show, in sentences. */
  readonly notes: string[];
  readonly #file: WordDocument;
  readonly #listeners: (() => void)[] = [];
  #hasOwnPage = false;
  /** What the last save wrote. */
  #saved: string | null = null;

  private constructor(file: WordDocument) {
    this.#file = file;
    this.session = createWordSession(file.content(), wordNodeViews);
    this.page = signal(file.page());
    this.styleList = file.styles();
    this.styles = indexStyles(this.styleList);
    this.notes = file.notes();
    this.session.on("update", () => this.#changed());
  }

  static async open(filePath: string): Promise<OpenWord> {
    return new OpenWord(await WordDocument.fromFileAsync(filePath));
  }

  static async blank(): Promise<OpenWord> {
    return new OpenWord(await WordDocument.createAsync());
  }

  setPage(page: NativeWordPage): void {
    this.#hasOwnPage = true;
    this.page.set(page);
    this.#changed();
  }

  async save(filePath: string): Promise<void> {
    const content = this.#content();
    await this.#file.saveToFileAsync(filePath, content, this.#ownPage());
    this.#saved = content;
  }

  exportPdf(filePath: string): Promise<number> {
    return this.#file.exportPdfToFileAsync(filePath, this.#content(), this.#ownPage());
  }

  searchText(): string {
    return this.#saved === null ? this.#file.plainText() : this.#file.plainTextOf(this.#saved);
  }

  losses(): string[] {
    // What the editor does not know stays in the file, and is in `notes`.
    return [];
  }

  onChange(listener: () => void): void {
    this.#listeners.push(listener);
  }

  dispose(): void {
    this.#listeners.length = 0;
    this.session.dispose();
    this.#file.dispose();
  }

  #content(): string {
    return JSON.stringify(this.session.doc);
  }

  /** The page when the user set it: else the file keeps its own, with what the app does not know of it. */
  #ownPage(): NativeWordPage | null {
    return this.#hasOwnPage ? untracked(this.page) : null;
  }

  #changed(): void {
    for (const listener of this.#listeners) listener();
  }
}
