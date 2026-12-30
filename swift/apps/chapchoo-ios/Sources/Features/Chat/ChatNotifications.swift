import Foundation
import GRPCCore

typealias AgentNotificationState = Chapchoo_Conversations_AgentNotificationState

@MainActor
func retryNotificationRequest<Result>(
  wait: @MainActor (Duration) async throws -> Void = { try await Task.sleep(for: $0) },
  _ request: @MainActor () async throws -> Result
) async throws -> Result {
  for delay in [500, 1_500, 3_000] {
    do {
      return try await request()
    } catch  where ClientModel.canReconnect(error) || uncertainClientResult(error) {
      try await wait(.milliseconds(delay))
    }
  }
  return try await request()
}

extension ActiveClient {
  func notificationState(
    agentID: String? = nil, inWorkspace: Bool = true, after: String? = nil,
    limit: UInt32 = 100
  ) async throws -> Chapchoo_Conversations_NotificationStatePage {
    var request = Chapchoo_Conversations_NotificationStateRequest()
    if inWorkspace { request.teamID = workspace.id }
    if let agentID { request.agentID = agentID }
    if let after { request.afterAgentID = after }
    request.limit = limit
    return try await connection.readNotificationState(request, credential: credential)
  }

  func readPosition(
    agentID: String, conversationID: String, first: ChatMessage, last: ChatMessage,
    advances: Bool
  ) async throws -> AgentNotificationState {
    try await connection.call(credential) { rpc, headers in
      var request = Chapchoo_Conversations_AdvanceReadPositionRequest()
      request.scope.agentID = agentID
      request.scope.conversationID = conversationID
      request.visible.first = first.receiptPosition
      request.visible.last = last.receiptPosition
      if advances { request.through = last.receiptPosition }
      return try await Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
        .advanceReadPosition(request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func muteNotifications(agentID: String, muted: Bool) async throws -> AgentNotificationState {
    try await connection.call(credential) { rpc, headers in
      var request = Chapchoo_Conversations_SetAgentMuteRequest()
      request.agentID = agentID
      request.muted = muted
      return try await Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
        .setAgentMute(request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }
}

extension VerifiedConnection {
  func readNotificationState(
    _ request: Chapchoo_Conversations_NotificationStateRequest, credential: SessionCredential
  ) async throws -> Chapchoo_Conversations_NotificationStatePage {
    try await call(credential) { rpc, headers in
      try await Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
        .readNotificationState(request, metadata: headers, options: Self.deadline)
    }
  }
}

extension ChatMessage {
  fileprivate var receiptPosition: Chapchoo_Conversations_ReceiptPosition {
    var position = Chapchoo_Conversations_ReceiptPosition()
    position.receiptID = id
    position.order = order
    return position
  }
}

struct OpenedNotification: Identifiable {
  let id: UUID
  let target: VerifiedNotification
  let page: ChatMessagePage?
}

extension VerifiedNotification {
  func verify(_ page: ChatMessagePage) throws {
    guard page.conversationID == conversationId, let order = receiptOrder else {
      throw ClientFailure.invalidResponse
    }
    // A replica behind the notification cannot establish that the message is gone.
    guard page.head >= order else { throw ClientFailure.unavailable }
    guard page.messages.first?.order == order, page.messages.first?.id == sourceId else {
      throw ClientFailure.invalidResponse
    }
  }
}

@MainActor
func loadNotification<Result>(
  connected: @MainActor () -> Bool,
  wait: @MainActor (Duration) async throws -> Void = { try await Task.sleep(for: $0) },
  request: @MainActor () async throws -> Result
) async throws -> Result {
  try await retryNotificationRequest(wait: wait) {
    try Task.checkCancellation()
    guard connected() else { throw ClientFailure.unavailable }
    return try await request()
  }
}

extension ChatReadState {
  /// Keep the visible history when the notification follows the current tail.
  mutating func applyNotificationPage(_ page: ChatMessagePage) {
    guard let first = page.messages.first else { return }
    if conversationID == page.conversationID, let last = messages.last,
      last.order == first.order - 1
    {
      messages.append(contentsOf: page.messages)
    } else {
      messages = page.messages
    }
    conversationID = page.conversationID
    loaded = true
    reconcileMessages()
  }
}
