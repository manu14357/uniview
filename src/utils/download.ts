/** Save a blob as a file through a temporary link. */
export function downloadBlob(blob: Blob, fileName: string): void {
  const url = URL.createObjectURL(blob);
  const link = document.createElement('a');
  link.href = url;
  link.download = fileName;
  link.rel = 'noopener';
  link.style.display = 'none';
  document.body.appendChild(link);
  link.click();
  link.remove();
  // Revoke later: some browsers start the download asynchronously.
  setTimeout(() => URL.revokeObjectURL(url), 30_000);
}

/** Replace the extension of a file name. */
export function withExtension(fileName: string, extension: string): string {
  const base = fileName.replace(/\.[^./\\]+$/, '') || 'export';
  return `${base}.${extension}`;
}
