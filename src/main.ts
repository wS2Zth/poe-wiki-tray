import { invoke } from "@tauri-apps/api/core";

interface AppSettings {
  websiteUrl: string;
  windowWidth: number;
  windowHeight: number;
  alwaysOnTop: boolean;
  toggleShortcut: string;
  windowX: number | null;
  windowY: number | null;
}

interface SettingsInput {
  websiteUrl: string;
  windowWidth: number;
  windowHeight: number;
  alwaysOnTop: boolean;
  toggleShortcut: string;
}

function requiredElement<T extends Element>(selector: string): T {
  const element = document.querySelector<T>(selector);
  if (!element) {
    throw new Error(`Ayarlar ekranında gerekli eleman bulunamadı: ${selector}`);
  }
  return element;
}

const form = requiredElement<HTMLFormElement>("#settings-form");
const websiteUrl = requiredElement<HTMLInputElement>("#website-url");
const windowWidth = requiredElement<HTMLInputElement>("#window-width");
const windowHeight = requiredElement<HTMLInputElement>("#window-height");
const alwaysOnTop = requiredElement<HTMLInputElement>("#always-on-top");
const shortcut = requiredElement<HTMLInputElement>("#toggle-shortcut");
const saveButton = requiredElement<HTMLButtonElement>("#save-button");
const openButton = requiredElement<HTMLButtonElement>("#open-button");
const status = requiredElement<HTMLOutputElement>("#status");

const isMac = /Mac|iPhone|iPad/.test(navigator.platform);

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function setStatus(message: string, kind: "idle" | "success" | "error" = "idle") {
  status.textContent = message;
  status.dataset.kind = kind;
}

function fillForm(settings: AppSettings) {
  websiteUrl.value = settings.websiteUrl;
  windowWidth.value = String(settings.windowWidth);
  windowHeight.value = String(settings.windowHeight);
  alwaysOnTop.checked = settings.alwaysOnTop;
  shortcut.value = settings.toggleShortcut;
}

function formValue(): SettingsInput {
  return {
    websiteUrl: websiteUrl.value.trim(),
    windowWidth: Number(windowWidth.value),
    windowHeight: Number(windowHeight.value),
    alwaysOnTop: alwaysOnTop.checked,
    toggleShortcut: shortcut.value.trim(),
  };
}

function shortcutFromKeyboardEvent(event: KeyboardEvent): string | null {
  const modifierCodes = new Set([
    "ControlLeft",
    "ControlRight",
    "ShiftLeft",
    "ShiftRight",
    "AltLeft",
    "AltRight",
    "MetaLeft",
    "MetaRight",
  ]);

  if (modifierCodes.has(event.code)) {
    return null;
  }

  const modifiers: string[] = [];
  if ((isMac && event.metaKey) || (!isMac && event.ctrlKey)) {
    modifiers.push("CommandOrControl");
  }
  if (isMac && event.ctrlKey) {
    modifiers.push("Control");
  }
  if (!isMac && event.metaKey) {
    modifiers.push("Super");
  }
  if (event.altKey) {
    modifiers.push("Alt");
  }
  if (event.shiftKey) {
    modifiers.push("Shift");
  }

  if (modifiers.length === 0 || event.code === "Unidentified") {
    return null;
  }

  return [...modifiers, event.code].join("+");
}

shortcut.addEventListener("keydown", (event) => {
  event.preventDefault();
  event.stopPropagation();

  const value = shortcutFromKeyboardEvent(event);
  if (value) {
    shortcut.value = value;
    setStatus("Yeni kısayolu kaydetmek için Kaydet'e basın.");
  } else {
    setStatus("Bir değiştirici tuşla birlikte harf, sayı veya Space tuşuna basın.", "error");
  }
});

shortcut.addEventListener("paste", (event) => event.preventDefault());

form.addEventListener("submit", async (event) => {
  event.preventDefault();
  saveButton.disabled = true;
  setStatus("Ayarlar kaydediliyor…");

  try {
    const saved = await invoke<AppSettings>("save_settings", { settings: formValue() });
    fillForm(saved);
    setStatus("Ayarlar kaydedildi ve kısayol etkinleştirildi.", "success");
  } catch (error) {
    setStatus(errorMessage(error), "error");
  } finally {
    saveButton.disabled = false;
  }
});

openButton.addEventListener("click", async () => {
  openButton.disabled = true;
  setStatus("Web sitesi açılıyor…");
  try {
    await invoke("open_website");
    setStatus("Web sitesi penceresi açıldı.", "success");
  } catch (error) {
    setStatus(errorMessage(error), "error");
  } finally {
    openButton.disabled = false;
  }
});

async function initialize() {
  setStatus("Ayarlar yükleniyor…");
  try {
    const settings = await invoke<AppSettings>("get_settings");
    fillForm(settings);
    setStatus("Hazır.");
  } catch (error) {
    setStatus(errorMessage(error), "error");
    saveButton.disabled = true;
    openButton.disabled = true;
  }
}

void initialize();
