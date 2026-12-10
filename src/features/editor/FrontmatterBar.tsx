import { computed, signal, Text, View } from "nsh";
import {
  combineFrontmatter,
  extractFrontmatter,
  extractRawFrontmatterYaml,
  parseYamlProperties,
  serializeFrontmatter,
  type FrontmatterProperty,
} from "../../lib/obsidian";
import { tabContent } from "../../store";
import { animateLayoutChange, Badge, Button, Icon, IconButton, Input, Surface } from "../../ui";
import { motionClass } from "../../ui/motion";

/**
 * Soft, collapsible Obsidian Properties (YAML Frontmatter) card above the live editor.
 * Memoizes raw YAML header slice so typing in the document body never re-parses properties.
 */
export function FrontmatterBar(props: {
  tabId: string;
  onUpdateSource: (nextSource: string) => void;
}) {
  const expanded = signal(false);
  const adding = signal(false);
  const newKey = signal("");
  const newVal = signal("");

  const rawYaml = computed(() => extractRawFrontmatterYaml(tabContent(props.tabId)));
  const properties = computed<FrontmatterProperty[]>(() => {
    const y = rawYaml();
    return y ? parseYamlProperties(y) : [];
  });

  const commitProperties = (nextProps: FrontmatterProperty[]) => {
    const yaml = serializeFrontmatter(nextProps);
    const { body } = extractFrontmatter(tabContent(props.tabId));
    const updated = combineFrontmatter(yaml || null, body);
    props.onUpdateSource(updated);
  };

  const addProperty = () => {
    const k = newKey().trim().replace(/[^A-Za-z0-9_.-]/g, "-");
    const v = newVal().trim();
    if (!k) return;
    const value =
      k === "tags" || k === "aliases"
        ? v
            .split(",")
            .map((s) => s.trim())
            .filter(Boolean)
        : v;
    const existing = properties().filter((p) => p.key !== k);
    commitProperties([...existing, { key: k, value }]);
    newKey.set("");
    newVal.set("");
    adding.set(false);
  };

  const removeProperty = (key: string) => {
    commitProperties(properties().filter((p) => p.key !== key));
  };

  return (
    <If when={properties().length > 0 || adding()}>
      <View class="mx-auto w-full max-w-[700px] px-8 mb-3">
        <Surface variant="soft" class="overflow-hidden">
          <View class="flex-row items-center justify-between px-3 py-2">
            <Button
              variant="ghost"
              size="xs"
              accessibilityLabel={expanded() ? "Collapse properties" : "Expand properties"}
              onPress={() => {
                animateLayoutChange();
                expanded.update((v) => !v);
              }}
              class="gap-1.5"
            >
              <Icon
                name="chevronRight"
                size="xs"
                tone="muted-foreground"
                class={`${motionClass.chevron} ${expanded() ? "rotate-90" : ""}`}
              />
              <Icon name="tags" size="xs" tone="muted-foreground" />
              <Text class="text-xs font-medium text-muted-foreground">
                Properties ({properties().length})
              </Text>
            </Button>

            <If when={!expanded()}>
              <View class="flex-row flex-1 flex-wrap items-center justify-end gap-1.5 pl-3">
                <Each of={properties().slice(0, 3)} key={(p) => p.key}>
                  {(prop) => (
                    <Badge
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

            <If when={expanded()}>
              <Button
                variant="ghost"
                size="xs"
                icon="plus"
                label="Add property"
                onPress={() => adding.update((v) => !v)}
              />
            </If>
          </View>

          <If when={expanded()}>
            <View class="px-4 pb-3.5 pt-1 gap-2">
              <Each of={properties()} key={(p) => p.key}>
                {(prop) => (
                  <View class="flex-row items-center gap-3">
                    <Text class="w-24 truncate font-mono text-xs text-muted-foreground">
                      {prop().key}
                    </Text>
                    <View class="flex-row flex-1 flex-wrap items-center gap-1.5">
                      <If
                        when={Array.isArray(prop().value)}
                        else={
                          <Text class="text-xs text-foreground">
                            {String(prop().value)}
                          </Text>
                        }
                      >
                        <Each of={prop().value as string[]} key={(v) => v}>
                          {(item) => (
                            <Badge
                              label={prop().key === "tags" ? `#${item()}` : item()}
                              tone={prop().key === "tags" ? "primary" : "neutral"}
                            />
                          )}
                        </Each>
                      </If>
                    </View>
                    <IconButton
                      icon="x"
                      size="xs"
                      accessibilityLabel={`Remove property ${prop().key}`}
                      onPress={() => removeProperty(prop().key)}
                    />
                  </View>
                )}
              </Each>

              <If when={adding()}>
                <View class="flex-row items-center gap-2 pt-2">
                  <Input
                    variant="soft"
                    value={newKey()}
                    onChange={newKey.set}
                    placeholder="key (e.g. tags)"
                    accessibilityLabel="Property key"
                    size="xs"
                    mono
                    class="w-32"
                  />
                  <Input
                    variant="soft"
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
