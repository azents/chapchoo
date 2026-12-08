import type { SupplyCopy } from "./supplyCopy";
import type {
  ConversationHeader,
  HarnessSupplyChoice,
} from "@chapchoo/web-core/conversation-types";

export interface SupplyInput {
  agentId: string;
  active: boolean;
  unavailable: boolean;
  applied?: HarnessSupplyChoice;
  observation?: Pick<
    ConversationHeader,
    "preparation" | "savedAuthenticationId" | "appliedAuthenticationId"
  >;
}
export type SupplyChoice =
  HarnessSupplyChoice | { type: "existing"; path?: never };

export type SupplyState =
  | { type: "loading" }
  | { type: "error" }
  | {
      type: "ready";
      saved: { choice: SupplyChoice };
      applied?: SupplyChoice;
      draft: SupplyChoice;
      submission: "ready" | "saving" | "saved";
      saveError?: string;
      stale: boolean;
      writable: boolean;
      saveable: boolean;
    };
export interface SupplyProps {
  observation?: SupplyInput["observation"];
  copy: SupplyCopy;
  opened: boolean;
  state: SupplyState;
  onToggle: () => void;
  onMode: (mode: "managed" | "existing") => void;
  onPath?: (path: string) => void;
  onSave: () => void;
  onRead: () => void;
}
