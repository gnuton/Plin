export async function copyTextToClipboard(text: string, doc: Document = document): Promise<boolean> {
  try {
    const view = doc.defaultView;
    const clipboard = view?.navigator?.clipboard;
    if (clipboard && typeof clipboard.writeText === 'function') {
      await clipboard.writeText(text);
      return true;
    }
  } catch {
    // Fall through to the legacy textarea path.
  }
  try {
    const textarea = doc.createElement('textarea');
    textarea.value = text;
    textarea.setAttribute('readonly', '');
    textarea.className = 'clipboard-fallback';
    doc.body.appendChild(textarea);
    textarea.focus();
    textarea.select();
    let copied = false;
    try {
      copied = typeof doc.execCommand === 'function' ? doc.execCommand('copy') : false;
    } catch {
      copied = false;
    }
    doc.body.removeChild(textarea);
    return copied;
  } catch {
    return false;
  }
}
