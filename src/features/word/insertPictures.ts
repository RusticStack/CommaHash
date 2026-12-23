import { WordDocument, type NativeWordPage, type NativeWordPicture } from "commahash-native";
import { command, type RichEditorPastedFiles, type RichEditorSession } from "nsh/base";
import { getBaseNameWithoutExt } from "../../lib/files";
import { showToast } from "../../ui";
import { SCREEN_PER_PRINT } from "./wordLook";

/** Puts pictures into a Word document, no wider than its text. */
export async function insertPictures(
  session: RichEditorSession,
  page: NativeWordPage,
  pictures: { name: string; read: () => Promise<NativeWordPicture> }[],
  isClosed: () => boolean,
): Promise<void> {
  const widest = (page.widthPt - page.marginLeft - page.marginRight) * SCREEN_PER_PRINT;
  for (const { name, read } of pictures) {
    try {
      const { src, width, height } = await read();
      const scale = Math.min(1, widest / width);
      const attrs = { src, alt: getBaseNameWithoutExt(name), width: Math.round(width * scale), height: Math.round(height * scale) };
      if (isClosed()) return;
      session.run(command("setImage", attrs));
    } catch (error) {
      showToast(`Could not insert ${name}`, {
        description: error instanceof Error ? error.message : String(error),
        tone: "danger",
      });
    }
  }
}

export const pictureOfFile = (filePath: string) => ({
  name: filePath.split(/[\\/]/).pop() ?? filePath,
  read: () => WordDocument.pictureFromFileAsync(filePath),
});

export const pictureOfBytes = (name: string, bytes: Uint8Array) => ({
  name,
  read: () => WordDocument.pictureAsync(bytes),
});

/** The pictures among pasted files. */
export function pastedPictures({ files, tooLarge }: RichEditorPastedFiles) {
  for (const file of tooLarge) showToast("The pasted file is too large", { description: file.name, tone: "warning" });
  return files.filter((file) => file.mime.startsWith("image/")).map((file) => pictureOfBytes(file.name || "Picture", file.data));
}
