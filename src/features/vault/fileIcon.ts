import type { DocumentKind } from "../../lib/files";
import type { IconName } from "../../ui";

/** The icon a document has in the sidebar, the tabs and the palette. */
export function iconForKind(kind?: DocumentKind): IconName {
  if (kind === "csv") return "table";
  if (kind === "mdx") return "fileCode";
  if (kind === "docx") return "fileType";
  if (kind === "xlsx") return "fileSpreadsheet";
  return "fileText";
}
