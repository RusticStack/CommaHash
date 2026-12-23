import {
  SystemNative,
  type NativeDefaultAppsStatus,
  type NativeFileFormatStatus,
} from "commahash-native";
import { computed, effect, Image, Scroll, signal, Text, View } from "nsh";
import { defaultAppsDialogOpen, setDefaultAppsDialogOpen } from "../../store";
import {
  Badge,
  Button,
  Checkbox,
  Dialog,
  Icon,
  showToast,
  Spinner,
  Surface,
} from "../../ui";

type FormatGroup = "markdown" | "csv" | "word" | "excel";

const FORMAT_GROUPS: { group: FormatGroup; title: string }[] = [
  { group: "markdown", title: "Notes" },
  { group: "word", title: "Word documents" },
  { group: "excel", title: "Excel workbooks" },
  { group: "csv", title: "CSV tables" },
];

const FORMAT_PREVIEW_URIS: Record<FormatGroup, string> = {
  markdown: `data:image/svg+xml;utf8,${encodeURIComponent(
    '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">' +
      '<path d="M6 2h8l5 5v13a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2z" fill="#f4f8ff" stroke="#b9ccef" stroke-width="1"/>' +
      '<path d="M14 2v4a1 1 0 0 0 1 1h4z" fill="#dbe9ff"/>' +
      '<path d="M8.5 7.5h5M8.5 10.5h7" stroke="#5b95f9" stroke-width="1.35" stroke-linecap="round"/>' +
      '<rect x="2" y="13.5" width="16.5" height="7" rx="2" fill="#1e5fe0"/>' +
      '<text x="10.25" y="18.7" text-anchor="middle" font-family="Segoe UI, Arial, sans-serif" font-size="5.6" font-weight="700" fill="#ffffff">MD</text>' +
      "</svg>",
  )}`,
  csv: `data:image/svg+xml;utf8,${encodeURIComponent(
    '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">' +
      '<path d="M6 2h8l5 5v13a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2z" fill="#f3fbf6" stroke="#b6dec5" stroke-width="1"/>' +
      '<path d="M14 2v4a1 1 0 0 0 1 1h4z" fill="#d7f3e2"/>' +
      '<rect x="7" y="7" width="9" height="5" rx="1" fill="#e2f5e9" stroke="#21a366" stroke-width="0.9"/>' +
      '<path d="M7 9.5h9M10 7v5M13 7v5" stroke="#21a366" stroke-width="0.8"/>' +
      '<rect x="2" y="13.5" width="16.5" height="7" rx="2" fill="#18844c"/>' +
      '<text x="10.25" y="18.7" text-anchor="middle" font-family="Segoe UI, Arial, sans-serif" font-size="5.4" font-weight="700" fill="#ffffff">CSV</text>' +
      "</svg>",
  )}`,
  word: `data:image/svg+xml;utf8,${encodeURIComponent(
    '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">' +
      '<path d="M6 2h8l5 5v13a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2z" fill="#f8f6ff" stroke="#c3b8ea" stroke-width="1"/>' +
      '<path d="M14 2v4a1 1 0 0 0 1 1h4z" fill="#e6dffb"/>' +
      '<path d="M7 6.5h5" stroke="#6848d6" stroke-width="1.5" stroke-linecap="round"/><path d="M7 9h9M7 11.2h9" stroke="#a9a3c9" stroke-width="1" stroke-linecap="round"/>' +
      '<rect x="2" y="13.5" width="16.5" height="7" rx="2" fill="#5b3cc4"/>' +
      '<text x="10.25" y="18.7" text-anchor="middle" font-family="Segoe UI, Arial, sans-serif" font-size="5.4" font-weight="700" fill="#ffffff">DOC</text>' +
      "</svg>",
  )}`,
  excel: `data:image/svg+xml;utf8,${encodeURIComponent(
    '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">' +
      '<path d="M6 2h8l5 5v13a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2z" fill="#f2fafb" stroke="#a9d4d8" stroke-width="1"/>' +
      '<path d="M14 2v4a1 1 0 0 0 1 1h4z" fill="#d3eff1"/>' +
      '<path d="M8 12V10M11 12V8.5M14 12V7.5" stroke="#0e808c" stroke-width="1.8" stroke-linecap="round"/>' +
      '<rect x="2" y="13.5" width="16.5" height="7" rx="2" fill="#0c7480"/>' +
      '<text x="10.25" y="18.7" text-anchor="middle" font-family="Segoe UI, Arial, sans-serif" font-size="5.4" font-weight="700" fill="#ffffff">XLS</text>' +
      "</svg>",
  )}`,
};

/**
 * Makes CommaHash the program the system opens documents and tables with (Windows HKCU + Settings deep link,
 * Linux xdg-mime, and macOS LaunchServices).
 */
export function DefaultAppsDialog() {
  const status = signal<NativeDefaultAppsStatus | null>(null);
  const selectedExts = signal<string[]>([]);
  const loading = signal(true);
  const busy = signal(false);
  const feedback = signal<{ tone: "success" | "info" | "warning"; text: string } | null>(null);

  const loadStatus = async (preserveSelection = false) => {
    loading.set(true);
    try {
      const next = await SystemNative.getDefaultAppsStatus();
      status.set(next);
      if (!preserveSelection) {
        const preselected = next.formats
          .filter((f) => f.isDefault || f.isRegistered || f.defaultSelected)
          .map((f) => f.ext);
        selectedExts.set(preselected);
      }
    } catch (err) {
      feedback.set({
        tone: "warning",
        text: err instanceof Error ? err.message : String(err),
      });
    } finally {
      loading.set(false);
    }
  };

  effect(() => {
    if (defaultAppsDialogOpen()) {
      feedback.set(null);
      void loadStatus(false);
    }
  });

  const formatsOf = (group: FormatGroup): NativeFileFormatStatus[] =>
    (status()?.formats ?? []).filter((format) => format.group === group);

  const isSelected = (ext: string) => selectedExts().includes(ext);

  const toggleExt = (ext: string, checked: boolean) => {
    selectedExts.update((prev) => {
      if (checked) return prev.includes(ext) ? prev : [...prev, ext];
      return prev.filter((e) => e !== ext);
    });
  };

  const selectRecommended = () => {
    const fmts = status()?.formats ?? [];
    selectedExts.set(fmts.filter((f) => f.defaultSelected).map((f) => f.ext));
  };

  const selectAll = () => {
    const fmts = status()?.formats ?? [];
    selectedExts.set(fmts.map((f) => f.ext));
  };

  const needsOsSettings = computed(() => {
    const st = status();
    if (!st) return false;
    return st.formats.some((f) => selectedExts().includes(f.ext) && f.needsOsSettings);
  });

  const applyDefaults = async () => {
    const exts = selectedExts();
    if (exts.length === 0) {
      feedback.set({ tone: "warning", text: "Select at least one file format first." });
      return;
    }
    busy.set(true);
    feedback.set(null);
    try {
      const res = await SystemNative.setDefaultApps(exts);
      await loadStatus(true);
      feedback.set({
        tone: res.ok ? (res.needsOsSettings ? "info" : "success") : "warning",
        text: res.message,
      });
      if (res.ok) {
        showToast(
          res.needsOsSettings ? "Registered CommaHash with OS" : "Default file formats updated",
          { description: res.message, tone: res.needsOsSettings ? "info" : "success" },
        );
      }
    } catch (err) {
      feedback.set({
        tone: "warning",
        text: err instanceof Error ? err.message : String(err),
      });
    } finally {
      busy.set(false);
    }
  };

  const removeDefaults = async () => {
    busy.set(true);
    feedback.set(null);
    try {
      const res = await SystemNative.unregisterDefaultApps();
      await loadStatus(false);
      feedback.set({ tone: "info", text: res.message });
      if (res.ok) {
        showToast("Removed CommaHash file associations", { tone: "info", timeout: 2200 });
      }
    } catch (err) {
      feedback.set({
        tone: "warning",
        text: err instanceof Error ? err.message : String(err),
      });
    } finally {
      busy.set(false);
    }
  };

  const openSystemSettings = async () => {
    try {
      const ok = await SystemNative.openOsDefaultAppsSettings();
      if (!ok) {
        showToast("Could not open OS Default Apps settings", { tone: "warning" });
      }
    } catch {
      showToast("Could not open OS Default Apps settings", { tone: "warning" });
    }
  };

  const renderFormatRow = (fmt: NativeFileFormatStatus) => {
    const badgeLabel = fmt.isDefault
      ? "Default"
      : fmt.isRegistered && fmt.currentHandler
        ? fmt.currentHandler
        : fmt.isRegistered
          ? "Registered"
          : fmt.currentHandler || "Not set";
    const badgeTone = fmt.isDefault ? "success" : fmt.isRegistered ? "info" : "neutral";

    return (
      <View class="flex-row items-center justify-between gap-2 py-0.5">
        <Checkbox
          checked={isSelected(fmt.ext)}
          onChange={(checked) => toggleExt(fmt.ext, checked)}
          label={fmt.label}
        />
        <Badge label={badgeLabel} tone={badgeTone} />
      </View>
    );
  };

  const osSettingsLabel = () => {
    const p = status()?.platform;
    if (p === "windows") return "Windows Default Apps…";
    if (p === "macos") return "Reveal CommaHash.app";
    return "Default Apps Settings…";
  };

  return (
    <Dialog
      open={defaultAppsDialogOpen()}
      onOpenChange={setDefaultAppsDialogOpen}
      title="Default file associations"
      description="Open these files in CommaHash when you double-click them."
      width="md"
      testID="default-apps-dialog"
      footer={
        <>
          <If when={status()?.anyRegistered && !status()?.isDevRuntime}>
            <Button
              variant="ghost"
              label="Remove"
              disabled={busy()}
              onPress={() => void removeDefaults()}
            />
          </If>
          <If when={needsOsSettings() || status()?.platform === "windows"}>
            <Button
              variant="outline"
              label={osSettingsLabel()}
              icon="externalLink"
              testID="open-os-default-apps-btn"
              onPress={() => void openSystemSettings()}
            />
          </If>
          <Button
            variant="secondary"
            label="Close"
            onPress={() => setDefaultAppsDialogOpen(false)}
          />
          <Button
            variant="primary"
            label={busy() ? "Applying…" : "Set as Default"}
            icon="checkCircle"
            loading={busy()}
            disabled={loading() || busy() || selectedExts().length === 0 || Boolean(status()?.isDevRuntime)}
            testID="apply-default-apps-btn"
            onPress={() => void applyDefaults()}
          />
        </>
      }
    >
      <If
        when={!loading() ? status() : null}
        else={
          <View class="items-center justify-center py-8">
            <Spinner label="Checking OS file associations…" />
          </View>
        }
      >
        {(st) => (
          <View class="gap-3">
            <View class="flex-row items-center justify-between">
              <Text class="text-xs font-medium text-muted-foreground">
                {`${selectedExts().length} of ${st().formats.length} formats selected`}
              </Text>
              <View class="flex-row items-center gap-1">
                <Button variant="ghost" size="xs" label="Recommended" onPress={selectRecommended} />
                <Button variant="ghost" size="xs" label="Select all" onPress={selectAll} />
              </View>
            </View>

            <Scroll class="max-h-96 min-h-0" contentClass="gap-3" accessibilityLabel="File formats">
              <Each of={FORMAT_GROUPS} key={(one: (typeof FORMAT_GROUPS)[number]) => one.group}>
                {(one) => (
                  <Surface variant="soft" class="p-3.5 gap-2">
                    <View class="flex-row items-center gap-2 pb-0.5">
                      <Image src={FORMAT_PREVIEW_URIS[one().group]} accessibilityElementsHidden style={{ width: 20, height: 20 }} />
                      <Text class="text-xs font-medium text-foreground">{one().title}</Text>
                    </View>
                    <View class="gap-1.5">
                      <Each of={formatsOf(one().group)} key={(format: NativeFileFormatStatus) => format.ext}>
                        {(format) => renderFormatRow(format())}
                      </Each>
                    </View>
                  </Surface>
                )}
              </Each>
            </Scroll>

            <If when={st().isDevRuntime}>
              <View class="flex-row items-start gap-2 rounded-(--radius) bg-muted/60 px-3 py-2">
                <Icon name="info" size="xs" tone="muted-foreground" class="mt-0.5 shrink-0" />
                <Text class="flex-1 text-xs leading-5 text-muted-foreground">
                  Running inside an NSH development host. Launch packaged CommaHash.exe to write OS default app registrations.
                </Text>
              </View>
            </If>

            <If when={!st().isDevRuntime && st().platform === "windows" && needsOsSettings()}>
              <View class="flex-row items-start gap-2 rounded-(--radius) bg-info-soft px-3 py-2">
                <Icon name="info" size="xs" tone="info" class="mt-0.5 shrink-0" />
                <Text class="flex-1 text-xs leading-5 text-foreground/90">
                  Unclaimed formats switch immediately. For extensions currently owned by another app, click “Set as Default” then confirm in Windows Default Apps.
                </Text>
              </View>
            </If>

            <If when={feedback()}>
              {(fb) => (
                <View
                  class={`rounded-(--radius) px-3 py-2 ${
                    fb().tone === "success"
                      ? "bg-success-soft"
                      : fb().tone === "warning"
                        ? "bg-warning-soft"
                        : "bg-info-soft"
                  }`}
                >
                  <Text class="text-xs leading-5 text-foreground">{fb().text}</Text>
                </View>
              )}
            </If>
          </View>
        )}
      </If>
    </Dialog>
  );
}
