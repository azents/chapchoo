import { SupplyContent } from "@chapchoo/chat/components/Supply";
import { supplyCopy } from "@chapchoo/chat/supplyCopy";
import { sameHarnessSupply } from "@chapchoo/web-core/conversation-supply";
import { harnessSupplyChoice } from "@chapchoo/web-core/conversation-types";
import { useState } from "react";
import type { HarnessSupplyChoice } from "@chapchoo/web-core/conversation-types";
import type { ReactElement } from "react";

export function SupplySheetPreview({
  locale,
  saved,
  onSave,
}: {
  locale: string;
  saved: HarnessSupplyChoice;
  onSave: (draft: HarnessSupplyChoice) => void;
}): ReactElement {
  const copy = supplyCopy(locale);
  const [draft, setDraft] = useState(saved);
  const [submission, setSubmission] = useState<"ready" | "saved">("ready");
  return (
    <SupplyContent
      copy={copy}
      state={{
        type: "ready",
        saved: { choice: saved },
        applied: { type: "managed" },
        draft,
        submission,
        stale: false,
        writable: true,
        saveable:
          harnessSupplyChoice.safeParse(draft).success &&
          !sameHarnessSupply(draft, saved),
      }}
      observation={{
        preparation: {
          freshness: "current",
          node: "v24.22.3",
          adapter: "2.6.0",
          codex: "0.171.0",
        },
        savedAuthenticationId: "fixture-connection",
        appliedAuthenticationId: "fixture-connection",
      }}
      onMode={(type) => {
        setSubmission("ready");
        setDraft(type === "managed" ? { type } : { type, path: "" });
      }}
      onPath={(path) => {
        setSubmission("ready");
        setDraft({ type: "existing", path });
      }}
      onSave={() => {
        onSave(draft);
        setSubmission("saved");
      }}
      onRead={() => {
        setDraft(saved);
        setSubmission("ready");
      }}
    />
  );
}
