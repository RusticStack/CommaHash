import { Scroll, signal, Text, View } from "nsh";
import { Button, IconButton, StatusDot } from "./Button";
import { ColorPicker } from "./ColorPicker";
import {
  Badge,
  Checkbox,
  EmptyState,
  SegmentedTab,
  SegmentedTabs,
  Select,
  Separator,
  SheetTab,
  Skeleton,
  Spinner,
  Surface,
  Switch,
  Toggle,
  ToggleGroup,
  UnderlineTabs,
} from "./Controls";
import { CellField, Field, FormulaField, Input } from "./Input";
import { Menu, MenuItem, MenuSeparator, showToast } from "./Overlays";
import { ScrollTrack } from "./ScrollTrack";

/**
 * Built-in UI Component Gallery showing every `src/ui/` control in every variant,
 * size, and state for design review in light and dark mode (per NSH Design Guides).
 */
export function UiGallery(props: { onClose: () => void }) {
  const sampleText = signal("Quarterly Metrics.csv");
  const checked = signal(true);
  const switched = signal(true);
  const selectedMargin = signal<string | null>("standard");
  const mode = signal<"live" | "reading" | "a4">("live");
  const boldOn = signal(true);
  const italicOn = signal(false);
  const textColor = signal<string | null>("#c00000");
  const formula = signal("=SUM(B2:B12)");
  const sheet = signal("Budget");
  const scrolled = signal(120);

  return (
    <View class="flex-1 bg-background">
      <View class="flex-row items-center justify-between border-b border-border px-6 py-3 bg-card">
        <View class="gap-0.5">
          <Text role="header" class="text-sm font-semibold text-foreground">
            CommaHash UI Component Gallery
          </Text>
          <Text class="text-xs text-muted-foreground">
            All shared controls, variants, sizes, and semantic tokens in one place.
          </Text>
        </View>
        <Button variant="outline" size="sm" label="Close gallery" icon="x" onPress={props.onClose} />
      </View>

      <Scroll class="flex-1" contentClass="mx-auto w-full max-w-4xl p-6 gap-6">
        <Surface class="p-4 gap-3">
          <Text role="header" class="text-xs font-semibold text-muted-foreground">
            Buttons & Icon Buttons
          </Text>
          <View class="flex-row flex-wrap items-center gap-2">
            <Button variant="primary" label="Export PDF" icon="download" onPress={() => showToast("Primary action")} />
            <Button variant="default" label="Open folder" icon="folderOpen" onPress={() => {}} />
            <Button variant="secondary" label="Secondary" onPress={() => {}} />
            <Button variant="outline" label="Outline" onPress={() => {}} />
            <Button variant="ghost" label="Ghost" onPress={() => {}} />
            <Button variant="danger" label="Delete" icon="trash" onPress={() => {}} />
            <Button variant="primary" label="Disabled" disabled onPress={() => {}} />
          </View>
          <View class="flex-row items-center gap-2">
            <Button size="xs" label="XS 24pt" onPress={() => {}} />
            <Button size="sm" label="SM 28pt" onPress={() => {}} />
            <Button size="md" label="MD 32pt" onPress={() => {}} />
            <Button size="lg" label="LG 36pt" onPress={() => {}} />
            <Separator orientation="vertical" class="mx-1 h-5" />
            <IconButton icon="bold" accessibilityLabel="Bold" size="sm" selected onPress={() => {}} />
            <IconButton icon="italic" accessibilityLabel="Italic" size="sm" onPress={() => {}} />
            <IconButton icon="image" accessibilityLabel="Insert image" size="sm" onPress={() => {}} />
          </View>
        </Surface>

        <Surface class="p-4 gap-3">
          <Text role="header" class="text-xs font-semibold text-muted-foreground">
            Selection, Tabs, Toggles & Inputs
          </Text>
          <View class="flex-row flex-wrap items-center gap-4">
            <SegmentedTabs accessibilityLabel="Preview modes">
              <SegmentedTab label="Live" icon="edit" selected={mode() === "live"} onPress={() => mode.set("live")} />
              <SegmentedTab label="Reading" icon="eye" selected={mode() === "reading"} onPress={() => mode.set("reading")} />
              <SegmentedTab label="A4 Pages" icon="printer" selected={mode() === "a4"} onPress={() => mode.set("a4")} />
            </SegmentedTabs>
            <ToggleGroup>
              <Toggle pressed={boldOn()} onChange={boldOn.set} icon="bold" accessibilityLabel="Bold" />
              <Toggle pressed={italicOn()} onChange={italicOn.set} icon="italic" accessibilityLabel="Italic" />
            </ToggleGroup>
            <Select
              accessibilityLabel="Page margins"
              value={selectedMargin()}
              onChange={selectedMargin.set}
              items={[
                { value: "narrow", label: "Narrow (15 mm)" },
                { value: "standard", label: "Standard (25 mm)" },
                { value: "wide", label: "Wide (32 mm)" },
              ]}
              class="w-44"
            />
            <Menu
              trigger={<Button variant="outline" size="sm" label="Sample menu" trailingIcon="chevronDown" />}
            >
              <MenuItem label="Export as PDF…" icon="printer" shortcut="Ctrl+Shift+E" onSelect={() => {}} />
              <MenuItem label="Export as DOCX…" icon="fileOutput" onSelect={() => {}} />
              <MenuSeparator />
              <MenuItem label="Delete file…" icon="trash" destructive onSelect={() => {}} />
            </Menu>
          </View>
          <View class="flex-row flex-wrap items-center gap-6">
            <Checkbox checked={checked()} onChange={checked.set} label="Include frontmatter" />
            <Switch checked={switched()} onChange={switched.set} label="Autosave changes" />
          </View>
          <View class="flex-row gap-4">
            <Field
              label="Document name"
              value={sampleText()}
              onChange={sampleText.set}
              help="Supports .md, .mdx, and .csv extensions."
              class="flex-1"
            />
            <Field
              label="Invalid path example"
              value=""
              onChange={() => {}}
              error="Enter a file name before saving."
              class="flex-1"
            />
          </View>
          <Input
            value=""
            onChange={() => {}}
            leadingIcon="search"
            placeholder="Filter vault files…"
            accessibilityLabel="Filter vault files"
            size="sm"
            class="w-64"
          />
        </Surface>

        <Surface class="p-4 gap-3">
          <Text role="header" class="text-xs font-semibold text-muted-foreground">
            Spreadsheet & Document Controls
          </Text>
          <View class="flex-row items-center gap-3">
            <ColorPicker
              icon="textColor"
              accessibilityLabel="Text color"
              value={textColor()}
              swatches={[
                { value: "#c00000", label: "Dark red" },
                { value: "#0070c0", label: "Blue" },
              ]}
              clearLabel="Automatic"
              onPick={textColor.set}
            />
            <FormulaField
              value={formula()}
              onChange={formula.set}
              onSelectionChange={() => {}}
              onFocus={() => {}}
              onBlur={() => {}}
              accessibilityLabel="Formula sample"
              ref={() => {}}
            />
          </View>
          <View class="h-20 gap-2 rounded-(--radius) bg-page p-3">
            <View class="h-7 w-40">
              <CellField
                value={formula()}
                onChange={formula.set}
                onSelectionChange={() => {}}
                onHeightChange={() => {}}
                onFocus={() => {}}
                onBlur={() => {}}
                shown
                accessibilityLabel="Cell sample"
                look={{ fontSize: 13 }}
                ref={() => {}}
              />
            </View>
            <ScrollTrack axis="horizontal" offset={scrolled()} viewport={300} content={900} onScroll={scrolled.set} class="w-64" />
          </View>
          <UnderlineTabs accessibilityLabel="Sample sheets">
            <SheetTab label="Budget" selected={sheet() === "Budget"} color="#00b050" onPress={() => sheet.set("Budget")} onMenu={() => {}} />
            <SheetTab label="Plans" selected={sheet() === "Plans"} onPress={() => sheet.set("Plans")} onMenu={() => {}} />
          </UnderlineTabs>
        </Surface>

        <Surface class="p-4 gap-3">
          <Text role="header" class="text-xs font-semibold text-muted-foreground">
            Badges, Status & Empty States
          </Text>
          <View class="flex-row flex-wrap items-center gap-2">
            <Badge label="Markdown" tone="neutral" />
            <Badge label="CSV" tone="primary" />
            <Badge label="Info" tone="info" />
            <Badge label="Tip" tone="tip" />
            <Badge label="Saved" tone="success" />
            <Badge label="Warning" tone="warning" />
            <Badge label="Error" tone="danger" />
            <Badge label="Example" tone="example" />
            <StatusDot tone="dirty" />
            <Spinner label="Exporting PDF…" />
          </View>
          <View class="flex-row gap-3">
            <Skeleton class="w-32" />
            <Skeleton class="w-48" />
          </View>
          <EmptyState
            icon="bookOpen"
            title="No document open"
            description="Open a Markdown note or CSV sheet from the sidebar, or press Ctrl+N to start writing."
          />
        </Surface>
      </Scroll>
    </View>
  );
}
