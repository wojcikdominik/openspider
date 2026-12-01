// Offene Dialoge der Laufsteuerung (M4-D02b): „Budget erhöhen und fortsetzen“ und „Refusals mit anderem Modell erneut
// versuchen“ (aus der Leiste bzw. dem Kontextmenü des Tabs „AI Decisions“).
import { create } from "zustand";

export const useRunDialogs = create<{ budget: boolean; model: boolean }>(() => ({ budget: false, model: false }));
