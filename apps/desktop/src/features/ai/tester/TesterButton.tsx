import { useState } from "react";
import { useT } from "../../../i18n";
import { Button, Dialog } from "../../../ui/primitives";
import { QuestionTester } from "./QuestionTester";

/** „Frage testen…“: öffnet den Fragentester (08 AI-042) in einem Dialog. */
export function TesterButton() {
  const t = useT();
  const [open, setOpen] = useState(false);
  return <>
    <Button onPress={() => setOpen(true)}>{t("ai-tester-open")}</Button>
    <Dialog title={t("ai-tester-title")} isOpen={open} onOpenChange={setOpen} size="large" isDismissable={false}
      footer={(close) => <Button onPress={() => { close(); setOpen(false); }}>{t("ai-tester-close")}</Button>}>
      <QuestionTester />
    </Dialog>
  </>;
}
