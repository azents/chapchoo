import Foundation
import GRPCCore
import GRPCNIOTransportHTTP2TransportServices
import GRPCProtobuf
import NIOCore
import NIOPosix
import Observation
import SwiftProtobuf
import SwiftUI
import Testing

@testable import Chapchoo

@MainActor
@Test func connectionProgressFillsTheAvailableCanvas() {
  let size = CGSize(width: 402, height: 874)
  for name in [nil, "Mac mini"] {
    let view = ConnectionProgressView(serverName: name).environment(\.colorScheme, .dark)
    let host = UIHostingController(rootView: view)
    #expect(host.sizeThatFits(in: size) == size)
  }
}

private typealias Empty = Google_Protobuf_Empty

private actor ObservedRequests {
  private(set) var verification: [String] = []
  private(set) var login: [String] = []

  func verified(peer: String) { verification.append(peer) }
  func authenticated(peer: String) { login.append(peer) }
}

private struct ClientFixture: RegistrableRPCService {
  let fingerprint: Data
  let observed: ObservedRequests
  var chatFrames: [Chapchoo_Conversations_MessagePageFrame]?

  func registerMethods<Transport: GRPCCore.ServerTransport>(with router: inout RPCRouter<Transport>)
  {
    router.registerHandler(
      forMethod: Chapchoo_Accounts_Authentication.Method.Methods.descriptor,
      deserializer: ProtobufDeserializer<Empty>(),
      serializer: ProtobufSerializer<Chapchoo_Accounts_LoginMethods>()
    ) { _, _ in
      var output = Chapchoo_Accounts_LoginMethods()
      output.password = true
      return StreamingServerResponse(single: ServerResponse(message: output))
    }
    router.registerHandler(
      forMethod: Chapchoo_Accounts_TeamManagement.Method.ListTeams.descriptor,
      deserializer: ProtobufDeserializer<Empty>(),
      serializer: ProtobufSerializer<Chapchoo_Accounts_Teams>()
    ) { request, _ in
      guard request.metadata[stringValues: "authorization"].contains("Bearer fixture-session")
      else {
        throw Self.protectedRPC
      }
      var personal = Chapchoo_Accounts_Team()
      personal.id = "personal"
      personal.name = "Personal"
      personal.kind = .personal
      var shared = Chapchoo_Accounts_Team()
      shared.id = "team"
      shared.name = "Workspace"
      shared.kind = .collaborative
      var output = Chapchoo_Accounts_Teams()
      output.items = [personal, shared]
      return StreamingServerResponse(single: ServerResponse(message: output))
    }
    router.registerHandler(
      forMethod: Chapchoo_Accounts_Authentication.Method.Identity.descriptor,
      deserializer: ProtobufDeserializer<Empty>(),
      serializer: ProtobufSerializer<Chapchoo_Accounts_User>()
    ) { request, _ in
      guard request.metadata[stringValues: "authorization"].contains("Bearer fixture-session")
      else {
        throw Self.protectedRPC
      }
      var account = Chapchoo_Accounts_User()
      account.id = "account-fixture"
      account.email = "fixture@example.invalid"
      return StreamingServerResponse(single: ServerResponse(message: account))
    }
    router.registerHandler(
      forMethod: Chapchoo_Conversations_Conversations.Method.ReadMessagePage.descriptor,
      deserializer: ProtobufDeserializer<Chapchoo_Conversations_OwnerMessagesRequest>(),
      serializer: ProtobufSerializer<Chapchoo_Conversations_MessagePageFrame>()
    ) { stream, _ in
      guard stream.metadata[stringValues: "authorization"].contains("Bearer fixture-session"),
        let chatFrames
      else { throw Self.protectedRPC }
      let request = try await ServerRequest(stream: stream)
      #expect(request.message.scope.agentID == "agent-fixture")
      #expect(request.message.teamID == "team")
      guard (1...25).contains(request.message.limit) else {
        throw RPCError(code: .invalidArgument, message: "Invalid transcript page size")
      }
      return StreamingServerResponse(metadata: [:]) { writer in
        for frame in chatFrames { try await writer.write(frame) }
        return [:]
      }
    }
    router.registerHandler(
      forMethod: Chapchoo_Computers_Agents.Method.Get.descriptor,
      deserializer: ProtobufDeserializer<Chapchoo_Computers_AgentRequest>(),
      serializer: ProtobufSerializer<Chapchoo_Computers_Agent>()
    ) { stream, _ in
      guard stream.metadata[stringValues: "authorization"].contains("Bearer fixture-session")
      else { throw Self.protectedRPC }
      let request = try await ServerRequest(stream: stream)
      #expect(request.message.agentID == "agent-fixture")
      var agent = Chapchoo_Computers_Agent()
      agent.id = "agent-fixture"
      agent.name = "Agent"
      agent.teamID = "team"
      agent.computer.kind = .local
      return StreamingServerResponse(single: ServerResponse(message: agent))
    }
    router.registerHandler(
      forMethod: Chapchoo_Accounts_ClientInstallation.Method.GetFingerprint.descriptor,
      deserializer: ProtobufDeserializer<Empty>(),
      serializer: ProtobufSerializer<Chapchoo_Accounts_InstallationFingerprint>()
    ) { _, context in
      await observed.verified(peer: context.remotePeer)
      var output = Chapchoo_Accounts_InstallationFingerprint()
      output.fingerprint = fingerprint
      return StreamingServerResponse(single: ServerResponse(message: output))
    }
    router.registerHandler(
      forMethod: Chapchoo_Accounts_Authentication.Method.PasswordLogin.descriptor,
      deserializer: ProtobufDeserializer<Chapchoo_Accounts_PasswordLoginRequest>(),
      serializer: ProtobufSerializer<Chapchoo_Accounts_AuthSession>()
    ) { stream, context in
      let request = try await ServerRequest(stream: stream)
      #expect(request.message.email == "fixture@example.invalid")
      #expect(request.message.password == "synthetic")
      await observed.authenticated(peer: context.remotePeer)
      var session = Chapchoo_Accounts_AuthSession()
      session.user.id = "account-fixture"
      session.user.email = request.message.email
      session.token = "fixture-session"
      session.expiresAt = Google_Protobuf_Timestamp(date: Date().addingTimeInterval(600))
      return StreamingServerResponse(single: ServerResponse(message: session))
    }
  }

  private static var protectedRPC: RPCError {
    RPCError(
      code: .unauthenticated, message: "Authentication required",
      metadata: ["chapchoo-domain-reason": "DOMAIN_REASON_INVALID_SESSION"]
    )
  }
}

@Test(arguments: ["127.0.0.1", "::1", "192.168.5.1", "172.16.1.2", "10.51.3.2", "fc00::1"])
func admitsLocalPeers(numeric: String) throws {
  let peer = try NIOCore.SocketAddress(ipAddress: numeric, port: 50051)
  #expect(LocalPeerResolver.permits(peer))
}

@Test(arguments: ["1.1.1.1", "0.0.0.0", "::", "::ffff:8.8.8.8", "224.0.0.1", "2001:4860::1"])
func rejectsNonLocalPeers(numeric: String) throws {
  let peer = try NIOCore.SocketAddress(ipAddress: numeric, port: 50051)
  #expect(!LocalPeerResolver.permits(peer))
}

@Test func normalizesMountedServerAddress() throws {
  let server = try ServerAddress(" HTTPS://Chapchoo.Example.com:443/mounted/ ")
  #expect(server.url.absoluteString == "https://chapchoo.example.com/mounted")
  #expect(
    server.discoveryURL.absoluteString
      == "https://chapchoo.example.com/mounted/api/client/connection")
  #expect(throws: ClientFailure.self) { try ServerAddress("http://user@example.com") }
  #expect(throws: ClientFailure.self) { try ServerAddress("https://example.com/a//b") }
  #expect(throws: ClientFailure.self) { try ServerAddress("http://192.168.1.1/mount") }
}

@Test(arguments: [true, false])
func localFingerprintAndPasswordUseSamePeer(matches: Bool) async throws {
  let identity = Data(repeating: 1, count: 16)
  let observed = ObservedRequests()
  try await withGRPCServer(
    transport: .http2NIOTS(
      address: .ipv4(host: "127.0.0.1", port: 0), transportSecurity: .plaintext),
    services: [ClientFixture(fingerprint: identity, observed: observed)]
  ) { server in
    let listener = try await server.listeningAddress
    let port = try #require(listener?.ipv4?.port)
    let origin = try ServerAddress("http://127.0.0.1:\(port)")
    let expected = VerifiedServer(
      address: origin.url, clientOrigin: origin.url,
      fingerprint: Data(repeating: matches ? 1 : 2, count: 16)
    )
    if matches {
      let verified = try await VerifiedConnection.open(
        address: origin.url.absoluteString, expected: expected)
      let (account, _) = try await verified.connection.login(
        email: "fixture@example.invalid", password: "synthetic")
      #expect(account.id == "account-fixture")
      #expect(await observed.verification == observed.login)
      #expect(await observed.login.count == 1)
      await verified.connection.close()
      await #expect(throws: ClientFailure.self) {
        try await verified.connection.login(email: "fixture@example.invalid", password: "synthetic")
      }
    } else {
      await #expect(throws: ClientFailure.self) {
        try await VerifiedConnection.open(address: origin.url.absoluteString, expected: expected)
      }
      #expect(await observed.verification.count == 1)
      #expect(await observed.login.isEmpty)
    }
  }
}

@Test func peerShutdownClosesCredentialAdmission() async throws {
  let observed = ObservedRequests()
  let identity = Data(repeating: 1, count: 16)
  try await withGRPCServer(
    transport: .http2NIOTS(
      address: .ipv4(host: "127.0.0.1", port: 0), transportSecurity: .plaintext),
    services: [ClientFixture(fingerprint: identity, observed: observed)]
  ) { server in
    let listener = try await server.listeningAddress
    let port = try #require(listener?.ipv4?.port)
    let verified = try await VerifiedConnection.open(address: "http://127.0.0.1:\(port)")
    server.beginGracefulShutdown()
    try await withThrowingTaskGroup(of: Void.self) { group in
      group.addTask { await verified.connection.waitForLocalClosure() }
      group.addTask {
        try await Task.sleep(for: .seconds(5))
        Issue.record("The peer did not close credential admission")
      }
      try await group.next()
      group.cancelAll()
    }
    await #expect(throws: ClientFailure.self) {
      try await verified.connection.login(email: "fixture@example.invalid", password: "synthetic")
    }
    #expect(await observed.verification.count == 1)
    #expect(await observed.login.isEmpty)
    await verified.connection.close()
  }
}

@Test func cancellationBeforeHTTP2SettingsDiscardsTheConnection() async throws {
  let accepted = AsyncStream<Void>.makeStream()
  let disconnected = AsyncStream<Void>.makeStream()
  let listener = try await ServerBootstrap(group: .singletonMultiThreadedEventLoopGroup)
    .childChannelInitializer { channel in
      channel.closeFuture.whenComplete { _ in
        disconnected.continuation.yield(())
        disconnected.continuation.finish()
      }
      accepted.continuation.yield(())
      return channel.eventLoop.makeSucceededVoidFuture()
    }
    .bind(host: "127.0.0.1", port: 0).get()
  try await withThrowingTaskGroup(of: Void.self) { group in
    let port = try #require(listener.localAddress?.port)
    let opening = Task {
      try await VerifiedConnection.open(address: "http://127.0.0.1:\(port)")
    }
    defer {
      opening.cancel()
      accepted.continuation.finish()
    }
    group.addTask {
      for await _ in accepted.stream {
        opening.cancel()
        await #expect(throws: CancellationError.self) { try await opening.value }
        var closure = disconnected.stream.makeAsyncIterator()
        if await closure.next() == nil {
          Issue.record("The cancelled startup did not close the peer socket")
        }
        return
      }
    }
    group.addTask {
      try await Task.sleep(for: .seconds(5))
      Issue.record("The test did not reach a connected socket awaiting SETTINGS")
    }
    try await group.next()
    group.cancelAll()
  }
  try await listener.close()
}

@Test func acceptsDistinctHTTPSOriginAndRejectsDowngrade() throws {
  let descriptor = Data(
    """
    {"product":"chapchoo","version":1,"clientApiUrl":"https://api.example.invalid","controlApiUrl":"https://control.example.invalid"}
    """.utf8)
  let origin = try ServerDiscovery.validatedHTTPSOrigin(descriptorBody: descriptor)
  #expect(origin.url.absoluteString == "https://api.example.invalid")

  let plaintext = Data(
    """
    {"product":"chapchoo","version":1,"clientApiUrl":"http://127.0.0.1:50051"}
    """.utf8)
  #expect(throws: ClientFailure.self) {
    try ServerDiscovery.validatedHTTPSOrigin(descriptorBody: plaintext)
  }
}

@Test @MainActor func restoresSavedAccountAndWorkspaceThroughVerifiedServer() async throws {
  let testDomain = "chapchoo.tests.\(UUID())"
  let defaults = try #require(UserDefaults(suiteName: testDomain))
  defer { defaults.removePersistentDomain(forName: testDomain) }
  let storage = RegistryStorage(defaults: defaults)
  let keychain = SessionKeychain()
  let identity = Data(repeating: 1, count: 16)
  let observed = ObservedRequests()
  let completeBody = "First paragraph.\n" + String(repeating: "메시지🙂", count: 5000)
  try await withGRPCServer(
    transport: .http2NIOTS(
      address: .ipv4(host: "127.0.0.1", port: 0), transportSecurity: .plaintext),
    services: [
      ClientFixture(
        fingerprint: identity, observed: observed, chatFrames: messageFrames(for: completeBody))
    ]
  ) { server in
    let listener = try await server.listeningAddress
    let port = try #require(listener?.ipv4?.port)
    let address = try ServerAddress("http://127.0.0.1:\(port)")
    let destination = VerifiedServer(
      address: address.url, clientOrigin: address.url, fingerprint: identity)
    var fixture = Chapchoo_Accounts_AuthSession()
    fixture.user.id = "account-fixture"
    fixture.user.email = "fixture@example.invalid"
    fixture.token = "fixture-session"
    fixture.expiresAt = Google_Protobuf_Timestamp(date: Date().addingTimeInterval(600))
    let account = try ConnectedAccount(fixture.user)
    let scope = SessionScope(destination: destination, accountID: account.id)
    try keychain.save(SessionCredential(fixture), to: scope)
    try storage.write(
      ConnectionRegistry(
        servers: [
          SavedServer(
            destination: destination, name: "Local test", accounts: [account],
            selectedAccountID: account.id)
        ],
        selection: SavedSelection(
          scope: scope, workspaceID: "team", conversationAgentID: "agent-fixture")
      ))
    do {
      let model = ClientModel(storage: storage, keychain: keychain)
      model.start()
      let active = try await awaitRestoredWorkspace(model)
      #expect(active.account == account)
      #expect(active.workspace.id == "team")
      let saved = try #require(model.registry.selection?.conversationAgentID)
      let reader = WorkspaceAgentRead(active: active, session: model)
      await reader.restore(saved)
      guard case .found(let agent) = reader.restoration else {
        Issue.record("The verified session did not restore the selected Agent.")
        throw ClientFailure.unavailable
      }
      let page = try await active.readMessages(agent: agent)
      #expect(page.messages.first?.body == completeBody)
      #expect(page.messages.last?.attachments.first?.name == "example.png")
      #expect(await observed.login.isEmpty)
      #expect(await observed.verification.count == 1)
      await active.connection.close()
    } catch {
      try keychain.remove(scope)
      throw error
    }
    try keychain.remove(scope)
  }
}

private func awaitRestoredWorkspace(_ model: ClientModel) async throws -> ActiveClient {
  try await withThrowingTaskGroup(of: ActiveClient.self) { group in
    group.addTask {
      try await observeWorkspace(model)
    }
    group.addTask {
      try await Task.sleep(for: .seconds(10))
      throw ClientFailure.unavailable
    }
    defer { group.cancelAll() }
    return try #require(try await group.next())
  }
}

@MainActor private func observeWorkspace(_ model: ClientModel) async throws -> ActiveClient {
  let changes = AsyncStream<Void>.makeStream()
  defer { changes.continuation.finish() }
  var iterator = changes.stream.makeAsyncIterator()
  while !Task.isCancelled {
    let screen = withObservationTracking {
      model.screen
    } onChange: {
      changes.continuation.yield(())
    }
    switch screen {
    case .workspace(let active):
      return active
    case .changed, .unavailable, .signIn:
      throw ClientFailure.unavailable
    default:
      _ = await iterator.next()
    }
  }
  throw CancellationError()
}
