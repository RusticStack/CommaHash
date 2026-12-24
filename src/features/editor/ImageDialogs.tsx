import { effect, Picker, signal, Text, View } from "nsh";
import { encodeMarkdownPath, fileUriToPath, getBaseNameWithoutExt } from "../../lib/files";
import { Button, Dialog, Field } from "../../ui";
import { addImageData, addImageFiles, readClipboardImage, type LooseImage } from "./noteImages";

/** Dialog to insert an image via file picker, system clipboard, or direct URL/path. */
export function InsertImageDialog(props: {
  /** The note the image goes in. */
  tabId: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onInsert: (img: { src: string; alt: string; width?: number }) => void;
}) {
  const srcDraft = signal("");
  const altDraft = signal("");
  const widthDraft = signal("");
  /** The image that was picked or pasted, while its name is in the path field. The note gets it when it is inserted. */
  const loose = signal<LooseImage | null>(null);
  const busy = signal(false);
  const error = signal<string | null>(null);

  effect(() => {
    if (props.open) {
      srcDraft.set("");
      altDraft.set("");
      widthDraft.set("");
      loose.set(null);
      error.set(null);
    }
  });

  const take = async (source: () => Promise<LooseImage | null>) => {
    busy.set(true);
    try {
      const image = await source();
      if (!image) return;
      loose.set(image);
      srcDraft.set(image.name ?? "Pasted image");
      if (!altDraft().trim()) altDraft.set(image.name ? getBaseNameWithoutExt(image.name) : "Pasted image");
      error.set(null);
    } catch (err) {
      error.set(err instanceof Error ? err.message : "Could not load the image.");
    } finally {
      busy.set(false);
    }
  };

  const pickImageFile = () =>
    take(async () => {
      const [picked] = await Picker.pickImages({ multiple: false });
      if (!picked) return null;
      const bytes = new Uint8Array(await picked.file.arrayBuffer());
      return { bytes, mime: picked.file.type || "image/png", name: picked.file.name };
    });

  const pasteFromClipboard = () => take(readClipboardImage);

  const submit = async () => {
    let src = srcDraft().trim();
    if (!src) {
      error.set("Pick a file, paste from clipboard, or enter an image path or URL.");
      return;
    }
    const picked = loose();
    if (picked) {
      busy.set(true);
      const image = await addImageData(props.tabId, picked);
      busy.set(false);
      if (!image) return;
      src = image.src;
    } else if (/^([a-z]:[\\/]|\\\\|file:)/i.test(src)) {
      // A file of this computer: the note links to it, or to its own copy.
      const [image] = await addImageFiles(props.tabId, [/^file:/i.test(src) ? fileUriToPath(src) : src]);
      if (!image) return;
      src = image.src;
    } else if (!/^[a-z][a-z0-9+.-]*:/i.test(src) && !/%[0-9a-f]{2}/i.test(src)) {
      src = encodeMarkdownPath(src.replace(/\\/g, "/"));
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
          <Button variant="primary" label="Insert image" disabled={busy()} onPress={() => void submit()} />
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
            if (v !== srcDraft()) loose.set(null);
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
  /** A Word or Excel file: it has no links to notes. */
  isOffice?: boolean;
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
      error.set(props.isOffice ? "Enter an address." : "Enter a URL or vault note link.");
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
          placeholder={props.isOffice ? "Leave blank to keep the text" : "Leave blank to link selected text"}
        />
        <If when={!props.isOffice}>
          <Text class="text-xs text-muted-foreground">
            Tip: Type [[Note Name]] directly in the document for Obsidian vault wikilinks.
          </Text>
        </If>
      </View>
    </Dialog>
  );
}
