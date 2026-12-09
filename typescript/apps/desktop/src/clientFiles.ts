import * as Wire from "@chapchoo/rpc-client/wire/conversations";
import { callClient, invokeClient } from "./clientProtocol";
import { attachmentIpcBytes } from "./desktopChat";
import type { NativeAttachmentAccess } from "@chapchoo/chat/components/ChatFiles";
import type { ClientScope } from "./clientProtocol";
import type { ChatFileOperations } from "./desktopChat";

type Uploaded = { conversationId: string; uploadId: string };
type Original =
  | { result: "image" | "ready"; bytes: number }
  | { result: "missing" }
  | { result: "finished" };

export function remoteFiles(scope: ClientScope): ChatFileOperations {
  return {
    upload: async (agentId, conversationId, file): Promise<Uploaded> => {
      const id = await invokeClient<string>(
        scope,
        "desktop_client_begin_upload",
        {
          draft: {
            agentId,
            conversationId,
            displayName: file.name,
            sizeBytes: file.size,
          },
        },
      );
      try {
        for (let offset = 0; offset < file.size;) {
          const content = new Uint8Array(
            await file.slice(offset, offset + attachmentIpcBytes).arrayBuffer(),
          );
          const next = await invokeClient<number>(
            scope,
            "desktop_client_upload_piece",
            {
              id,
              offset,
              content: Array.from(content),
            },
          );
          if (next !== offset + content.length)
            throw new Error("The upload offset changed.");
          offset = next;
        }
        return await invokeClient<Uploaded>(
          scope,
          "desktop_client_finish_upload",
          { id },
        );
      } catch (error) {
        await invokeClient(scope, "desktop_client_cancel_upload", { id }).catch(
          () => undefined,
        );
        throw error;
      }
    },
    forAgent: (agentId): NativeAttachmentAccess => {
      function original(
        action: "probe" | "save",
        conversationId: string,
        messageId: string,
        attachmentId: string,
      ): Promise<Original> {
        return invokeClient(scope, "desktop_client_original", {
          original: { agentId, conversationId, messageId, attachmentId },
          action,
        });
      }
      return {
        preview: async (
          conversationId,
          owner,
          attachmentId,
        ): ReturnType<NativeAttachmentAccess["preview"]> => {
          const { png, confirmedMissing } = await callClient(
            scope,
            "read_preview",
            Wire.ChatPreviewRequest,
            Wire.ChatPreview,
            {
              scope: { agentId, conversationId },
              attachmentId,
              messageId: "messageId" in owner ? owner.messageId : undefined,
              inputId: "inputId" in owner ? owner.inputId : undefined,
            },
          );
          if (confirmedMissing || !png.length)
            throw new Error("Preview unavailable.");
          return new Blob([Uint8Array.from(png)], { type: "image/png" });
        },
        probe: async (
          conversationId,
          messageId,
          attachmentId,
        ): ReturnType<NativeAttachmentAccess["probe"]> => {
          const value = await original(
            "probe",
            conversationId,
            messageId,
            attachmentId,
          );
          if (value.result === "finished") return { result: "unavailable" };
          return value;
        },
        open: async (
          conversationId,
          messageId,
          attachmentId,
        ): ReturnType<NativeAttachmentAccess["open"]> => {
          const bytes = await invokeClient<ArrayBuffer>(
            scope,
            "desktop_client_original",
            {
              original: { agentId, conversationId, messageId, attachmentId },
              action: "open",
            },
          );
          return new Blob([bytes]);
        },
        save: async (
          conversationId,
          messageId,
          attachmentId,
        ): ReturnType<NativeAttachmentAccess["save"]> => {
          const { result } = await original(
            "save",
            conversationId,
            messageId,
            attachmentId,
          );
          if (result !== "finished") throw new Error("Original unavailable.");
        },
      };
    },
  };
}
