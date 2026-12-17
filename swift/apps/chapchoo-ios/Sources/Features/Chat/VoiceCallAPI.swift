import Foundation
import GRPCCore

struct VoiceCallTransport: Sendable {
  var lease:
    @Sendable (Chapchoo_Conversations_OwnerCallLeaseRequest.OneOf_Action) async throws ->
      Chapchoo_Conversations_OwnerCallLeaseResult
  var exchange: @Sendable (_ offer: String, _ callID: String) async throws -> String
  var isRetired: @Sendable (_ callID: String) async throws -> Bool
}

struct VoiceCallScope: Sendable {
  let agentID: String
  let conversationID: String
  let tabID: String

  func transport(on active: ActiveClient) -> VoiceCallTransport {
    VoiceCallTransport(
      lease: { try await lease($0, on: active) },
      exchange: { try await exchange($0, callID: $1, on: active) },
      isRetired: { try await isRetired($0, on: active) })
  }

  private func lease(
    _ action: Chapchoo_Conversations_OwnerCallLeaseRequest.OneOf_Action,
    on active: ActiveClient
  ) async throws -> Chapchoo_Conversations_OwnerCallLeaseResult {
    var request = Chapchoo_Conversations_OwnerCallLeaseRequest()
    request.agentID = agentID
    request.conversationID = conversationID
    request.tabID = tabID
    request.action = action
    let input = request
    return try await active.connection.call(active.credential) { rpc, headers in
      try await Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
        .callLease(input, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  private func exchange(_ offer: String, callID: String, on active: ActiveClient) async throws
    -> String
  {
    var request = Chapchoo_Conversations_OwnerCallOffer()
    request.agentID = agentID
    request.conversationID = conversationID
    request.tabID = tabID
    request.callID = callID
    request.sdp = offer
    let input = request
    let answer: Chapchoo_Conversations_OwnerCallAnswer =
      try await active.connection.call(active.credential) { rpc, headers in
        var options = VerifiedConnection.deadline
        options.timeout = .seconds(12)
        return try await Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
          .exchangeCallOffer(input, metadata: headers, options: options)
      }
    if answer.adapterUnsupported { throw VoiceCallFailure.unsupported }
    guard !answer.sdp.isEmpty else { throw VoiceCallFailure.connection }
    return answer.sdp
  }

  private func isRetired(_ callID: String, on active: ActiveClient) async throws -> Bool {
    var request = Chapchoo_Conversations_CallCaptionRead()
    request.agentID = agentID
    request.conversationID = conversationID
    request.tabID = tabID
    request.callID = callID
    let input = request
    return try await active.connection.call(active.credential) { rpc, headers in
      let result: Chapchoo_Conversations_CallCaptionBatch =
        try await Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
        .readCallCaptions(input, metadata: headers, options: VerifiedConnection.deadline)
      return result.callRetired
    }
  }
}
