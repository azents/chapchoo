import Foundation
import GRPCCore
import SwiftProtobuf

struct ChatAttachment: Codable, Hashable, Identifiable, Sendable {
  let id: String
  let name: String
  let hasPreview: Bool

  init(_ attachment: Chapchoo_Conversations_MessageAttachment) {
    id = attachment.id
    name = attachment.displayName
    hasPreview = attachment.hasSavedPreview_p
  }
}

struct ChatMessage: Codable, Hashable, Identifiable, Sendable {
  let id: String
  let order: Int64
  let fromUser: Bool
  let body: String
  let attachments: [ChatAttachment]
  let inputRequestID: String?
  var voiceCaption: Bool? = nil
}

struct ChatMessagePage: Codable, Sendable {
  static let batchSize = 25

  let conversationID: String?
  let head: Int64
  let matchesCache: Bool
  let reset: Bool
  let messages: [ChatMessage]

  func checkpoint(retaining recent: [ChatMessage]) -> ChatMessagePage {
    ChatMessagePage(
      conversationID: conversationID, head: recent.last?.order ?? head, matchesCache: false,
      reset: false, messages: recent)
  }
}

struct MessagePageReader: Sendable {
  private var region: Chapchoo_Conversations_MessageRegion?
  private var messages: [ChatMessage] = []
  private var body = Data()

  mutating func read(_ frame: Chapchoo_Conversations_MessagePageFrame) throws {
    switch frame.part {
    case .region(let header):
      guard region == nil, header.through >= 0 else { throw ClientFailure.invalidResponse }
      var previous: Int64 = 0
      for message in header.messages {
        guard !message.id.isEmpty, message.totalBytes >= 0, message.receiptOrder > previous,
          message.receiptOrder <= header.through, message.role == .user || message.role == .agent
        else { throw ClientFailure.invalidResponse }
        previous = message.receiptOrder
      }
      region = header
      try readEmptyBodies()
    case .body(let piece):
      guard let region, messages.count < region.messages.count,
        !piece.content.isEmpty
      else { throw ClientFailure.invalidResponse }
      let metadata = region.messages[messages.count]
      guard piece.offset == body.count, piece.totalBytes == metadata.totalBytes,
        body.count + piece.content.count <= metadata.totalBytes
      else { throw ClientFailure.invalidResponse }
      body.append(piece.content)
      if body.count == metadata.totalBytes {
        try readMessage(metadata)
        try readEmptyBodies()
      }
    case nil:
      throw ClientFailure.invalidResponse
    }
  }

  mutating func finish() throws -> ChatMessagePage {
    guard let region, messages.count == region.messages.count, body.isEmpty
    else { throw ClientFailure.invalidResponse }
    return ChatMessagePage(
      conversationID: region.hasConversationID ? region.conversationID : nil,
      head: region.through, matchesCache: region.cacheVerified, reset: region.reset,
      messages: messages
    )
  }

  private mutating func readEmptyBodies() throws {
    guard let region else { throw ClientFailure.invalidResponse }
    while messages.count < region.messages.count, region.messages[messages.count].totalBytes == 0 {
      try readMessage(region.messages[messages.count])
    }
  }

  private mutating func readMessage(_ metadata: Chapchoo_Conversations_MessageMetadata) throws {
    guard let text = String(data: body, encoding: .utf8)
    else { throw ClientFailure.invalidResponse }
    messages.append(
      ChatMessage(
        id: metadata.id, order: metadata.receiptOrder, fromUser: metadata.role == .user,
        body: text, attachments: metadata.attachments.map(ChatAttachment.init),
        inputRequestID: metadata.hasSourceInputRequestID ? metadata.sourceInputRequestID : nil,
        voiceCaption: metadata.voiceCaption ? true : nil
      ))
    body = Data()
  }
}

struct ChatSnapshot: Sendable {
  let record: AgentRecord
  let conversation: Chapchoo_Conversations_OwnerConversation

  var capture: Chapchoo_Conversations_CaptureState { conversation.conversation }

  var canSend: Bool {
    let computer = record.computer
    if computer.connector == .connected, computer.kind != .cloud || computer.power == .running {
      return true
    }
    return computer.kind == .cloud
      && (computer.actions.contains {
        $0.action == .start && $0.available
      } || (computer.desired == .running && [.starting, .accepted].contains(computer.phase)))
  }

  var canUpload: Bool {
    canSend && conversation.attachmentUploadAvailable && record.computer.connector == .connected
  }

  var inputTarget: Chapchoo_Conversations_InputTarget {
    var target = Chapchoo_Conversations_InputTarget()
    target.target = capture.hasSnapshotID ? .snapshotID(capture.snapshotID) : .notStarted(.init())
    return target
  }
}

enum InputResultFailure: Error {
  case notYetConfirmed
}

struct PreparedInput: Sendable {
  let requestID: String
  let conversationID: String?
  let text: String
  let uploads: [String]

  static func acceptsText(_ text: String) -> Bool {
    !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
      && !text.utf8.contains(0) && text.utf8.count <= 16 * 1024 * 1024
  }
}

extension ActiveClient {
  func chatSnapshot(_ agent: ClientAgent) async throws -> ChatSnapshot {
    async let record = self.agent(agent)
    async let current = connection.call(credential) { rpc, headers in
      let response: Chapchoo_Conversations_OwnerConversation =
        try await Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
        .current(
          conversationRequest(agent.id), metadata: headers, options: VerifiedConnection.deadline)
      return response
    }
    return try await ChatSnapshot(record: record, conversation: current)
  }

  func readMessages(
    agent: ClientAgent, conversationID: String? = nil, before: Int64? = nil, after: Int64? = nil,
    cache: ChatMessagePage? = nil, through: Int64? = nil
  ) async throws -> ChatMessagePage {
    let team = workspace.id
    return try await connection.call(credential) { rpc, headers in
      var request = Chapchoo_Conversations_OwnerMessagesRequest()
      request.scope.agentID = agent.id
      if let conversationID { request.scope.conversationID = conversationID }
      request.teamID = team
      request.limit = UInt32(ChatMessagePage.batchSize)
      if let before { request.window = .before(before) }
      if let after {
        request.expectedConversationID = request.scope.conversationID
        var window = Chapchoo_Conversations_MessageAfter()
        window.order = after
        request.window = .after(window)
      }
      if let cache, let scope = cache.conversationID,
        let last = cache.messages.last, last.order == cache.head
      {
        request.expectedConversationID = scope
        request.cachedHead.order = last.order
        request.cachedHead.receiptID = last.id
        var after = Chapchoo_Conversations_MessageAfter()
        after.order = last.order
        if let through { after.through = through }
        request.window = .after(after)
      }
      return try await Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
        .readMessagePage(request, metadata: headers, options: Self.messageReadDeadline) {
          response in
          var reader = MessagePageReader()
          for try await frame in response.messages { try reader.read(frame) }
          return try reader.finish()
        }
    }
  }

  func send(_ draft: PreparedInput, snapshot: ChatSnapshot) async throws
    -> Chapchoo_Conversations_InputAcceptance
  {
    guard snapshot.canSend else { throw ClientFailure.unavailable }
    guard PreparedInput.acceptsText(draft.text) else { throw ClientFailure.invalidResponse }
    let bytes = Data(draft.text.utf8)
    guard let size = UInt32(exactly: bytes.count) else { throw ClientFailure.invalidResponse }
    return try await connection.call(credential) { rpc, headers in
      let api = Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
      var piece = Chapchoo_Conversations_OwnerInputPiece()
      piece.agentID = snapshot.record.agent.id
      if let conversationID = draft.conversationID { piece.conversationID = conversationID }
      piece.requestID = draft.requestID
      piece.target = snapshot.inputTarget
      piece.totalBytes = size
      var offset = 0
      do {
        repeat {
          let end = min(offset + 32_768, bytes.count)
          piece.offset = UInt32(offset)
          piece.content = bytes.subdata(in: offset..<end)
          let progress: Chapchoo_Conversations_OwnerInputProgress
          if draft.uploads.isEmpty {
            progress = try await api.submitInput(
              piece, metadata: headers, options: VerifiedConnection.deadline)
          } else {
            var attached = Chapchoo_Conversations_OwnerAttachedInputPiece()
            attached.piece = piece
            attached.uploadIds = draft.uploads
            progress = try await api.submitAttachedInput(
              attached, metadata: headers, options: VerifiedConnection.deadline)
          }
          if case .accepted(let receipt) = progress.outcome {
            guard end == bytes.count, receipt.requestID == draft.requestID else {
              throw ClientFailure.invalidResponse
            }
            return receipt
          }
          guard case .uploading = progress.outcome else { throw ClientFailure.invalidResponse }
          offset = end
        } while offset < bytes.count
        throw ClientFailure.invalidResponse
      } catch let error where uncertainClientResult(error) {
        return try await self.findInput(draft, agent: snapshot.record.agent)
      }
    }
  }

  func findInput(_ draft: PreparedInput, agent: ClientAgent) async throws
    -> Chapchoo_Conversations_InputAcceptance
  {
    try await connection.call(credential) { rpc, headers in
      let api = Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
      var query = Chapchoo_Conversations_OwnerInputResultRequest()
      query.agentID = agent.id
      query.requestID = draft.requestID
      if let conversationID = draft.conversationID {
        query.conversationID = conversationID
      } else {
        let current: Chapchoo_Conversations_CurrentCaptureState = try await api.inputTarget(
          conversationRequest(agent.id), metadata: headers, options: VerifiedConnection.deadline)
        query.conversationID = current.conversation.conversationID
      }
      let status: Chapchoo_Conversations_OwnerInputStatus = try await api.inputResult(
        query, metadata: headers, options: VerifiedConnection.deadline)
      guard status.hasAcceptance else { throw InputResultFailure.notYetConfirmed }
      guard status.acceptance.requestID == draft.requestID
      else { throw ClientFailure.invalidResponse }
      return status.acceptance
    }
  }

  func pendingInputs(_ snapshot: ChatSnapshot, cached: [PendingChatInput]) async throws
    -> PendingPage
  {
    let scope = inputScope(snapshot)
    guard !scope.conversationID.isEmpty else { return PendingPage() }
    return try await connection.call(credential) { rpc, headers in
      let api = Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
      var query = Chapchoo_Conversations_OwnerInputsRequest()
      query.scope = scope
      query.limit = 20
      query.knownIds = Array(
        cached.filter { $0.receipt.conversationID == scope.conversationID }.map(\.receipt.id)
          .prefix(25))
      let retained: Chapchoo_Conversations_RetainedInputs = try await api.inputs(
        query, metadata: headers, options: VerifiedConnection.deadline)
      return try await withThrowingTaskGroup(of: PendingChatInput.self) { group in
        for input in retained.inputs {
          guard input.hasAcceptance, !input.acceptance.requestID.isEmpty,
            !input.acceptance.id.isEmpty, input.acceptance.conversationID == scope.conversationID
          else { throw ClientFailure.invalidResponse }
          group.addTask {
            var result = Chapchoo_Conversations_OwnerInputResultRequest()
            result.agentID = scope.agentID
            result.conversationID = scope.conversationID
            result.requestID = input.acceptance.requestID
            let status: Chapchoo_Conversations_OwnerInputStatus = try await api.inputResult(
              result, metadata: headers, options: VerifiedConnection.deadline)
            var resume = false
            if self.isMac && !status.failed && status.delivery.observation == nil {
              var query = Chapchoo_Computers_LocalInputRequest()
              query.agentID = scope.agentID
              query.conversationID = scope.conversationID
              query.requestID = input.acceptance.requestID
              query.inputID = input.acceptance.id
              let state: Chapchoo_Computers_LocalInputState =
                try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc)
                .inputState(query, metadata: headers, options: VerifiedConnection.deadline)
              resume = state.needsExecution
            }

            let text: String
            if let previous = cached.first(where: { $0.receipt == input.acceptance }) {
              text = previous.text
            } else {
              text = try await retainedText(input, scope: scope, api: api, headers: headers)
            }
            return PendingChatInput(
              text: text, attachments: input.attachments.map(\.displayName),
              receipt: input.acceptance, failed: status.failed, needsResume: resume,
              delivery: status.delivery.observation
            )
          }
        }
        var values: [PendingChatInput] = []
        for try await value in group { values.append(value) }
        return PendingPage(
          inputs: values.sorted { $0.receipt.acceptedAt < $1.receipt.acceptedAt },
          closed: Set(retained.closedIds))
      }
    }
  }

  func resumeInput(_ input: PendingChatInput, snapshot: ChatSnapshot) async throws {
    guard isMac, input.needsResume else { throw ClientFailure.invalidResponse }
    try await connection.call(credential) { rpc, headers in
      var query = Chapchoo_Computers_LocalInputRequest()
      query.agentID = snapshot.record.agent.id
      query.conversationID = snapshot.capture.conversationID
      query.requestID = input.receipt.requestID
      query.inputID = input.receipt.id
      let _: Google_Protobuf_Empty = try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc)
        .resumeInput(query, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func removeInput(_ input: PendingChatInput, snapshot: ChatSnapshot) async throws {
    guard input.failed else { throw ClientFailure.unavailable }
    let scope = inputScope(snapshot)
    try await connection.call(credential) { rpc, headers in
      var request = Chapchoo_Conversations_OwnerDeleteInput()
      request.scope = scope
      request.requestID = input.receipt.requestID
      let _: Google_Protobuf_Empty = try await Chapchoo_Conversations_Conversations.Client(
        wrapping: rpc
      )
      .deleteInput(request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func retryInput(_ input: PendingChatInput, snapshot: ChatSnapshot) async throws
    -> Chapchoo_Conversations_InputAcceptance
  {
    guard snapshot.canSend, input.failed else { throw ClientFailure.unavailable }
    let scope = inputScope(snapshot)
    return try await connection.call(credential) { rpc, headers in
      var request = Chapchoo_Conversations_OwnerRetryInput()
      request.scope = scope
      request.originalInputID = input.receipt.id
      request.originalRequestID = input.receipt.requestID
      request.requestID = UUID().uuidString
      let receipt: Chapchoo_Conversations_InputAcceptance =
        try await Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
        .retryInput(request, metadata: headers, options: VerifiedConnection.deadline)
      guard receipt.requestID == request.requestID, receipt.conversationID == scope.conversationID
      else {
        throw ClientFailure.invalidResponse
      }
      return receipt
    }
  }

  private static var messageReadDeadline: CallOptions {
    var value = CallOptions.defaults
    value.timeout = .seconds(30)
    return value
  }
}

struct PendingChatInput: Identifiable, Sendable {
  let text: String
  let attachments: [String]
  let receipt: Chapchoo_Conversations_InputAcceptance
  let failed: Bool
  var needsResume = false
  let delivery: Chapchoo_Conversations_InputDelivery.OneOf_Observation?
  var mayHaveBeenDelivered: Bool {
    if case .possibleForwarding = delivery { return failed }
    return false
  }
  var id: String { receipt.requestID }
}

func conversationRequest(_ agentID: String) -> Chapchoo_Conversations_OwnerConversationRequest {
  var request = Chapchoo_Conversations_OwnerConversationRequest()
  request.agentID = agentID
  return request
}

private func inputScope(_ snapshot: ChatSnapshot) -> Chapchoo_Conversations_OwnerInputScope {
  var scope = Chapchoo_Conversations_OwnerInputScope()
  scope.agentID = snapshot.record.agent.id
  scope.conversationID = snapshot.capture.conversationID
  scope.target = snapshot.inputTarget
  return scope
}
