import Foundation
import GRPCCore

struct PendingPage: Sendable {
  var inputs: [PendingChatInput] = []
  var closed: Set<String> = []
}

func retainedText(
  _ input: Chapchoo_Conversations_RetainedInput, scope: Chapchoo_Conversations_OwnerInputScope,
  api: Chapchoo_Conversations_Conversations.Client<ServerTransport>, headers: Metadata
) async throws -> String {
  guard input.totalBytes >= 0, input.totalBytes <= 16 * 1024 * 1024 else {
    throw ClientFailure.invalidResponse
  }
  var request = Chapchoo_Conversations_OwnerInputRead()
  request.scope = scope
  request.requestID = input.acceptance.requestID
  var bytes = Data()
  while bytes.count < input.totalBytes {
    try Task.checkCancellation()
    request.offset = UInt32(bytes.count)
    request.length = UInt32(min(32_768, Int(input.totalBytes) - bytes.count))
    let chunk: Chapchoo_Conversations_FieldChunk = try await api.readInput(
      request, metadata: headers, options: VerifiedConnection.deadline)
    guard chunk.offset == bytes.count, chunk.totalBytes == input.totalBytes,
      !chunk.content.isEmpty, chunk.content.count <= request.length
    else {
      throw ClientFailure.invalidResponse
    }
    bytes.append(chunk.content)
  }
  guard let text = String(data: bytes, encoding: .utf8) else { throw ClientFailure.invalidResponse }
  return text
}

struct OutgoingMessage: Identifiable, Sendable {
  enum Phase: Sendable {
    case submitting
    case accepted(Chapchoo_Conversations_InputAcceptance)
    case retained(PendingChatInput)
    case failed
  }

  let id: String
  let text: String
  let attachments: [String]
  var conversationID: String?
  var phase: Phase
  var fileDetails: [AttachmentInfo] = []
  var attachmentIssue: UploadIssue?
  var stored: StoredChatAttempt?
  var storageFailed = false

  var requestID: String {
    receipt?.requestID ?? stored?.draft.requestID ?? id
  }

  var receipt: Chapchoo_Conversations_InputAcceptance? {
    switch phase {
    case .accepted(let receipt): return receipt
    case .retained(let input): return input.receipt
    default: return nil
    }
  }

  enum Recovery: Equatable {
    case choose
    case resume
  }

  var recovery: Recovery? {
    switch phase {
    case .submitting, .accepted: return nil
    case .failed: return .choose
    case .retained(let input):
      if input.failed { return .choose }
      return input.needsResume ? .resume : nil
    }
  }

  var failed: Bool {
    if case .failed = phase { return true }
    return input?.failed == true
  }

  var input: PendingChatInput? {
    if case .retained(let input) = phase { return input }
    return nil
  }
}

extension ChatReadState {
  mutating func enqueue(_ input: PreparedInput, stored: StoredChatAttempt? = nil) {
    outgoing.append(
      OutgoingMessage(
        id: stored?.bubbleID ?? input.requestID, text: input.text,
        attachments: uploads.map(\.info.name), conversationID: input.conversationID,
        phase: .submitting, fileDetails: uploads.map(\.info), stored: stored))
    draft = ""
    uploads = []
  }

  mutating func submitRetry(_ attempt: StoredChatAttempt, replacing requestID: String) {
    guard
      let index = outgoing.firstIndex(where: {
        $0.id == attempt.bubbleID && $0.requestID == requestID
      })
    else { return }
    outgoing[index].phase = .submitting
    outgoing[index].conversationID = attempt.draft.conversationID
    outgoing[index].stored = attempt
    outgoing[index].storageFailed = false
    outgoing[index].attachmentIssue = nil
  }

  mutating func rejectRetry(_ attempt: StoredChatAttempt, restoring previous: OutgoingMessage) {
    guard
      let index = outgoing.firstIndex(where: {
        $0.id == attempt.bubbleID && $0.requestID == attempt.draft.requestID
      })
    else { return }
    outgoing[index] = previous
    reconcileMessages()
  }

  mutating func accepted(_ receipt: Chapchoo_Conversations_InputAcceptance) {
    if let index = outgoing.firstIndex(where: {
      $0.requestID == receipt.requestID
        && ($0.conversationID == nil || $0.conversationID == receipt.conversationID)
    }), case .submitting = outgoing[index].phase {
      outgoing[index].conversationID = receipt.conversationID
      outgoing[index].phase = .accepted(receipt)
      outgoing[index].stored = nil
    }
  }

  mutating func reconcileMessages() {
    outgoing.removeAll { item in
      guard item.conversationID == nil || item.conversationID == conversationID else {
        return false
      }
      return messages.contains {
        guard $0.fromUser, $0.inputRequestID == item.requestID else { return false }
        guard let receipt = item.receipt, receipt.hasExpiresAt else { return true }
        return $0.inputOperationID == receipt.id
      }
    }
  }

  mutating func reconcile(_ page: PendingPage) {
    for input in page.inputs {
      if outgoing.contains(where: { item in
        guard let parent = item.stored?.draft.parent else { return false }
        return parent.requestID == input.id
          && (parent.conversationID == nil || parent.conversationID == input.receipt.conversationID)
          && (parent.operationID == nil || parent.operationID == input.receipt.id)
      }) {
        continue
      }
      let lineage = input.receipt.hasLineageID ? input.receipt.lineageID : nil
      if let index = outgoing.firstIndex(where: {
        $0.requestID == input.id
          && ($0.conversationID == nil || $0.conversationID == input.receipt.conversationID)
      }) {
        outgoing[index].conversationID = input.receipt.conversationID
        outgoing[index].phase = .retained(input)
        outgoing[index].stored = nil
      } else if let lineage,
        let index = outgoing.firstIndex(where: {
          $0.receipt?.lineageID == lineage && $0.conversationID == input.receipt.conversationID
        })
      {
        guard let current = outgoing[index].receipt, current.acceptedAt <= input.receipt.acceptedAt
        else { continue }
        outgoing[index].phase = .retained(input)
      } else {
        outgoing.append(
          OutgoingMessage(
            id: lineage ?? input.id, text: input.text,
            attachments: input.attachments, conversationID: input.receipt.conversationID,
            phase: .retained(input)))
      }
    }
    outgoing.removeAll { item in
      guard let input = item.input else { return false }
      return !input.receipt.hasExpiresAt && input.failed && page.closed.contains(input.receipt.id)
    }
    reconcileMessages()
  }
}

extension Array where Element == OutgoingMessage {
  func inputClosureFrontier(conversationID: String) -> [Chapchoo_Conversations_InputAcceptance] {
    compactMap(\.receipt).filter { $0.conversationID == conversationID }
  }
}
