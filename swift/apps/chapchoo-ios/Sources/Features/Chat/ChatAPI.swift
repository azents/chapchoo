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
  var inputOperationID: String?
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
        inputOperationID: metadata.hasSourceInputID ? metadata.sourceInputID : nil,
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

struct InputAttemptKey: Codable, Sendable {
  let conversationID: String?
  let requestID: String
  let snapshotID: String?
  var operationID: String?

  var target: Chapchoo_Conversations_InputTarget {
    var value = Chapchoo_Conversations_InputTarget()
    value.target = snapshotID.map { .snapshotID($0) } ?? .notStarted(.init())
    return value
  }

  func wire(_ agentID: String) -> Chapchoo_Conversations_OwnerInputAttemptKey {
    var value = Chapchoo_Conversations_OwnerInputAttemptKey()
    value.agentID = agentID
    if let conversationID { value.conversationID = conversationID }
    value.requestID = requestID
    return value
  }
}

struct PreparedInput: Codable, Sendable {
  let requestID: String
  let conversationID: String?
  let text: String
  var uploads: [String]
  var snapshotID: String?
  var parent: InputAttemptKey?
  var expiresAt = Date().addingTimeInterval(30)

  var key: InputAttemptKey {
    InputAttemptKey(conversationID: conversationID, requestID: requestID, snapshotID: snapshotID)
  }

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

  func send(_ draft: PreparedInput, agent: ClientAgent) async throws
    -> Chapchoo_Conversations_InputAcceptance
  {
    guard PreparedInput.acceptsText(draft.text), Date() < draft.expiresAt else {
      throw ClientFailure.unavailable
    }
    let bytes = Data(draft.text.utf8)
    guard let size = UInt32(exactly: bytes.count) else { throw ClientFailure.invalidResponse }
    return try await connection.call(credential) { rpc, headers in
      let api = Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
      var transfer = Chapchoo_Conversations_OwnerIndependentInputPiece()
      transfer.piece.agentID = agent.id
      if let conversationID = draft.conversationID {
        transfer.piece.conversationID = conversationID
      }
      transfer.piece.requestID = draft.requestID
      transfer.piece.target = draft.key.target
      transfer.piece.totalBytes = size
      transfer.uploadIds = draft.uploads
      if let parent = draft.parent {
        transfer.retryParent = parent.wire(agent.id)
        transfer.retryParentTarget = parent.target
        if let operationID = parent.operationID { transfer.retryParentOperationID = operationID }
      }
      var offset = 0
      repeat {
        try Task.checkCancellation()
        guard Date() < draft.expiresAt else { throw ClientFailure.unavailable }
        let end = min(offset + 32_768, bytes.count)
        transfer.piece.offset = UInt32(offset)
        transfer.piece.content = bytes.subdata(in: offset..<end)
        let progress: Chapchoo_Conversations_OwnerInputProgress =
          try await api
          .submitIndependentInput(transfer, metadata: headers, options: VerifiedConnection.deadline)
        switch progress.outcome {
        case .accepted(let receipt):
          guard end == bytes.count, receipt.requestID == draft.requestID,
            receipt.hasLineageID, receipt.hasExpiresAt,
            draft.conversationID == nil || draft.conversationID == receipt.conversationID
          else { throw ClientFailure.invalidResponse }
          return receipt
        case .uploading(let piece) where piece.nextOffset == end:
          offset = end
        default:
          throw ClientFailure.invalidResponse
        }
      } while offset < bytes.count
      throw ClientFailure.invalidResponse
    }
  }

  func readAttempt(_ key: InputAttemptKey, agent: ClientAgent) async throws
    -> Chapchoo_Conversations_OwnerInputAttempt
  {
    try await connection.call(credential) { rpc, headers in
      var query = Chapchoo_Conversations_OwnerInputAttemptRead()
      query.key = key.wire(agent.id)
      return try await Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
        .readInputAttempt(query, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func closeAttempt(_ key: InputAttemptKey, agent: ClientAgent) async throws
    -> Chapchoo_Conversations_OwnerInputAttempt
  {
    try await connection.call(credential) { rpc, headers in
      var request = Chapchoo_Conversations_OwnerInputAttemptClose()
      request.key = key.wire(agent.id)
      request.target = key.target
      if let operationID = key.operationID { request.operationID = operationID }
      return try await Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
        .closeInputAttempt(request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func sendSavedReply(_ draft: PreparedInput, snapshot: ChatSnapshot) async throws
    -> Chapchoo_Conversations_InputAcceptance
  {
    guard snapshot.canSend, draft.conversationID == snapshot.capture.conversationID else {
      throw ClientFailure.unavailable
    }
    return try await send(draft, agent: snapshot.record.agent)
  }

  func savedReplyAcceptance(_ draft: PreparedInput, agent: ClientAgent) async throws
    -> Chapchoo_Conversations_InputAcceptance?
  {
    let status = try await readAttempt(draft.key, agent: agent)
    if status.hasAcceptance { return status.acceptance }
    guard let conversationID = draft.conversationID else { throw ClientFailure.invalidResponse }
    // Replies saved by an older installation retain the legacy scoped receipt.
    return try await connection.call(credential) { rpc, headers in
      let api = Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
      var query = Chapchoo_Conversations_OwnerInputResultRequest()
      query.agentID = agent.id
      query.conversationID = conversationID
      query.requestID = draft.requestID
      let response: Chapchoo_Conversations_OwnerInputStatus = try await api.inputResult(
        query, metadata: headers, options: VerifiedConnection.deadline)
      return response.hasAcceptance ? response.acceptance : nil
    }
  }

  func pendingInputs(
    _ snapshot: ChatSnapshot, cached: [PendingChatInput], known: [String]
  ) async throws -> PendingPage {
    let scope = inputScope(snapshot)
    guard !scope.conversationID.isEmpty else { return PendingPage() }
    return try await connection.call(credential) { rpc, headers in
      let api = Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
      var query = Chapchoo_Conversations_OwnerInputsRequest()
      query.scope = scope
      query.limit = 20
      query.knownIds = Array(known.prefix(25))
      let retained: Chapchoo_Conversations_RetainedInputs = try await api.inputs(
        query, metadata: headers, options: VerifiedConnection.deadline)
      var closed = Set(retained.closedIds)
      query.limit = 1
      for offset in stride(from: 25, to: known.count, by: 25) {
        try Task.checkCancellation()
        query.knownIds = Array(known.dropFirst(offset).prefix(25))
        let next: Chapchoo_Conversations_RetainedInputs = try await api.inputs(
          query, metadata: headers, options: VerifiedConnection.deadline)
        closed.formUnion(next.closedIds)
      }
      return try await withThrowingTaskGroup(of: PendingChatInput?.self) { group in
        for input in retained.inputs {
          guard input.hasAcceptance, !input.acceptance.requestID.isEmpty,
            !input.acceptance.id.isEmpty, input.acceptance.conversationID == scope.conversationID
          else { throw ClientFailure.invalidResponse }
          group.addTask {
            var status = Chapchoo_Conversations_OwnerInputStatus()
            if input.acceptance.hasExpiresAt {
              status.failed = input.failure != .unspecified
            } else {
              var result = Chapchoo_Conversations_OwnerInputResultRequest()
              result.agentID = scope.agentID
              result.conversationID = scope.conversationID
              result.requestID = input.acceptance.requestID
              status = try await api.inputResult(
                result, metadata: headers, options: VerifiedConnection.deadline)
            }
            var resume = false
            if !input.acceptance.hasExpiresAt && self.isMac
              && !status.failed && status.delivery.observation == nil
            {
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
              do {
                text = try await retainedText(input, scope: scope, api: api, headers: headers)
              } catch {
                guard input.acceptance.hasExpiresAt else { throw error }
                var query = Chapchoo_Conversations_OwnerInputAttemptRead()
                query.key.agentID = scope.agentID
                query.key.conversationID = scope.conversationID
                query.key.requestID = input.acceptance.requestID
                let attempt: Chapchoo_Conversations_OwnerInputAttempt =
                  try await api
                  .readInputAttempt(query, metadata: headers, options: VerifiedConnection.deadline)
                if attempt.disposition == .delivered || attempt.disposition == .closed {
                  return nil
                }
                throw error
              }
            }
            return PendingChatInput(
              text: text, attachments: input.attachments.map(\.displayName),
              receipt: input.acceptance, failed: status.failed, needsResume: resume,
              delivery: status.delivery.observation, uploadIDs: input.attachments.map(\.id),
              failure: input.failure
            )
          }
        }
        var values: [PendingChatInput] = []
        for try await value in group {
          if let value { values.append(value) }
        }
        return PendingPage(
          inputs: values.sorted { $0.receipt.acceptedAt < $1.receipt.acceptedAt },
          closed: closed)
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
  var uploadIDs: [String] = []
  var failure: Chapchoo_Conversations_InputAttemptFailure = .unspecified
  var key: InputAttemptKey { receipt.chatAttemptKey }
  var mayHaveBeenDelivered: Bool {
    if case .possibleForwarding = delivery { return failed }
    return false
  }
  var id: String { receipt.requestID }
}

extension Chapchoo_Conversations_InputAcceptance {
  var chatAttemptKey: InputAttemptKey {
    InputAttemptKey(
      conversationID: conversationID, requestID: requestID,
      snapshotID: target.snapshotID.isEmpty ? nil : target.snapshotID,
      operationID: id)
  }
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
