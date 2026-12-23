// What a copy takes when the page leaves it alone: the words selected in the
// field that has the focus, or in the frame. An open shadow tree has a focus
// and a selection of its own.
() => {
  let root = document;
  while (root.activeElement?.shadowRoot?.activeElement) root = root.activeElement.shadowRoot;
  const field = root.activeElement;
  if (field instanceof HTMLInputElement && field.type === "password") return "";
  if (field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement) {
    try {
      const { selectionStart: from, selectionEnd: to, value } = field;
      if (from !== null && to !== null && to > from) return value.slice(from, to);
    } catch {}
  }
  return String((root.getSelection?.() ?? getSelection()) ?? "");
}
