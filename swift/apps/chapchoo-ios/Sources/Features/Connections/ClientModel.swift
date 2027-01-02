import Foundation
import GRPCCore
import OSLog
import Observation
import UserNotifications

struct ClientAgent: Identifiable, Hashable, Sendable {
  let id: String
  let name: String
  let handle: String
  let mascot: String
  let imageID: String
  let palette: String
  let computer: Chapchoo_Computers_Computer?

  init(_ agent: Chapchoo_Computers_Agent) throws {
    guard !agent.id.isEmpty, !agent.name.isEmpty else { throw ClientFailure.invalidResponse }
    id = agent.id
    name = agent.name
    handle = agent.handle
    mascot = agent.profileImageAssetKey
    imageID = agent.profileImageID
    palette = agent.paletteKey
    computer = agent.hasComputer ? agent.computer : nil
  }
}

struct ActiveClient: Sendable {
  let changes: AccountChanges
  let scope: SessionScope
  let account: ConnectedAccount
  let workspaces: [ClientWorkspace]
  let workspace: ClientWorkspace
  let connection: VerifiedConnection
  let credential: SessionCredential

  var isMac: Bool { scope.destination.mac != nil }

  func prepareMacAgent(_ agent: ClientAgent) async throws {
    guard isMac else { return }
    let team = workspace.id
    try await connection.call(credential) { rpc, headers in
      var request = Chapchoo_Computers_AgentRequest()
      request.agentID = agent.id
      let result: Chapchoo_Computers_Agent = try await Chapchoo_Computers_LocalAgents.Client(
        wrapping: rpc
      )
      .prepare(request, metadata: headers, options: VerifiedConnection.deadline)
      guard result.id == agent.id, result.teamID == team else {
        throw ClientFailure.invalidResponse
      }
    }
  }

  func agents() async throws -> [ClientAgent] {
    let workspaceID = workspace.id
    return try await connection.call(credential) { rpc, metadata in
      let service = Chapchoo_Computers_Agents.Client(wrapping: rpc)
      var request = Chapchoo_Computers_AgentListRequest()
      request.teamID = workspaceID
      request.page = agentCatalogPage(after: nil)
      var agents: [ClientAgent] = []
      var cursors = Set<String>()
      while true {
        let page: Chapchoo_Computers_AgentList =
          if self.isMac {
            try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).list(
              request, metadata: metadata, options: VerifiedConnection.deadline)
          } else {
            try await service.list(
              request, metadata: metadata, options: VerifiedConnection.deadline
            )
          }
        guard page.items.allSatisfy({ $0.teamID == workspaceID }) else {
          throw ClientFailure.invalidResponse
        }
        agents.append(contentsOf: try page.items.map(ClientAgent.init))
        guard page.hasNextAfter else { return agents }
        guard !page.nextAfter.isEmpty, cursors.insert(page.nextAfter).inserted
        else { throw ClientFailure.invalidResponse }
        request.page.after = page.nextAfter
      }
    }
  }
}

@MainActor
@Observable
final class ClientModel {
  struct SignIn {
    let destination: VerifiedServer
    let connection: VerifiedConnection
    let expectedAccount: ConnectedAccount?
  }

  struct ConnectionAttempt {
    var retryDelay: Int? = 1
    let server: SavedServer
    let account: ConnectedAccount?
  }

  enum Screen {
    case launching
    case addServer
    case serverList
    case loading(ConnectionAttempt)
    case signIn(SignIn)
    case workspace(ActiveClient)
    case unavailable(ConnectionAttempt?, String)
    case changed(SavedServer)
  }

  private(set) var registry = ConnectionRegistry()
  private(set) var screen = Screen.launching
  private(set) var isWorking = false
  private(set) var notice: String?
  private(set) var unreadTotals: [SessionScope: Int64] = [:]
  private var badgeUpdate: Task<Void, Never>?

  let reads = ClientReadStore()
  let creations = PendingAgentCreations()
  private let storage: RegistryStorage
  private let keychain: SessionKeychain
  var retireNotifications: ((SessionScope) throws -> Void)?
  var notificationRegistration:
    ((SessionScope) -> Chapchoo_Conversations_NotificationRegistration?)?
  private var operation: Task<Void, Never>?
  private var operationID = UUID()
  private var macRetryActive = false
  private var macRetry: Task<Void, Never>?
  private let connectMac: @Sendable (ServerAddress, MacAccess, String) async throws -> MacLogin
  private let retryWait: @Sendable (Duration) async throws -> Void
  private static let logger = Logger(subsystem: "com.chapchoo.ios", category: "MacConnection")

  init(
    storage: RegistryStorage = RegistryStorage(), keychain: SessionKeychain = SessionKeychain(),
    connectMac: @escaping @Sendable (ServerAddress, MacAccess, String) async throws -> MacLogin =
      VerifiedConnection.connectMac,
    retryWait: @escaping @Sendable (Duration) async throws -> Void = {
      try await Task.sleep(for: $0)
    }
  ) {
    self.connectMac = connectMac
    self.retryWait = retryWait
    self.storage = storage
    self.keychain = keychain
  }

  func start() {
    guard case .launching = screen else { return }
    do {
      registry = try storage.read()
      if let selection = registry.selection,
        let server = registry.servers.first(where: { $0.destination == selection.scope.destination }
        ),
        let account = server.accounts.first(where: { $0.id == selection.scope.accountID })
      {
        select(server, account: account)
      } else {
        screen = registry.servers.isEmpty ? .addServer : .serverList
      }
    } catch {
      screen = .unavailable(nil, String(localized: "The saved server list could not be read."))
    }
  }

  func showAddServer() {
    navigate(to: .addServer)
  }

  func showServers() {
    navigate(to: registry.servers.isEmpty ? .addServer : .serverList)
  }

  func pairMac(
    request: MacPairingRequest, phone: String,
    pending: @Sendable (PendingMac) async -> Void,
    display: @Sendable (PairingComparison) async -> Void
  ) async throws {
    let login: MacLogin
    switch request {
    case .verify(let retry):
      // The one-time invitation can expire after approval. Only the pinned
      // installation and fresh proof for the retained registration matter now.
      login = try await retry.verify()
    case .invitation(let code):
      let invitation = try MacInvitation(code: code)
      let existing = registry.servers.first {
        $0.destination.mac?.installation == invitation.message.installation
      }
      let prior = try existing.flatMap { server -> MacAccess? in
        guard let account = server.accounts.first else { throw ClientFailure.invalidResponse }
        let scope = SessionScope(destination: server.destination, accountID: account.id)
        return try keychain.load(scope)?.mac
      }
      login = try await VerifiedConnection.pair(
        invite: invitation, phone: phone, existingDevice: prior?.device, pending: pending,
        display: display)
    }
    do {
      try Task.checkCancellation()
      guard case .addServer = screen else { throw CancellationError() }
      let server = login.server
      let scope = SessionScope(destination: server.destination, accountID: login.account.id)
      let existing = registry.servers.first { $0.id == server.id }
      if let existing, existing.accounts.first?.id != login.account.id {
        throw ClientFailure.serverChanged
      }
      try keychain.save(login.credential, to: scope)
      var next = registry
      next.update(server)
      next.selection = nil
      try persist(next)
      if let existing, existing.destination != scope.destination {
        _ = try detachAccounts(existing.accounts, from: existing)
      }
      try await showWorkspace(
        login.connection, scope: scope, account: login.account, credential: login.credential)
    } catch {
      await login.connection.close()
      throw error
    }
  }

  private func openMac(_ scope: SessionScope, name: String, credential: SessionCredential? = nil)
    async throws -> MacLogin
  {
    guard let access = try (credential ?? keychain.load(scope))?.mac,
      access.registration == scope.destination.mac
    else {
      throw PairingFailure.missingAccess
    }
    let origin = try ServerAddress(scope.destination.clientOrigin.absoluteString, originOnly: true)
    let login = try await connectMac(origin, access, name)
    guard login.server.destination == scope.destination, login.account.id == scope.accountID else {
      await login.connection.close()
      throw ClientFailure.serverChanged
    }
    return login
  }

  private func macRemoved(_ server: SavedServer) {
    guard registry.servers.contains(where: { $0.destination == server.destination }) else { return }
    remove(server)
    notice = PairingFailure.removed.errorDescription
  }

  func verify(_ input: String) {
    run { [self] in
      let address = try ServerAddress(input)
      if let saved = registry.servers.first(where: { $0.id == address.url }) {
        select(saved)
        return
      }
      let verified = try await VerifiedConnection.open(address: input)
      try Task.checkCancellation()
      screen = .signIn(
        SignIn(
          destination: verified.destination, connection: verified.connection, expectedAccount: nil
        ))
    }
  }

  func select(_ server: SavedServer, account: ConnectedAccount? = nil, addAccount: Bool = false) {
    let selected =
      account ?? server.accounts.first(where: { $0.id == server.selectedAccountID })
      ?? server.accounts.first
    connect(ConnectionAttempt(server: server, account: addAccount ? nil : selected))
  }

  func setMacRetryActive(_ active: Bool) {
    guard active != macRetryActive else { return }
    macRetryActive = active
    scheduleMacRetry()
  }

  // A fast failure can replace the loading screen before SwiftUI renders it.
  // Each failure schedules its own retry, even if the same view stays mounted.
  private func scheduleMacRetry() {
    macRetry?.cancel()
    macRetry = nil
    guard macRetryActive, case .unavailable(let attempt?, _) = screen,
      attempt.server.isMac, attempt.account != nil, let delay = attempt.retryDelay
    else { return }
    macRetry = Task { [weak self, retryWait] in
      do { try await retryWait(.seconds(delay)) } catch { return }
      guard !Task.isCancelled, let self else { return }
      var next = attempt
      next.retryDelay = min(30, delay * 2)
      self.connect(next)
    }
  }

  func retry(_ attempt: ConnectionAttempt) {
    connect(ConnectionAttempt(server: attempt.server, account: attempt.account))
  }

  private func connect(_ attempt: ConnectionAttempt) {
    let server = attempt.server
    navigate(to: .loading(attempt))
    run { [self] in
      do {
        if server.isMac {
          guard let account = attempt.account else { throw PairingFailure.missingAccess }
          let scope = SessionScope(destination: server.destination, accountID: account.id)
          let login = try await openMac(scope, name: server.name)
          try Task.checkCancellation()
          try await showWorkspace(
            login.connection, scope: scope, account: login.account, credential: login.credential)
          return
        }
        let verified = try await VerifiedConnection.open(
          address: server.id.absoluteString, expected: server.destination
        )
        try Task.checkCancellation()
        guard let desiredAccount = attempt.account else {
          screen = .signIn(
            SignIn(
              destination: server.destination, connection: verified.connection, expectedAccount: nil
            ))
          return
        }
        let scope = SessionScope(destination: server.destination, accountID: desiredAccount.id)
        guard let credential = try keychain.load(scope) else {
          screen = .signIn(
            SignIn(
              destination: server.destination, connection: verified.connection,
              expectedAccount: desiredAccount
            ))
          return
        }
        try await restore(
          verified.connection, scope: scope, account: desiredAccount, credential: credential)
      } catch PairingFailure.removed {
        try Task.checkCancellation()
        macRemoved(server)
      } catch ClientFailure.serverChanged {
        try Task.checkCancellation()
        screen = .changed(server)
      } catch {
        try Task.checkCancellation()
        guard server.isMac else {
          if error is CancellationError { throw error }
          screen = .unavailable(attempt, Self.message(error))
          return
        }
        var failed = attempt
        if let failure = error as? PairingFailure,
          failure == .missingAccess || failure == .damagedKey
        {
          failed.retryDelay = nil
        }
        let reason = (error as? PairingFailure)?.rawValue ?? String(describing: type(of: error))
        Self.logger.error("Saved Mac connection failed (\(reason, privacy: .public))")
        screen = .unavailable(failed, Self.message(error))
        scheduleMacRetry()
      }
    }
  }

  private func restore(
    _ connection: VerifiedConnection, scope: SessionScope, account: ConnectedAccount,
    credential: SessionCredential
  ) async throws {
    do {
      var current = credential
      let identity: ConnectedAccount
      if current.expiresAt.timeIntervalSinceNow < 300 {
        let refreshed = try await connection.renew(current)
        identity = refreshed.0
        current = refreshed.1
      } else {
        identity = try await connection.identity(current)
      }
      guard identity.id == account.id else { throw ClientFailure.invalidResponse }
      try Task.checkCancellation()
      try keychain.save(current, to: scope)
      try await showWorkspace(connection, scope: scope, account: identity, credential: current)
    } catch ClientFailure.sessionExpired {
      try Task.checkCancellation()
      screen = .signIn(
        SignIn(
          destination: scope.destination, connection: connection, expectedAccount: account
        ))
    }
  }

  func signIn(_ target: SignIn, email: String, password: String) {
    run { [self] in
      let account: ConnectedAccount
      let credential: SessionCredential
      do {
        (account, credential) = try await target.connection.login(email: email, password: password)
      } catch let failure where Self.canReconnect(failure) {
        try Task.checkCancellation()
        await refreshSignIn(target)
        return
      }
      if let expected = target.expectedAccount, expected.id != account.id {
        try await target.connection.logout(credential)
        throw ClientFailure.invalidCredentials
      }
      try Task.checkCancellation()
      let scope = SessionScope(destination: target.destination, accountID: account.id)
      try keychain.save(credential, to: scope)
      try saveAccount(account, scope: scope)
      do {
        try await showWorkspace(
          target.connection, scope: scope, account: account, credential: credential)
      } catch is CancellationError {
        throw CancellationError()
      } catch {
        try Task.checkCancellation()
        if let saved = registry.servers.first(where: { $0.destination == scope.destination }) {
          screen = .unavailable(
            ConnectionAttempt(server: saved, account: account), Self.message(error))
        } else {
          throw error
        }
      }
    }
  }

  private func refreshSignIn(_ target: SignIn) async {
    let address = target.destination.address
    let saved =
      registry.servers.first(where: { $0.destination == target.destination })
      ?? SavedServer(
        destination: target.destination, name: address.host() ?? address.absoluteString,
        accounts: [], selectedAccountID: nil)
    let attempt = ConnectionAttempt(server: saved, account: target.expectedAccount)
    do {
      await target.connection.close()
      let replacement = try await VerifiedConnection.open(
        address: address.absoluteString, expected: target.destination)
      try Task.checkCancellation()
      screen = .signIn(
        SignIn(
          destination: target.destination, connection: replacement.connection,
          expectedAccount: target.expectedAccount))
      notice = String(localized: "The connection was restored. Enter your password again.")
    } catch ClientFailure.serverChanged {
      if !Task.isCancelled { screen = .changed(saved) }
    } catch {
      if !Task.isCancelled { screen = .unavailable(attempt, Self.message(error)) }
    }
  }

  static func canReconnect(_ error: any Error) -> Bool {
    if case ClientFailure.unavailable = error { return true }
    if let rpc = error as? RPCError {
      return rpc.code == .unavailable || rpc.code == .failedPrecondition
        || rpc.code == .deadlineExceeded
    }
    return false
  }

  private func saveAccount(_ account: ConnectedAccount, scope: SessionScope) throws {
    var server =
      registry.servers.first(where: { $0.destination == scope.destination })
      ?? SavedServer(
        destination: scope.destination,
        name: scope.destination.address.host() ?? scope.destination.address.absoluteString,
        accounts: [], selectedAccountID: nil
      )
    server.accounts.removeAll { $0.id == account.id }
    server.accounts.append(account)
    server.selectedAccountID = account.id
    var next = registry
    next.update(server)
    if next.selection?.scope != scope { next.selection = SavedSelection(scope: scope) }
    try persist(next)
  }

  private func showWorkspace(
    _ connection: VerifiedConnection, scope: SessionScope, account: ConnectedAccount,
    credential: SessionCredential
  ) async throws {
    let workspaces = try await connection.workspaces(credential)
    try Task.checkCancellation()
    let previous = registry.selection?.scope == scope ? registry.selection : nil
    guard
      let workspace = workspaces.first(where: { $0.id == previous?.workspaceID })
        ?? workspaces.first(where: \.isPersonal)
        ?? workspaces.first
    else { throw ClientFailure.invalidResponse }
    var next = registry
    if var server = next.servers.first(where: { $0.destination == scope.destination }) {
      server.selectedAccountID = account.id
      next.update(server)
    }
    next.selection = SavedSelection(
      scope: scope, workspaceID: workspace.id,
      conversationAgentID: workspace.id == previous?.workspaceID
        ? previous?.conversationAgentID : nil
    )
    try persist(next)
    screen = .workspace(
      ActiveClient(
        changes: AccountChanges(), scope: scope, account: account, workspaces: workspaces,
        workspace: workspace,
        connection: connection, credential: credential
      ))
  }

  func refreshMembership(_ active: ActiveClient) async {
    for await _ in active.changes.updates(.membership, initial: active.changes.connected) {
      do {
        let workspaces = try await active.connection.workspaces(active.credential)
        try Task.checkCancellation()
        guard isCurrent(active), case .workspace(let previous) = screen else { return }
        guard let workspace = workspaces.first(where: { $0.id == active.workspace.id }) else {
          reconnect(active)
          return
        }
        if previous.workspaces != workspaces {
          screen = .workspace(
            ActiveClient(
              changes: active.changes, scope: active.scope, account: active.account,
              workspaces: workspaces, workspace: workspace, connection: active.connection,
              credential: active.credential))
        }
      } catch ClientFailure.sessionExpired {
        if !Task.isCancelled { reauthenticate(active) }
        return
      } catch {
        if !Task.isCancelled && isCurrent(active) { notice = Self.message(error) }
      }
    }
  }

  func isCurrent(_ active: ActiveClient) -> Bool {
    guard case .workspace(let current) = screen else { return false }
    return current.connection === active.connection && current.changes === active.changes
  }

  func rememberChat(_ agentID: String?, in active: ActiveClient) {
    guard case .workspace(let current) = screen, current.connection === active.connection,
      current.changes === active.changes, registry.selection?.scope == active.scope
    else { return }
    performLocal {
      var next = registry
      next.selection?.conversationAgentID = agentID
      try persist(next)
    }
  }

  func selectWorkspace(_ workspace: ClientWorkspace, in active: ActiveClient) {
    guard active.workspaces.contains(workspace) else { return }
    performLocal {
      var next = registry
      next.selection = SavedSelection(scope: active.scope, workspaceID: workspace.id)
      try persist(next)
      screen = .workspace(
        ActiveClient(
          changes: AccountChanges(), scope: active.scope, account: active.account,
          workspaces: active.workspaces,
          workspace: workspace,
          connection: active.connection, credential: active.credential
        ))
    }
  }

  // A local HTTP transport admits exactly one verified socket. Never send a
  // credential on its replacement until discovery and the saved pin agree.
  func replaceClosedTransport(_ active: ActiveClient) async throws {
    let destination = active.scope.destination
    if destination.mac != nil {
      guard let server = registry.servers.first(where: { $0.destination == destination }) else {
        throw CancellationError()
      }
      do {
        let login = try await openMac(active.scope, name: server.name)
        guard isCurrent(active), !Task.isCancelled else {
          await login.connection.close()
          throw CancellationError()
        }
        try await active.connection.restoreMac(from: login.connection)
      } catch PairingFailure.removed {
        guard isCurrent(active), !Task.isCancelled else { throw CancellationError() }
        macRemoved(server)
      }
      return
    }
    let verified = try await VerifiedConnection.open(
      address: destination.address.absoluteString, expected: destination)
    do {
      try Task.checkCancellation()
      guard isCurrent(active) else { throw CancellationError() }
      try await showWorkspace(
        verified.connection, scope: active.scope, account: active.account,
        credential: active.credential)
      await active.connection.close()
    } catch {
      await verified.connection.close()
      throw error
    }
  }

  func reconnect(_ active: ActiveClient) {
    guard case .workspace(let current) = screen, current.connection === active.connection,
      current.changes === active.changes,
      let server = registry.servers.first(where: { $0.destination == active.scope.destination })
    else { return }
    select(server, account: active.account)
  }

  func reauthenticate(_ active: ActiveClient) {
    guard case .workspace(let current) = screen, current.scope == active.scope,
      current.changes === active.changes, current.connection === active.connection
    else { return }
    updateUnreadTotal(0, scope: active.scope)
    screen = .signIn(
      SignIn(
        destination: active.scope.destination, connection: active.connection,
        expectedAccount: active.account
      ))
  }

  func rename(_ server: SavedServer, to requestedName: String) {
    let name = requestedName.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !name.isEmpty else { return }
    performLocal {
      var changed = server
      changed.name = name
      var next = registry
      next.update(changed)
      try persist(next)
    }
  }

  func remove(_ server: SavedServer) {
    navigate(to: .serverList)
    performLocal {
      let retired = try detachAccounts(server.accounts, from: server)
      var next = registry
      next.servers.removeAll { $0.id == server.id }
      if next.selection?.scope.destination == server.destination { next.selection = nil }
      try persist(next)
      if registry.servers.isEmpty { screen = .addServer }
      retireRemoteSessions(retired)
    }
  }

  func signOut(_ account: ConnectedAccount, of server: SavedServer, removeAccount: Bool) {
    navigate(to: .serverList)
    performLocal {
      let retired = try detachAccounts([account], from: server)
      let scope = SessionScope(destination: server.destination, accountID: account.id)
      var next = registry
      var changed = server
      if removeAccount { changed.accounts.removeAll { $0.id == account.id } }
      if changed.selectedAccountID == account.id {
        changed.selectedAccountID = changed.accounts.first(where: { $0 != account })?.id
      }
      next.update(changed)
      if removeAccount && next.selection?.scope == scope { next.selection = nil }
      try persist(next)
      retireRemoteSessions(retired)
    }
  }

  func updateUnreadTotal(_ count: Int64, scope: SessionScope) {
    unreadTotals[scope] = count > 0 ? count : nil
    badgeUpdate?.cancel()
    badgeUpdate = Task {
      let center = UNUserNotificationCenter.current()
      let settings = await center.notificationSettings()
      guard !Task.isCancelled, settings.badgeSetting == .enabled else { return }
      let total = unreadTotals.values.reduce(Int64.zero) { total, count in
        let (sum, overflow) = total.addingReportingOverflow(count)
        return overflow ? Int64.max : sum
      }
      try? await center.setBadgeCount(Int(clamping: total))
    }
  }

  func reconcileInactiveUnread(excluding active: SessionScope) async {
    repeat {
      for server in registry.servers {
        for account in server.accounts {
          guard !Task.isCancelled else { return }
          let scope = SessionScope(destination: server.destination, accountID: account.id)
          if scope != active { await refreshInactiveUnread(scope, server: server) }
        }
      }
      do { try await Task.sleep(for: .seconds(30)) } catch { return }
    } while !Task.isCancelled
  }

  private func refreshInactiveUnread(_ scope: SessionScope, server: SavedServer) async {
    guard let credential = try? keychain.load(scope) else { return }
    let count: Int64
    do {
      let connection: VerifiedConnection
      if server.isMac {
        connection = try await openMac(scope, name: server.name).connection
      } else {
        connection = try await VerifiedConnection.open(
          address: server.id.absoluteString, expected: scope.destination
        ).connection
      }
      do {
        var request = Chapchoo_Conversations_NotificationStateRequest()
        request.limit = 1
        count = try await connection.readNotificationState(request, credential: credential)
          .unreadTotal
        await connection.close()
      } catch {
        await connection.close()
        throw error
      }
    } catch ClientFailure.sessionExpired, PairingFailure.removed {
      count = 0
    } catch let error as RPCError where error.code == .permissionDenied {
      count = 0
    } catch {
      return
    }
    guard !Task.isCancelled, let current = try? keychain.load(scope),
      current.token == credential.token, current.mac?.device == credential.mac?.device
    else { return }
    updateUnreadTotal(count, scope: scope)
  }

  func replace(_ server: SavedServer) {
    run { [self] in
      let verified = try await VerifiedConnection.open(address: server.id.absoluteString)
      try Task.checkCancellation()
      if verified.destination == server.destination {
        await verified.connection.close()
        try Task.checkCancellation()
        select(server)
        return
      }
      let retired = try detachAccounts(server.accounts, from: server)
      var next = registry
      next.update(
        SavedServer(
          destination: verified.destination, name: server.name, accounts: [], selectedAccountID: nil
        ))
      if next.selection?.scope.destination == server.destination { next.selection = nil }
      try persist(next)
      retireRemoteSessions(retired)
      screen = .signIn(
        SignIn(
          destination: verified.destination, connection: verified.connection, expectedAccount: nil
        ))
    }
  }

  private struct RetiredSession: Sendable {
    let scope: SessionScope
    let credential: SessionCredential
    let serverName: String
    let registration: Chapchoo_Conversations_NotificationRegistration?
  }

  private func detachAccounts(_ accounts: [ConnectedAccount], from server: SavedServer) throws
    -> [RetiredSession]
  {
    try accounts.compactMap { account in
      let scope = SessionScope(destination: server.destination, accountID: account.id)
      let credential = try keychain.load(scope)
      let registration = notificationRegistration?(scope)
      try keychain.remove(scope)
      reads.clear(scope)
      creations.clear(scope)
      try retireNotifications?(scope)
      updateUnreadTotal(0, scope: scope)
      if server.isMac && registration == nil { return nil }
      return credential.map {
        RetiredSession(
          scope: scope, credential: $0, serverName: server.name, registration: registration)
      }
    }
  }

  private func retireRemoteSessions(_ retired: [RetiredSession]) {
    for session in retired {
      Task {
        do {
          if let registration = session.registration, session.scope.destination.mac != nil {
            let login = try await openMac(
              session.scope, name: session.serverName, credential: session.credential)
            do {
              try await login.connection.removePush(registration, credential: login.credential)
            } catch {
              await login.connection.close()
              throw error
            }
            await login.connection.close()
            return
          }
          let verified = try await VerifiedConnection.open(
            address: session.scope.destination.address.absoluteString,
            expected: session.scope.destination
          )
          do {
            try await verified.connection.logout(session.credential)
          } catch {
            await verified.connection.close()
            throw error
          }
          await verified.connection.close()
        } catch {
          // The local session is already removed. Remote retirement is best effort.
        }
      }
    }
  }

  private func persist(_ next: ConnectionRegistry) throws {
    try storage.write(next)
    registry = next
  }

  private func navigate(to next: Screen) {
    macRetry?.cancel()
    macRetry = nil
    operation?.cancel()
    operationID = UUID()
    isWorking = false
    notice = nil
    let old = screen
    screen = next
    switch old {
    case .signIn(let target): Task { await target.connection.close() }
    case .workspace(let active): Task { await active.connection.close() }
    case .launching, .addServer, .serverList, .loading, .unavailable, .changed:
      break
    }
  }

  private func performLocal(_ action: () throws -> Void) {
    do { try action() } catch { notice = Self.message(error) }
  }

  private func run(_ action: @escaping @MainActor () async throws -> Void) {
    guard !isWorking else { return }
    notice = nil
    isWorking = true
    let id = UUID()
    operationID = id
    operation = Task { [weak self] in
      do {
        try await action()
      } catch is CancellationError {
        // The next route owns feedback after cancellation.
      } catch {
        if self?.operationID == id { self?.notice = Self.message(error) }
      }
      if self?.operationID == id {
        self?.operation = nil
        self?.isWorking = false
      }
    }
  }

  static func message(_ error: any Error) -> String {
    if let failure = error as? PairingFailure, let description = failure.errorDescription {
      return description
    }
    if let failure = error as? ClientFailure, let description = failure.errorDescription {
      return description
    }
    return ClientFailure.unavailable.localizedDescription
  }
}
