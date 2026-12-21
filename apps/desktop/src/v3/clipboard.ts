export async function copyText(text: string): Promise<void> {
  if (!text) return;
  const area = document.createElement("textarea");
  area.value = text;
  area.setAttribute("readonly", "");
  area.style.position = "fixed";
  area.style.top = "-1000px";
  area.style.opacity = "0";
  document.body.appendChild(area);
  area.select();
  let copied = false;
  try {
    copied = typeof document.execCommand === "function" ? document.execCommand("copy") : false;
  } catch {
    copied = false;
  } finally {
    area.remove();
  }
  if (copied) return;
  const clipboard = window.navigator?.clipboard;
  if (!clipboard) throw new Error("clipboard unavailable");
  await clipboard.writeText(text);
}
