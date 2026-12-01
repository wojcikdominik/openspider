// Ansicht „KI-Protokoll“ und Cache-Oberfläche (M4-U02; 08 AI-014, AI-015). Bewusst ohne `area` (Plan M4 3.3): Der Bereich
// ist kein Teil des Gerüsts (`AI_AREA_IDS` bleibt unverändert, Entscheidung des Orchestrators 01.12.2026, F5); die Ansicht
// hängt über `AiLogHost` im Hauptfenster.
export { AiLogHost, AI_LOG_ACTION, AI_LOG_MENU, AI_LOG_MENU_OWNER, openAiLog, useAiLog } from "./AiLogHost";
export { LogBody, logErrorText, nativeLogDesktop, type LogDesktop } from "./LogView";
export { logApi, NO_FILTER, REQUEST_LOG_EXPORT, type LogFilter, type LogView } from "./api";
