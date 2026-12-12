/** Saving a file from a home's computer on this device. */

/** `data`, base64, as bytes. */
export function decodeBase64(data: string): Uint8Array<ArrayBuffer> {
  return Uint8Array.from(atob(data), (c) => c.charCodeAt(0));
}

/**
 * Saves `content` as a file named `name`, from memory: nothing is sent
 * anywhere. Text saves as UTF-8, which is as a home sent it.
 */
export function download(name: string, content: BlobPart): void {
  const blob = new Blob([content], { type: "application/octet-stream" });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  link.click();
  // Once the browser has taken the download.
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}
