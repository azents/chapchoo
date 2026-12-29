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
