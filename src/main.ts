import { getCurrentWindow } from "@tauri-apps/api/window";

// Uma única página serve as quatro janelas; cada uma carrega só o seu módulo.
const label = getCurrentWindow().label;
document.body.dataset.view = label;

if (label === "pet") import("./pet");
else if (label === "bubble") import("./bubble");
else if (label === "truck") import("./truck");
else import("./details");
