import Foundation
import GRPCCore
import SwiftProtobuf

struct ConnectedAccount: Codable, Hashable, Identifiable, Sendable {
  let id: String
  let email: String

  init(localID: String) {
    id = localID
    email = String(localized: "Local")
  }

  init(_ user: Chapchoo_Accounts_User) throws {
    guard !user.id.isEmpty, !user.email.isEmpty else { throw ClientFailure.invalidResponse }
    id = user.id
    email = user.email
  }
}

struct SessionCredential: Codable, Sendable {
  let token: String
  let expiresAt: Date

  var mac: MacAccess? = nil

  init(mac: MacAccess) {
    self.mac = mac
    token = ""
    expiresAt = .distantFuture
  }

  init(_ session: Chapchoo_Accounts_AuthSession) throws {
    guard !session.token.isEmpty, session.hasExpiresAt else { throw ClientFailure.invalidResponse }
    token = session.token
    expiresAt = session.expiresAt.date
  }
}

struct ClientWorkspace: Hashable, Identifiable, Sendable {
  let id: String
  let name: String
  let isPersonal: Bool

  init(localID: String) {
    id = localID
    name = String(localized: "Local")
    isPersonal = true
  }

  init(_ team: Chapchoo_Accounts_Team) throws {
    guard !team.id.isEmpty, !team.name.isEmpty else { throw ClientFailure.invalidResponse }
    id = team.id
    name = team.name
    isPersonal = team.kind == .personal
  }
}

actor VerifiedConnection {
  typealias RPC = GRPCClient<ServerTransport>

  private enum State {
    case verifying
    case admitted(VerifiedServer)
    case closed
  }

  private final class Channel: Sendable {
    let transport: ServerTransport
    let rpc: RPC
    let pipe: RelayPipe?
    let task: Task<Void, any Error>

    init(transport: ServerTransport, rpc supplied: RPC?, pipe: RelayPipe?) {
      self.pipe = pipe
      self.transport = transport
      let rpc = supplied ?? RPC(transport: transport)
      self.rpc = rpc
      task = Task { try await rpc.runConnections() }
    }

    func close() {
      pipe?.close()
      task.cancel()
    }

    deinit { close() }
  }

  private var channel: Channel
  private var rpc: RPC { channel.rpc }
  private var transport: ServerTransport { channel.transport }
  private var state = State.verifying
  private var localWorkspace: ClientWorkspace?

  init(transport: ServerTransport, rpc supplied: RPC? = nil, pipe: RelayPipe? = nil) {
    channel = Channel(transport: transport, rpc: supplied, pipe: pipe)
  }

  // Keep the workspace and presented sheets alive across carrier replacement.
  // Only a separately authenticated channel for this exact installation may move.
  func restoreMac(from replacement: VerifiedConnection) async throws {
    guard case .admitted(let destination) = state, destination.mac != nil,
      let workspace = localWorkspace, !transport.isOpen
    else { throw ClientFailure.unavailable }
    let next = try await replacement.takeChannel(for: destination, workspace: workspace)
    try Task.checkCancellation()
    guard case .admitted(destination) = state, !transport.isOpen, next.transport.isOpen else {
      throw ClientFailure.unavailable
    }
    channel.close()
    channel = next
  }

  private func takeChannel(for destination: VerifiedServer, workspace: ClientWorkspace) throws
    -> Channel
  {
    try requireAdmission()
    guard case .admitted(destination) = state, channel.pipe != nil, localWorkspace == workspace
    else {
      throw ClientFailure.serverChanged
    }
    state = .closed
    return channel
  }

  func admitMac(_ destination: VerifiedServer, team: String) {
    localWorkspace = ClientWorkspace(localID: team)
    state = .admitted(destination)
  }

  static func open(
    address: String, expected: VerifiedServer? = nil,
    discovery: ServerDiscovery = ServerDiscovery(),
    resolver: LocalPeerResolver = LocalPeerResolver()
  ) async throws -> (destination: VerifiedServer, connection: VerifiedConnection) {
    let server = try ServerAddress(address)
    let origin = try await discovery.origin(for: server)
    if let expected, expected.clientOrigin != origin.url { throw ClientFailure.serverChanged }
    let transport = try await ServerTransport.connect(to: origin, resolver: resolver)
    let connection = VerifiedConnection(transport: transport)
    do {
      let destination = try await connection.verify(
        server: server, origin: origin, expected: expected)
      return (destination, connection)
    } catch {
      await connection.close()
      try Task.checkCancellation()
      throw error
    }
  }

  private func verify(
    server: ServerAddress, origin: ServerAddress, expected: VerifiedServer?
  ) async throws -> VerifiedServer {
    let authentication = Chapchoo_Accounts_Authentication.Client(wrapping: rpc)
    let teams = Chapchoo_Accounts_TeamManagement.Client(wrapping: rpc)
    let conversations = Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
    let options = Self.deadline
    async let capabilities: Chapchoo_Accounts_LoginMethods = authentication.methods(
      .init(), options: options)
    async let workspaceProtected = Self.isProtected {
      let _: Chapchoo_Accounts_Teams = try await teams.listTeams(.init(), options: options)
    }
    async let historyProtected = Self.isProtected {
      try await conversations.readMessagePage(.init(), options: options) { response in
        for try await _ in response.messages { break }
      }
    }
    let (methods, workspace, history) = try await (
      capabilities, workspaceProtected, historyProtected
    )
    guard methods.password, workspace, history else { throw ClientFailure.incompatible }

    let fingerprint: Data?
    if origin.isLocalHTTP {
      let installation = Chapchoo_Accounts_ClientInstallation.Client(wrapping: rpc)
      let response: Chapchoo_Accounts_InstallationFingerprint =
        try await installation.getFingerprint(.init(), options: options)
      guard response.fingerprint.count == 16 else { throw ClientFailure.incompatible }
      fingerprint = response.fingerprint
    } else {
      fingerprint = nil
    }
    let verified = VerifiedServer(
      address: server.url, clientOrigin: origin.url, fingerprint: fingerprint)
    if let expected, verified != expected { throw ClientFailure.serverChanged }
    try Task.checkCancellation()
    guard case .verifying = state, transport.isOpen else { throw ClientFailure.unavailable }
    state = .admitted(verified)
    return verified
  }

  var needsNewTransport: Bool { !transport.isOpen }

  func waitForLocalClosure() async {
    if case .local(_, let admission) = transport { await admission.waitForClosure() }
  }

  func close() {
    state = .closed
    channel.close()
  }

  func login(email: String, password: String) async throws -> (ConnectedAccount, SessionCredential)
  {
    try requireAdmission()
    var request = Chapchoo_Accounts_PasswordLoginRequest()
    request.email = email
    request.password = password
    let authentication = Chapchoo_Accounts_Authentication.Client(wrapping: rpc)
    do {
      let session: Chapchoo_Accounts_AuthSession = try await authentication.passwordLogin(
        request, options: Self.deadline
      )
      return try (ConnectedAccount(session.user), SessionCredential(session))
    } catch let error as RPCError where error.code == .unauthenticated {
      throw ClientFailure.invalidCredentials
    }
  }

  func renew(_ credential: SessionCredential) async throws -> (ConnectedAccount, SessionCredential)
  {
    try requireAdmission()
    var request = Chapchoo_Accounts_RenewRequest()
    request.token = credential.token
    let authentication = Chapchoo_Accounts_Authentication.Client(wrapping: rpc)
    do {
      let session: Chapchoo_Accounts_AuthSession = try await authentication.renew(
        request, options: Self.deadline)
      return try (ConnectedAccount(session.user), SessionCredential(session))
    } catch let error as RPCError where Self.isInvalidSession(error) {
      throw ClientFailure.sessionExpired
    }
  }

  func identity(_ credential: SessionCredential) async throws -> ConnectedAccount {
    try await call(credential) { client, metadata in
      let result: Chapchoo_Accounts_User = try await Chapchoo_Accounts_Authentication.Client(
        wrapping: client
      )
      .identity(.init(), metadata: metadata, options: Self.deadline)
      return try ConnectedAccount(result)
    }
  }

  func workspaces(_ credential: SessionCredential) async throws -> [ClientWorkspace] {
    if let localWorkspace {
      try requireAdmission()
      return [localWorkspace]
    }
    return try await call(credential) { client, metadata in
      let result: Chapchoo_Accounts_Teams = try await Chapchoo_Accounts_TeamManagement.Client(
        wrapping: client
      )
      .listTeams(.init(), metadata: metadata, options: Self.deadline)
      return try result.items.map(ClientWorkspace.init)
    }
  }

  func logout(_ credential: SessionCredential) async throws {
    try await call(credential) { client, metadata in
      let _: Google_Protobuf_Empty = try await Chapchoo_Accounts_Authentication.Client(
        wrapping: client
      )
      .logout(.init(), metadata: metadata, options: Self.deadline)
    }
  }

  func call<Result: Sendable>(
    _ credential: SessionCredential,
    _ body: @Sendable (RPC, Metadata) async throws -> Result
  ) async throws -> Result {
    try requireAdmission()
    if case .admitted(let destination) = state, let registration = destination.mac {
      guard registration == credential.mac?.registration, channel.pipe != nil else {
        throw ClientFailure.unavailable
      }
      return try await body(rpc, [:])
    }
    guard credential.mac == nil else { throw ClientFailure.unavailable }
    do {
      return try await body(rpc, ["authorization": "Bearer \(credential.token)"])
    } catch let error as RPCError where Self.isInvalidSession(error) {
      throw ClientFailure.sessionExpired
    }
  }

  private func requireAdmission() throws {
    try Task.checkCancellation()
    guard case .admitted = state, transport.isOpen else { throw ClientFailure.unavailable }
  }

  static var deadline: CallOptions {
    var value = CallOptions.defaults
    value.timeout = .seconds(5)
    return value
  }

  private static func isProtected(_ call: @Sendable () async throws -> Void) async throws -> Bool {
    do {
      try await call()
      return false
    } catch let error as RPCError {
      return isInvalidSession(error)
    }
  }

  private static func isInvalidSession(_ error: RPCError) -> Bool {
    error.code == .unauthenticated
      && error.metadata[stringValues: "chapchoo-domain-reason"].contains(
        "DOMAIN_REASON_INVALID_SESSION")
  }
}
