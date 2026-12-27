import { useState } from "react";
import { useT } from "../../../i18n";
import { Button, Dialog } from "../../../ui/primitives";
import type { TestDraft } from "./api";
import { QuestionTester } from "./QuestionTester";

/** „Frage testen…“: öffnet den Fragentester (08 AI-042) in einem Dialog; mit `draft` für den Entwurf des Fragen-Editors. */
export function TesterButton({ draft, isDisabled }: { draft?: TestDraft; isDisabled?: boolean }) {
  const t = useT();
  const [open, setOpen] = useState(false);
  return <>
    <Button isDisabled={isDisabled} onPress={() => setOpen(true)}>{t("ai-tester-open")}</Button>
    <Dialog title={t("ai-tester-title")} isOpen={open} onOpenChange={setOpen} size="large" isDismissable={false}
      footer={(close) => <Button onPress={() => { close(); setOpen(false); }}>{t("ai-tester-close")}</Button>}>
      <QuestionTester draft={draft} />
    </Dialog>
  </>;
}
