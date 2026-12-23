import type { DocumentKind } from "./files";

/**
 * An open Word or Excel file. Its tab holds it for as long as it is open, whether or not it shows; it never becomes
 * text, and what the app does not know in it stays as it was in the file.
 */
export interface OfficeDocument {
  readonly kind: OfficeKind;
  /** Saves what is open now. */
  save(filePath: string): Promise<void>;
  /** Writes it as a PDF and gives its size in bytes. */
  exportPdf(filePath: string): Promise<number>;
  /** The file as the search of all files reads it. */
  searchText(): string;
  /** What saving to that path would leave out, in sentences. */
  losses(filePath: string): string[];
  /** Calls back on every change the user makes. */
  onChange(listener: () => void): void;
  dispose(): void;
}

export type OfficeKind = Extract<DocumentKind, "docx" | "xlsx">;

export function isOfficeKind(kind: DocumentKind): kind is OfficeKind {
  return kind === "docx" || kind === "xlsx";
}
