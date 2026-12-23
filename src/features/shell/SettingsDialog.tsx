import { Text, View, type JSX } from "nsh";
import { changeSettings, settings, TEXT_SIZES, type PageStyle, type TextWidth } from "../../settings";
import {
  autosaveEnabled,
  setAutosaveEnabled,
  setDefaultAppsDialogOpen,
  setSettingsDialogOpen,
  settingsDialogOpen,
  setThemePreference,
  themePreference,
} from "../../store";
import { Button, Dialog, SegmentedTab, SegmentedTabs, Select, Switch, type IconName } from "../../ui";

const THEMES: { value: "system" | "light" | "dark"; label: string; icon: IconName }[] = [
  { value: "system", label: "System", icon: "monitor" },
  { value: "light", label: "Light", icon: "sun" },
  { value: "dark", label: "Dark", icon: "moon" },
];
const PAGES: { value: PageStyle; label: string }[] = [
  { value: "white", label: "White" },
  { value: "app", label: "Match app" },
];
const WIDTHS: { value: TextWidth; label: string }[] = [
  { value: "narrow", label: "Narrow" },
  { value: "normal", label: "Normal" },
  { value: "wide", label: "Wide" },
  { value: "full", label: "Full window" },
];

function SettingGroup(props: { title: string; children: JSX.Element }) {
  return (
    <View class="gap-3">
      <Text role="header" class="text-xs font-semibold text-muted-foreground">
        {props.title}
      </Text>
      {props.children}
    </View>
  );
}

function SettingRow(props: { label: string; hint?: string; children: JSX.Element }) {
  return (
    <View class="min-h-8 flex-row items-center justify-between gap-4">
      <View class="min-w-0 flex-1 gap-0.5">
        <Text class="text-sm text-popover-foreground">{props.label}</Text>
        <If when={props.hint}>{(hint) => <Text class="text-xs text-muted-foreground">{hint()}</Text>}</If>
      </View>
      {props.children}
    </View>
  );
}

/** What the user can set, each change taking effect at once. */
export function SettingsDialog() {
  return (
    <Dialog
      open={settingsDialogOpen()}
      onOpenChange={setSettingsDialogOpen}
      title="Settings"
      width="md"
      testID="settings-dialog"
      footer={<Button variant="primary" label="Done" onPress={() => setSettingsDialogOpen(false)} />}
    >
      <View class="gap-6">
        <SettingGroup title="Appearance">
          <SettingRow label="App">
            <SegmentedTabs accessibilityLabel="App appearance">
              <Each of={THEMES} key={(theme) => theme.value}>
                {(theme) => (
                  <SegmentedTab
                    label={theme().label}
                    icon={theme().icon}
                    selected={themePreference() === theme().value}
                    onPress={() => setThemePreference(theme().value)}
                  />
                )}
              </Each>
            </SegmentedTabs>
          </SettingRow>
          <SettingRow label="Page" hint="White is how a document prints.">
            <SegmentedTabs accessibilityLabel="Page color">
              <Each of={PAGES} key={(page) => page.value}>
                {(page) => (
                  <SegmentedTab
                    label={page().label}
                    selected={settings().pageStyle === page().value}
                    testID={`page-${page().value}`}
                    onPress={() => changeSettings({ pageStyle: page().value })}
                  />
                )}
              </Each>
            </SegmentedTabs>
          </SettingRow>
        </SettingGroup>

        <SettingGroup title="Notes">
          <SettingRow label="Text size">
            <Select
              items={TEXT_SIZES.map((size) => ({ value: String(size), label: `${size} pt` }))}
              value={String(settings().textSize)}
              onChange={(value) => value && changeSettings({ textSize: Number(value) })}
              accessibilityLabel="Text size"
              class="w-36"
            />
          </SettingRow>
          <SettingRow label="Line width">
            <Select
              items={WIDTHS}
              value={settings().textWidth}
              onChange={(value) => value && changeSettings({ textWidth: value as TextWidth })}
              accessibilityLabel="Line width"
              class="w-36"
            />
          </SettingRow>
        </SettingGroup>

        <SettingGroup title="Files">
          <SettingRow label="Save changes automatically">
            <Switch
              checked={autosaveEnabled()}
              onChange={setAutosaveEnabled}
              accessibilityLabel="Save changes automatically"
            />
          </SettingRow>
          <SettingRow label="Reopen the last documents at startup">
            <Switch
              checked={settings().reopenTabs}
              onChange={(reopenTabs) => changeSettings({ reopenTabs })}
              accessibilityLabel="Reopen the last documents at startup"
            />
          </SettingRow>
          <SettingRow label="Files that open in CommaHash">
            <Button
              variant="secondary"
              size="sm"
              label="Choose…"
              accessibilityLabel="Choose files that open in CommaHash"
              onPress={() => {
                setSettingsDialogOpen(false);
                setDefaultAppsDialogOpen(true);
              }}
            />
          </SettingRow>
        </SettingGroup>
      </View>
    </Dialog>
  );
}
