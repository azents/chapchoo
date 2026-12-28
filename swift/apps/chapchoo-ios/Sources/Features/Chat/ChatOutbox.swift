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
    case rejected([ChatUpload])
  }

  let id: String
  let text: String
  let attachments: [String]
  var conversationID: String?
  var phase: Phase
  var fileDetails: [AttachmentInfo] = []
  var attachmentIssue: UploadIssue?

  enum Recovery: Equatable {
    case edit
    case choose
    case resume
  }

  var recovery: Recovery? {
    switch phase {
    case .submitting, .accepted: return nil
    case .rejected: return .edit
    case .retained(let input):
      if input.failed { return .choose }
      return input.needsResume ? .resume : nil
    }
  }

  var failed: Bool {
    if case .rejected = phase { return true }
    return input?.failed == true
  }

  var input: PendingChatInput? {
    if case .retained(let input) = phase { return input }
    return nil
  }
}

extension ChatReadState {
  mutating func enqueue(_ input: PreparedInput) {
    unconfirmed = input
    outgoing.append(
      OutgoingMessage(
        id: input.requestID, text: input.text,
        attachments: uploads.map(\.info.name), conversationID: input.conversationID,
        phase: .submitting, fileDetails: uploads.map(\.info)))
    draft = ""
    uploads = []
  }

  mutating func accepted(_ receipt: Chapchoo_Conversations_InputAcceptance) {
    let request = receipt.requestID
    if unconfirmed?.requestID == request { unconfirmed = nil }
    setAside.removeAll { $0.requestID == request }
    if let index = outgoing.firstIndex(where: { $0.id == request }),
      case .submitting = outgoing[index].phase
    {
      outgoing[index].conversationID = receipt.conversationID
      outgoing[index].phase = .accepted(receipt)
    }
  }

  mutating func reconcileMessages() {
    let recorded = Set(messages.filter(\.fromUser).compactMap(\.inputRequestID))
    if let input = unconfirmed, recorded.contains(input.requestID),
      input.conversationID == nil || input.conversationID == conversationID
    {
      unconfirmed = nil
    }
    setAside.removeAll {
      recorded.contains($0.requestID)
        && ($0.conversationID == nil || $0.conversationID == conversationID)
    }
    outgoing.removeAll { item in
      recorded.contains(item.id)
        && (item.conversationID == nil || item.conversationID == conversationID)
    }
  }

  mutating func reconcile(_ page: PendingPage) {
    // A bounded queue page may lag receipts or omit a send in progress.
    for input in page.inputs {
      accepted(input.receipt)
      if let index = outgoing.firstIndex(where: { $0.id == input.id }) {
        outgoing[index].phase = .retained(input)
      } else {
        outgoing.append(
          OutgoingMessage(
            id: input.id, text: input.text,
            attachments: input.attachments, conversationID: input.receipt.conversationID,
            phase: .retained(input)))
      }
    }
    outgoing.removeAll { item in
      guard let input = item.input else { return false }
      return input.failed && page.closed.contains(input.receipt.id)
    }
    reconcileMessages()
  }
}
