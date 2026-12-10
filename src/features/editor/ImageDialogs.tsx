import { Clipboard, effect, Picker, signal, Text, View } from "nsh";
import { saveImageAsset } from "../../lib/vaultFs";
import { activeTab, refreshVault, vaultRoot } from "../../store";
import { Button, Dialog, Field, showToast } from "../../ui";

/** Dialog to insert an image via file picker, system clipboard, or direct URL/path. */
export function InsertImageDialog(props: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onInsert: (img: { src: string; alt: string; width?: number }) => void;
}) {
  const srcDraft = signal("");
  const altDraft = signal("");
  const widthDraft = signal("");
  const busy = signal(false);
  const error = signal<string | null>(null);

  effect(() => {
    if (props.open) {
      srcDraft.set("");
      altDraft.set("");
      widthDraft.set("");
      error.set(null);
    }
  });

  const pickImageFile = async () => {
    busy.set(true);
    try {
      const picked = await Picker.pickImages({ multiple: false });
      if (picked.length === 0) return;
      const img = picked[0];
      const buf = new Uint8Array(await img.file.arrayBuffer());
      const tab = activeTab();
      const saved = await saveImageAsset(
        vaultRoot(),
        tab?.path ?? null,
        buf,
        img.file.type || "image/png",
        img.file.name,
      );
      await refreshVault();
      srcDraft.set(saved.markdownSrc);
      if (!altDraft().trim()) {
        altDraft.set(img.file.name.replace(/\.[^.]+$/, ""));
      }
      error.set(null);
    } catch (err) {
      error.set(err instanceof Error ? err.message : "Could not load image from disk.");
    } finally {
      busy.set(false);
    }
  };

  const pasteFromClipboard = async () => {
    busy.set(true);
    try {
      const clipImg = await Clipboard.readImage();
      if (!clipImg) {
        showToast("No image on clipboard", {
          description: "Copy an image or screenshot first, then try pasting again.",
          tone: "warning",
        });
        return;
      }
      const resp = await fetch(clipImg.url);
      const buf = new Uint8Array(await resp.arrayBuffer());
      const tab = activeTab();
      const saved = await saveImageAsset(
        vaultRoot(),
        tab?.path ?? null,
        buf,
        "image/png",
        "clipboard-image",
      );
      await refreshVault();
      srcDraft.set(saved.markdownSrc);
      if (!altDraft().trim()) altDraft.set("Pasted image");
      error.set(null);
    } catch (err) {
      error.set(err instanceof Error ? err.message : "Could not read clipboard image.");
    } finally {
      busy.set(false);
    }
  };

  const submit = () => {
    const src = srcDraft().trim();
    if (!src) {
      error.set("Pick a file, paste from clipboard, or enter an image path or URL.");
      return;
    }
    const w = Number(widthDraft().trim());
    props.onInsert({
      src,
      alt: altDraft().trim() || "Image",
      width: Number.isFinite(w) && w > 0 ? w : undefined,
    });
    props.onOpenChange(false);
  };

  return (
    <Dialog
      open={props.open}
      onOpenChange={props.onOpenChange}
      title="Insert image"
      description="Pick a local image, paste from the clipboard, or reference an image path."
      width="md"
      footer={
        <>
          <Button variant="secondary" label="Cancel" onPress={() => props.onOpenChange(false)} />
          <Button variant="primary" label="Insert image" onPress={submit} />
        </>
      }
    >
      <View class="gap-3">
        <View class="flex-row items-center gap-2">
          <Button
            variant="outline"
            size="sm"
            icon="image"
            label="Choose image…"
            disabled={busy()}
            onPress={() => void pickImageFile()}
          />
          <Button
            variant="outline"
            size="sm"
            icon="copy"
            label="Paste from clipboard"
            disabled={busy()}
            onPress={() => void pasteFromClipboard()}
          />
        </View>
        <Field
          label="Image path or URL"
          value={srcDraft()}
          onChange={(v) => {
            srcDraft.set(v);
            error.set(null);
          }}
          placeholder="assets/diagram.png or https://…"
          error={error()}
          mono
        />
        <View class="flex-row gap-3">
          <Field
            label="Alt text"
            value={altDraft()}
            onChange={altDraft.set}
            placeholder="Describe the image"
            class="flex-1"
          />
          <Field
            label="Width (pt, optional)"
            value={widthDraft()}
            onChange={widthDraft.set}
            placeholder="480"
            mono
            class="w-36"
          />
        </View>
      </View>
    </Dialog>
  );
}

/** Dialog to insert or update a hyperlink in the active document. */
export function InsertLinkDialog(props: {
  open: boolean;
  initialHref?: string;
  onOpenChange: (open: boolean) => void;
  onInsert: (link: { href: string; label?: string }) => void;
}) {
  const hrefDraft = signal("");
  const labelDraft = signal("");
  const error = signal<string | null>(null);

  effect(() => {
    if (props.open) {
      hrefDraft.set(props.initialHref ?? "");
      labelDraft.set("");
      error.set(null);
    }
  });

  const submit = () => {
    const href = hrefDraft().trim();
    if (!href) {
      error.set("Enter a URL or vault note link.");
      return;
    }
    props.onInsert({ href, label: labelDraft().trim() || undefined });
    props.onOpenChange(false);
  };

  return (
    <Dialog
      open={props.open}
      onOpenChange={props.onOpenChange}
      title="Insert link"
      width="sm"
      footer={
        <>
          <Button variant="secondary" label="Cancel" onPress={() => props.onOpenChange(false)} />
          <Button variant="primary" label="Apply link" onPress={submit} />
        </>
      }
    >
      <View class="gap-3">
        <Field
          label="URL"
          value={hrefDraft()}
          onChange={(v) => {
            hrefDraft.set(v);
            error.set(null);
          }}
          onSubmit={submit}
          placeholder="https://example.com"
          error={error()}
          mono
        />
        <Field
          label="Display label (optional)"
          value={labelDraft()}
          onChange={labelDraft.set}
          onSubmit={submit}
          placeholder="Leave blank to link selected text"
        />
        <Text class="text-xs text-muted-foreground">
          Tip: Type [[Note Name]] directly in the document for Obsidian vault wikilinks.
        </Text>
      </View>
    </Dialog>
  );
}
