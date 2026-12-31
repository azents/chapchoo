export interface DraftUploadReceipt {
  conversationId: string;
  uploadId: string;
}

export async function uploadDraftAttachment(
  basePath: string,
  agentId: string,
  file: File,
  conversationId?: string,
  attemptSignal?: AbortSignal,
): Promise<DraftUploadReceipt | "fileBytes" | "upload"> {
  const query = new URLSearchParams({
    agentId,
    displayName: file.name,
    declaredBytes: String(file.size),
  });
  if (conversationId) {
    query.set("conversationId", conversationId);
  }
  const response = await fetch(
    `${basePath}/api/chat-attachments/upload?${query}`,
    {
      method: "POST",
      credentials: "same-origin",
      body: file,
      signal: attemptSignal
        ? AbortSignal.any([attemptSignal, AbortSignal.timeout(120_000)])
        : AbortSignal.timeout(120_000),
    },
  );
  const value: unknown = await response.json();
  if (!response.ok) {
    return response.status === 413 &&
      value !== null &&
      typeof value === "object" &&
      "reason" in value &&
      value.reason === "DOMAIN_REASON_ATTACHMENT_FILE_BYTES"
      ? "fileBytes"
      : "upload";
  }
  if (
    !value ||
    typeof value !== "object" ||
    !("uploadId" in value) ||
    typeof value.uploadId !== "string" ||
    !value.uploadId ||
    !("conversationId" in value) ||
    typeof value.conversationId !== "string" ||
    !value.conversationId ||
    (conversationId && conversationId !== value.conversationId)
  ) {
    return "upload";
  }
  return { conversationId: value.conversationId, uploadId: value.uploadId };
}
