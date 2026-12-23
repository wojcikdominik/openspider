import { afterEach, expect, it } from "vitest";
import { getT, setLanguage } from "../../../i18n";
import { issueText } from "./context";

afterEach(() => setLanguage("en"));

const issue = (reason: string) => ({ messageKey: "err-config-validation", args: { reason } });

// spec: INTEG-184
it("names an invalid regular expression in the language of the interface", async () => {
  await setLanguage("en");
  expect(issueText(getT(), issue("ungültiger regulärer Ausdruck: Parsing error"))).toBe("Invalid regular expression: Parsing error");
  expect(issueText(getT(), issue("ungültiger regulärer Ausdruck"))).toBe("A regular expression is invalid.");
  expect(issueText(getT(), issue("must be positive"))).toBe("must be positive");
  await setLanguage("de");
  expect(issueText(getT(), issue("ungültiger regulärer Ausdruck: Parsing error"))).toBe("Ungültiger regulärer Ausdruck: Parsing error");
});
