import fs from "fs/promises";
import { effect, signal, Text, View } from "nsh";
import path from "path";
import { getBaseNameWithoutExt } from "../../lib/files";
import { isOfficeKind } from "../../lib/office";
import {
  pickNativeSaveFile,
  revealActionLabel,
  safeHomeDir,
} from "../../lib/vaultFs";
import {
  a4IncludeFrontmatter,
  a4MarginPreset,
  a4ShowFooter,
  a4ShowHeader,
  activeTabId,
  closeExportDialog,
  exportDefaultFormat,
  exportDialogOpen,
  revealFile,
  setA4IncludeFrontmatter,
  setA4MarginPreset,
  setA4ShowFooter,
  setA4ShowHeader,
  tabKind,
  tabPath,
  tabTitle,
  vaultRoot,
  type A4MarginPreset,
} from "../../store";
import {
  Button,
  Checkbox,
  confirmAction,
  Dialog,
  Field,
  SegmentedTab,
  SegmentedTabs,
  Select,
  showToast,
  Surface,
} from "../../ui";
import { exportTab } from "./exportTab";

/** Exports the active document to PDF, and one that is no Word or Excel file to DOCX. */
export function ExportDialog() {
  const computeDefaultPath = (fmt: "pdf" | "docx") => {
    const id = activeTabId();
    const base = id ? getBaseNameWithoutExt(tabTitle(id)) : "document";
    const p = id ? tabPath(id) : null;
    const dir = p ? path.dirname(p) : vaultRoot() ?? safeHomeDir();
    return path.join(dir, `${base}.${fmt}`);
  };

  /** A Word or Excel file: it has pages of its own, and is in its format already. */
  const isOffice = () => {
    const id = activeTabId();
    return id !== null && isOfficeKind(tabKind(id));
  };

  const initialFmt = exportDefaultFormat();
  const format = signal<"pdf" | "docx">(initialFmt);
  const destPath = signal(computeDefaultPath(initialFmt));
  const exporting = signal(false);
  const lastExportedPath = signal<string | null>(null);
  const error = signal<string | null>(null);
  /** The path from the system's save dialog, which asks before a file is replaced. */
  let pickedPath: string | null = null;

  effect(() => {
    if (exportDialogOpen()) {
      pickedPath = null;
      const fmt = exportDefaultFormat();
      format.set(fmt);
      destPath.set(computeDefaultPath(fmt));
      lastExportedPath.set(null);
      error.set(null);
    }
  });

  const switchFormat = (next: "pdf" | "docx") => {
    format.set(next);
    const cur = destPath().trim();
    if (cur) {
      destPath.set(cur.replace(/\.(pdf|docx)$/i, `.${next}`));
    } else {
      destPath.set(computeDefaultPath(next));
    }
    error.set(null);
  };

  const browseSavePath = async () => {
    const id = activeTabId();
    const base = id ? getBaseNameWithoutExt(tabTitle(id)) : "document";
    const dir = destPath() ? path.dirname(destPath()) : vaultRoot() ?? safeHomeDir();
    const picked = await pickNativeSaveFile(`${base}.${format()}`, format(), dir);
    if (picked) {
      pickedPath = picked;
      destPath.set(picked);
      error.set(null);
    }
  };

  const runExport = async () => {
    const id = activeTabId();
    if (!id) return;
    const outPath = destPath().trim();
    if (!outPath) {
      error.set("Choose a destination path for the exported file.");
      return;
    }

    if (
      outPath !== pickedPath &&
      (await fs.exists(outPath)) &&
      !(await confirmAction({
        title: `Replace “${path.basename(outPath)}”?`,
        description: "There is already a file with this name. Exporting replaces it.",
        confirmLabel: "Replace",
        destructive: true,
      }))
    ) {
      return;
    }

    // The answer was for this time only.
    pickedPath = null;
    exporting.set(true);
    error.set(null);
    try {
      const writtenBytes = await exportTab(id, format(), outPath);

      lastExportedPath.set(outPath);
      const kb = Math.max(1, Math.round(writtenBytes / 1024));
      showToast(`Exported ${path.basename(outPath)} (${kb} KB)`, {
        description: outPath,
        tone: "success",
      });
    } catch (err) {
      error.set(err instanceof Error ? err.message : String(err));
    } finally {
      exporting.set(false);
    }
  };

  return (
    <Dialog
      open={exportDialogOpen()}
      onOpenChange={(open) => {
        if (!open) closeExportDialog();
      }}
      title="Export document"
      description={
        activeTabId()
          ? isOffice()
            ? `Save “${tabTitle(activeTabId()!)}” as a PDF, on its own pages.`
            : `Export “${tabTitle(activeTabId()!)}” with A4 layout matching your preview settings.`
          : "Choose an output format and destination."
      }
      width="md"
      testID="export-dialog"
      footer={
        <>
          <If when={lastExportedPath()}>
            {(saved) => (
              <Button
                variant="outline"
                label={revealActionLabel()}
                icon="externalLink"
                testID="reveal-export-btn"
                onPress={() => void revealFile(saved())}
              />
            )}
          </If>
          <Button variant="secondary" label="Close" onPress={closeExportDialog} />
          <Button
            variant="primary"
            label={exporting() ? "Exporting…" : `Export ${format().toUpperCase()}`}
            icon="download"
            loading={exporting()}
            testID="confirm-export-btn"
            onPress={() => void runExport()}
          />
        </>
      }
    >
      <View class="gap-4">
        <If when={!isOffice()}>
        <View class="gap-1.5">
          <Text class="text-xs font-medium text-foreground">Format</Text>
          <SegmentedTabs accessibilityLabel="Export format">
            <SegmentedTab
              label="PDF (A4 Print)"
              icon="printer"
              selected={format() === "pdf"}
              onPress={() => switchFormat("pdf")}
            />
            <SegmentedTab
              label="Word (.docx)"
              icon="fileOutput"
              selected={format() === "docx"}
              onPress={() => switchFormat("docx")}
            />
          </SegmentedTabs>
        </View>
        </If>

        <View class="flex-row items-end gap-2">
          <Field
            label="Save to"
            value={destPath()}
            onChange={(v) => {
              destPath.set(v);
              error.set(null);
            }}
            onSubmit={() => void runExport()}
            error={error()}
            mono
            class="flex-1"
            testID="export-path-input"
          />
          <Button
            variant="outline"
            size="md"
            label="Browse…"
            icon="folderOpen"
            onPress={() => void browseSavePath()}
          />
        </View>

        <If when={!isOffice()}>
        <Surface variant="soft" class="p-3.5 gap-3">
          <View class="flex-row items-center justify-between gap-3">
            <Text class="text-xs font-medium text-foreground">A4 page margins</Text>
            <Select
              accessibilityLabel="Export A4 margins"
              size="xs"
              value={a4MarginPreset()}
              onChange={(v) => {
                if (v === "narrow" || v === "standard" || v === "wide") {
                  setA4MarginPreset(v as A4MarginPreset);
                }
              }}
              items={[
                { value: "narrow", label: "Narrow (15 mm)" },
                { value: "standard", label: "Standard (25 mm)" },
                { value: "wide", label: "Wide (32 mm)" },
              ]}
              class="w-40"
            />
          </View>
          <View class="gap-2">
            <Checkbox
              checked={a4ShowHeader()}
              onChange={setA4ShowHeader}
              label="Title at the top of each page"
            />
            <Checkbox
              checked={a4ShowFooter()}
              onChange={setA4ShowFooter}
              label="Page numbers"
            />
            <If when={activeTabId() ? tabKind(activeTabId()!) !== "csv" : true}>
              <Checkbox
                checked={a4IncludeFrontmatter()}
                onChange={setA4IncludeFrontmatter}
                label="Properties of the note"
              />
            </If>
          </View>
        </Surface>
        </If>
      </View>
    </Dialog>
  );
}
