import { computed, signal, Text, View } from "nsh";
import { parseYamlProperties, type FrontmatterProperty, type PropertyChange } from "../../lib/obsidian";
import { noteMaxWidth } from "../../settings";
import { tabRawFrontmatterYaml } from "../../store";
import { animateLayoutChange, Badge, Button, Icon, IconButton, Input, showToast, Surface } from "../../ui";
import { motionClass } from "../../ui/motion";

/** What was typed as a property's value: a number or a truth value if it reads as one, else a text. */
function typedValue(text: string): string | number | boolean {
  if (text === "true" || text === "false") return text === "true";
  return text !== "" && String(Number(text)) === text ? Number(text) : text;
}

/**
 * Soft, collapsible Obsidian Properties (YAML Frontmatter) card above the live editor.
 * Memoizes raw YAML header slice so typing in the document body never re-parses properties.
 */
export function FrontmatterBar(props: {
  tabId: string;
  /** Whether a property is being added. It opens the card, also in a note without properties. */
  adding: boolean;
  onAddingChange: (adding: boolean) => void;
  /** Changes a property. False if the note writes it in a way that this cannot change. */
  onEditProperty: (key: string, change: PropertyChange) => boolean;
}) {
  const expanded = signal(false);
  const newKey = signal("");
  const newVal = signal("");
  const isOpen = () => expanded() || props.adding;

  const rawYaml = computed(() => tabRawFrontmatterYaml(props.tabId));
  const properties = computed<FrontmatterProperty[]>(() => {
    const y = rawYaml();
    return y ? parseYamlProperties(y) : [];
  });

  const addProperty = () => {
    const k = newKey().trim();
    const v = newVal().trim();
    if (!k) return;
    const existing = properties().find((p) => p.key === k)?.value;
    const isList = k === "tags" || k === "aliases" || Array.isArray(existing);
    const items = v.split(",").map((s) => s.trim());
    // More items join those the note has.
    if (!props.onEditProperty(k, isList ? { add: items.filter(Boolean) } : typedValue(v))) {
      showToast(`“${k}” was not changed`, {
        description: "The note writes it over several lines. Change it in Source.",
        tone: "warning",
      });
      return;
    }
    newKey.set("");
    newVal.set("");
    props.onAddingChange(false);
  };

  return (
    <If when={properties().length > 0 || props.adding}>
      <View class="mx-auto w-full px-8 mb-3" style={{ maxWidth: noteMaxWidth() }}>
        <Surface variant="page" class="overflow-hidden">
          <View class="flex-row items-center justify-between px-3 py-2">
            <Button
              variant="page"
              size="xs"
              accessibilityLabel={isOpen() ? "Collapse properties" : "Expand properties"}
              onPress={() => {
                animateLayoutChange();
                expanded.set(!isOpen());
                props.onAddingChange(false);
              }}
              class="gap-1.5"
            >
              <Icon
                name="chevronRight"
                size="xs"
                tone="page-muted-foreground"
                class={`${motionClass.chevron} ${isOpen() ? "rotate-90" : ""}`}
              />
              <Icon name="tags" size="xs" tone="page-muted-foreground" />
              <Text class="text-xs font-medium text-page-muted-foreground">
                Properties ({properties().length})
              </Text>
            </Button>

            <If when={!isOpen()}>
              <View class="flex-row flex-1 flex-wrap items-center justify-end gap-1.5 pl-3">
                <Each of={properties().slice(0, 3)} key={(p) => p.key}>
                  {(prop) => (
                    <Badge
                      onPage
                      label={
                        Array.isArray(prop().value)
                          ? `${prop().key}: ${(prop().value as string[]).slice(0, 2).join(", ")}`
                          : `${prop().key}: ${String(prop().value)}`
                      }
                      tone="neutral"
                    />
                  )}
                </Each>
              </View>
            </If>

            <If when={isOpen()}>
              <Button
                variant="page"
                size="xs"
                icon="plus"
                label="Add property"
                onPress={() => {
                  expanded.set(true);
                  props.onAddingChange(!props.adding);
                }}
              />
            </If>
          </View>

          <If when={isOpen()}>
            <View class="px-4 pb-3.5 pt-1 gap-2">
              <Each of={properties()} key={(p) => p.key}>
                {(prop) => (
                  <View class="flex-row items-center gap-3">
                    <Text class="w-24 truncate font-mono text-xs text-page-muted-foreground">
                      {prop().key}
                    </Text>
                    <View class="flex-row flex-1 flex-wrap items-center gap-1.5">
                      <If
                        when={Array.isArray(prop().value)}
                        else={
                          <Text class="text-xs text-page-foreground">
                            {String(prop().value)}
                          </Text>
                        }
                      >
                        <Each of={prop().value as string[]} key={(v) => v}>
                          {(item) => (
                            <Badge
                      onPage
                              label={prop().key === "tags" ? `#${item()}` : item()}
                              tone={prop().key === "tags" ? "primary" : "neutral"}
                            />
                          )}
                        </Each>
                      </If>
                    </View>
                    <IconButton
                      variant="page"
                      icon="x"
                      size="xs"
                      accessibilityLabel={`Remove property ${prop().key}`}
                      onPress={() => props.onEditProperty(prop().key, null)}
                    />
                  </View>
                )}
              </Each>

              <If when={props.adding}>
                <View class="flex-row items-center gap-2 pt-2">
                  <Input
                    variant="page"
                    value={newKey()}
                    onChange={newKey.set}
                    placeholder="key (e.g. tags)"
                    accessibilityLabel="Property key"
                    size="xs"
                    autoFocus
                    mono
                    class="w-32"
                  />
                  <Input
                    variant="page"
                    value={newVal()}
                    onChange={newVal.set}
                    onSubmit={addProperty}
                    placeholder="value (comma-separated for lists)"
                    accessibilityLabel="Property value"
                    size="xs"
                    class="flex-1"
                  />
                  <Button variant="primary" size="xs" label="Add" onPress={addProperty} />
                </View>
              </If>
            </View>
          </If>
        </Surface>
      </View>
    </If>
  );
}
