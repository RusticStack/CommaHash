import { Clipboard } from "nsh";
import { getBaseNameWithoutExt } from "../../lib/files";
import { linkImageFile, saveImageAsset, type NoteImage } from "../../lib/vaultFs";
import { refreshVault, tabPath, vaultRoot } from "../../store";
import { showToast } from "../../ui";

export interface InsertableImage {
  /** Its path as the note writes it. */
  src: string;
  alt: string;
}

/** An image that is not one of the note's files yet. */
export interface LooseImage {
  bytes: Uint8Array;
  mime: string;
  name?: string;
}

async function addImage(alt: string, add: () => Promise<NoteImage>): Promise<InsertableImage | null> {
  try {
    const { markdownSrc } = await add();
    await refreshVault();
    showToast("Added image to the note", { description: markdownSrc, tone: "success", timeout: 2200 });
    return { src: markdownSrc, alt };
  } catch (err) {
    showToast("Could not add the image", {
      description: err instanceof Error ? err.message : String(err),
      tone: "danger",
    });
    return null;
  }
}

/** Makes image files from the disk (dropped, or copied in the file manager) images of the tab's note. */
export async function addImageFiles(tabId: string, imagePaths: string[]): Promise<InsertableImage[]> {
  const added: InsertableImage[] = [];
  for (const imagePath of imagePaths) {
    const image = await addImage(getBaseNameWithoutExt(imagePath), () =>
      linkImageFile(vaultRoot(tabPath(tabId)), tabPath(tabId), imagePath),
    );
    if (image) added.push(image);
  }
  return added;
}

/** Saves image data as an image of the tab's note. */
export async function addImageData(tabId: string, { bytes, mime, name }: LooseImage): Promise<InsertableImage | null> {
  return addImage(name ? getBaseNameWithoutExt(name) : "Pasted image", () =>
    saveImageAsset(vaultRoot(tabPath(tabId)), tabPath(tabId), bytes, mime, name),
  );
}

/** The image on the clipboard. Without one, it tells the user so. */
export async function readClipboardImage(): Promise<LooseImage | null> {
  try {
    const clip = await Clipboard.readImage();
    if (!clip) {
      showToast("No image on the clipboard", {
        description: "Copy an image or take a screenshot first.",
        tone: "warning",
        timeout: 2600,
      });
      return null;
    }
    return { bytes: new Uint8Array(await (await fetch(clip.url)).arrayBuffer()), mime: "image/png" };
  } catch (err) {
    showToast("Could not read the clipboard", {
      description: err instanceof Error ? err.message : String(err),
      tone: "danger",
    });
    return null;
  }
}

/** Saves the image on the clipboard as an image of the tab's note. */
export async function addClipboardImage(tabId: string): Promise<InsertableImage | null> {
  const image = await readClipboardImage();
  return image && addImageData(tabId, image);
}
