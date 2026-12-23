// Datenflussübersicht (CLOUD-017): was an wen geht, was nicht, und was man dazu wissen sollte. Die Datenarten kommen vom Kern;
// eine unbekannte steht mit ihrer Kennung da, damit die Übersicht nie eine verschweigt.
import { useT } from "../../i18n";
import type { EvnxtDataKind } from "../../ipc/gen/EvnxtDataKind";

const NOT_SENT = ["secrets", "media", "integrations", "names", "external"] as const;

export function DataFlow({ kinds, account }: { kinds: readonly EvnxtDataKind[]; account: string }) {
  const t = useT();
  return (
    <div className="os-evnxt-flow">
      <section>
        <h3>{t("evnxt-flow-recipient")}</h3>
        <p>{t("evnxt-flow-recipient-evnxt")}</p>
        <p>{t("evnxt-flow-recipient-ai")}</p>
        <p>{t("evnxt-flow-recipient-more")}</p>
      </section>
      <section>
        <h3>{t("evnxt-flow-sent")}</h3>
        <ul data-testid="evnxt-kinds">{kinds.map((kind) => <li key={kind} data-kind={kind}>{t(`evnxt-kind-${kind}`, {}, { fallback: kind })}</li>)}</ul>
      </section>
      <section>
        <h3>{t("evnxt-flow-not-sent")}</h3>
        <ul>{NOT_SENT.map((id) => <li key={id}>{t(`evnxt-not-sent-${id}`)}</li>)}</ul>
      </section>
      <section>
        <h3>{t("evnxt-flow-good-to-know")}</h3>
        <ul>
          <li>{t("evnxt-flow-personal")}</li>
          <li>{t("evnxt-flow-quota")}</li>
          <li>{t("evnxt-flow-retention")}</li>
          <li>{t("evnxt-flow-validity", { account })}</li>
        </ul>
      </section>
    </div>
  );
}
