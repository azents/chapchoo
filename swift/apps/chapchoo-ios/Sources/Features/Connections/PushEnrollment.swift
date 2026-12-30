import CryptoKit
import Foundation
import GRPCCore

extension ActiveClient {
  func notificationTarget(_ target: VerifiedNotification) async throws -> (
    ClientAgent, ChatSnapshot, ChatMessagePage?
  ) {
    guard workspace.id == target.teamId else { throw ClientFailure.invalidResponse }
    let record = try await agent(id: target.agentId)
    let snapshot = try await chatSnapshot(record.agent)
    if snapshot.capture.conversationID.isEmpty { throw ClientFailure.unavailable }
    guard snapshot.capture.conversationID == target.conversationId else {
      throw ClientFailure.invalidResponse
    }
    if target.kind == .message {
      guard let order = target.receiptOrder, order > 0 else { throw ClientFailure.invalidResponse }
      let page = try await readMessages(
        agent: record.agent, conversationID: target.conversationId, after: order - 1)
      try target.verify(page)
      return (record.agent, snapshot, page)
    }
    return (record.agent, snapshot, nil)
  }

  private var notificationClient: Chapchoo_Conversations_NotificationClient {
    var client = Chapchoo_Conversations_NotificationClient()
    client.platform = .ios
    client.applicationID = Bundle.main.bundleIdentifier ?? ""
    client.providerEnvironment =
      Bundle.main.object(forInfoDictionaryKey: "ChapchooPushEnvironment") as? String ?? ""
    return client
  }

  func pushChoices() async throws -> [Chapchoo_Conversations_NotificationDeliveryChoice] {
    let descriptor = notificationClient
    return try await connection.call(credential) { rpc, headers in
      let response: Chapchoo_Conversations_NotificationDeliveryChoices =
        try await Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
        .listNotificationDeliveryChoices(
          descriptor, metadata: headers, options: VerifiedConnection.deadline)
      return response.choices.filter { $0.senderKey.count == 65 && !$0.id.isEmpty }
    }
  }

  func bindPush(
    _ choice: Chapchoo_Conversations_NotificationDeliveryChoice, installation: String,
    token: Data, recipientKey: Data, previous: Chapchoo_Conversations_NotificationRegistration?
  ) async throws -> Chapchoo_Conversations_NotificationRegistration {
    let descriptor = notificationClient
    let proof: Data
    switch choice.transport {
    case .apns:
      proof = Data(token.map { String(format: "%02x", $0) }.joined().utf8)
    case .forwarder:
      proof = try await ForwarderEnrollment.proof(
        choice: choice, client: descriptor, installation: installation, token: token,
        recipientKey: recipientKey)
    default:
      throw ClientFailure.invalidResponse
    }
    return try await connection.call(credential) { rpc, headers in
      var request = Chapchoo_Conversations_BindNotificationDestinationRequest()
      request.client = descriptor
      request.installationID = installation
      request.choiceID = choice.id
      request.recipientKey = recipientKey
      request.providerRegistration = proof
      if let previous { request.previous = previous }
      return try await Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
        .bindNotificationDestination(
          request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func removePush(_ registration: Chapchoo_Conversations_NotificationRegistration) async throws {
    try await connection.removePush(registration, credential: credential)
  }
}

extension VerifiedConnection {
  func removePush(
    _ registration: Chapchoo_Conversations_NotificationRegistration,
    credential: SessionCredential
  ) async throws {
    try await call(credential) { rpc, headers in
      _ = try await Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
        .removeNotificationDestination(
          registration, metadata: headers, options: VerifiedConnection.deadline)
    }
  }
}

private final class ForwarderEnrollment: NSObject, URLSessionTaskDelegate {
  private struct Request: Encodable {
    let choice: String
    let installation: String
    let topic: String
    let environment: String
    let token: String
    let recipient: String
  }

  private struct Receipt: Decodable { let grant: String }

  func urlSession(
    _ session: URLSession, task: URLSessionTask,
    willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
    completionHandler: @escaping @Sendable (URLRequest?) -> Void
  ) {
    completionHandler(nil)
  }

  static func proof(
    choice: Chapchoo_Conversations_NotificationDeliveryChoice,
    client: Chapchoo_Conversations_NotificationClient, installation: String, token: Data,
    recipientKey: Data
  ) async throws -> Data {
    guard var origin = URLComponents(string: choice.enrollmentOrigin),
      origin.scheme == "https", origin.host != nil, origin.user == nil, origin.password == nil,
      origin.query == nil, origin.fragment == nil, origin.path.isEmpty || origin.path == "/"
    else { throw ClientFailure.invalidResponse }
    origin.path = "/v1/push/enroll"
    guard let endpoint = origin.url else { throw ClientFailure.invalidResponse }
    var request = URLRequest(url: endpoint)
    request.httpMethod = "POST"
    request.timeoutInterval = 10
    request.setValue("application/json", forHTTPHeaderField: "Content-Type")
    let key = try P256.KeyAgreement.PublicKey(x963Representation: recipientKey)
    request.httpBody = try JSONEncoder().encode(
      Request(
        choice: choice.id, installation: installation, topic: client.applicationID,
        environment: client.providerEnvironment,
        token: token.map { String(format: "%02x", $0) }.joined(),
        recipient: PushRecipientKeys.identifier(for: key)))
    let session = URLSession(
      configuration: .ephemeral, delegate: ForwarderEnrollment(), delegateQueue: nil)
    defer { session.finishTasksAndInvalidate() }
    let (bytes, response) = try await session.bytes(for: request)
    guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw ClientFailure.unavailable }
    var body = Data()
    for try await byte in bytes {
      guard body.count < 4096 else { throw ClientFailure.invalidResponse }
      body.append(byte)
    }
    let result = try JSONDecoder().decode(Receipt.self, from: body)
    guard !result.grant.isEmpty else { throw ClientFailure.invalidResponse }
    return Data(result.grant.utf8)
  }
}
