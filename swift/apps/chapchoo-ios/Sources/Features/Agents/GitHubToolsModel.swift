import Foundation
import Observation
import SwiftProtobuf

@MainActor
@Observable
final class GitHubToolsModel {
  enum Mode: String, CaseIterable, Identifiable {
    case token, user, bot
    var id: Self { self }
  }

  enum Connection {
    case disconnected(String?)
    case token(Chapchoo_Computers_AgentGitHubPat, String?)
    case app(Chapchoo_Computers_AgentGitHubApp, String?)

    var revision: String? {
      switch self {
      case .disconnected(let revision), .token(_, let revision), .app(_, let revision):
        revision
      }
    }
  }

  struct DeviceAttempt {
    let scope: Chapchoo_Authentication_Scope
    let registration: String
    let generation: UInt64
    var session: Chapchoo_Computers_GitHubDeviceSession

    var request: Chapchoo_Computers_GitHubDeviceRequest {
      .with {
        $0.scope = scope
        $0.registrationID = registration
        $0.sessionID = session.id
      }
    }
  }

  private let active: ActiveClient
  private let agentID: String
  private(set) var connection: Connection?
  private(set) var error: String?
  private(set) var busy = false
  private(set) var tokens: [Chapchoo_Computers_GitHubPatGrant] = []
  private(set) var registrations: [Chapchoo_Computers_GitHubAppRegistration] = []
  private(set) var grants: [Chapchoo_Computers_GitHubAppGrant] = []
  private(set) var installations: [Chapchoo_Computers_GitHubInstallationChoice] = []
  private(set) var repositories: [Chapchoo_Computers_GitHubRepositoryChoice] = []
  private(set) var actor = ""
  private(set) var device: DeviceAttempt?
  private var deviceGeneration: UInt64 = 0

  var mode: Mode = .token
  var registrationID: String?
  var grantID: String?
  var tokenID: String?
  var installationID: UInt64?
  var repositoryIDs: Set<UInt64> = []
  var permissions: [Chapchoo_Computers_GitHubPermission: Chapchoo_Computers_GitHubAccess] = [:]
  var useTeamRegistration = false
  var computerAuthentication = false
  var token = ""
  var appName = ""
  var clientID = ""
  var clientSecret = ""
  var botAppID = ""
  var botPrivateKey = ""

  init(active: ActiveClient, agent: ClientAgent) {
    self.active = active
    agentID = agent.id
  }

  var awaitingComputerProfile: Bool {
    switch connection {
    case .token(let binding, _):
      binding.computerAuthentication && !binding.computerAuthenticationApplied
    case .app(let binding, _):
      binding.computerAuthentication && !binding.computerAuthenticationApplied
    case .disconnected, nil:
      false
    }
  }

  func observeComputerProfile() async {
    do {
      while awaitingComputerProfile {
        try await Task.sleep(for: .seconds(5))
        if !busy { try await readConnection() }
      }
    } catch is CancellationError {
      return
    } catch {
      if !Task.isCancelled { self.error = ClientModel.message(error) }
    }
  }

  var allowsTeamRegistration: Bool { !active.isMac && !active.workspace.isPersonal }

  private var scope: Chapchoo_Authentication_Scope {
    .with {
      if useTeamRegistration && allowsTeamRegistration {
        $0.teamID = active.workspace.id
      } else {
        $0.personal = .init()
      }
    }
  }

  var installation: Chapchoo_Computers_GitHubInstallationChoice? {
    installations.first { $0.id == installationID }
  }

  var selectedGrant: Chapchoo_Computers_GitHubAppGrant? {
    grants.first { $0.id == grantID }
  }

  var canDiscover: Bool {
    switch mode {
    case .token: false
    case .user: userSelection != nil
    case .bot: botSelection != nil
    }
  }

  var tokenLogin: String? {
    guard let tokenID else { return nil }
    if let token = tokens.first(where: { $0.id == tokenID }) { return token.login }
    if case .token(let binding, _) = connection, binding.grant.id == tokenID {
      return binding.grant.login
    }
    return nil
  }

  var canSave: Bool {
    switch mode {
    case .token: tokenLogin?.isEmpty == false && token.isEmpty
    case .user, .bot:
      canDiscover && installation != nil && !repositoryIDs.isEmpty && !permissions.isEmpty
    }
  }

  private var userSelection: Chapchoo_Computers_GitHubAppUserSelection? {
    guard let registrationID, let grant = selectedGrant, !grant.signInRequired else { return nil }
    return .with {
      $0.registrationScope = scope
      $0.registrationID = registrationID
      $0.grantID = grant.id
    }
  }

  private var botSelection: Chapchoo_Computers_GitHubAppBotSelection? {
    let key = botPrivateKey.trimmingCharacters(in: .whitespacesAndNewlines)
    guard let id = UInt64(botAppID), id > 0, !key.isEmpty else { return nil }
    return .with {
      $0.appID = id
      $0.privateKey = Data(key.utf8)
    }
  }

  private func perform(_ action: () async throws -> Void) async {
    guard !busy else { return }
    busy = true
    error = nil
    defer { busy = false }
    do {
      try await action()
    } catch is CancellationError {
      return
    } catch {
      if !Task.isCancelled { self.error = ClientModel.message(error) }
    }
  }

  func load() async {
    await perform { try await readConnection() }
  }

  private func readConnection() async throws {
    let request = Chapchoo_Computers_AgentRequest.with { $0.agentID = agentID }
    async let token = active.getGitHubPat(request)
    async let app = active.getGitHubApp(request)
    let (savedToken, savedApp) = try await (token, app)
    try Task.checkCancellation()
    let revision = savedApp.hasRevision ? savedApp.revision : nil
    guard savedToken.hasRevision == savedApp.hasRevision,
      !savedToken.hasRevision || savedToken.revision == savedApp.revision,
      !(savedToken.hasBinding && savedApp.hasBinding)
    else {
      throw ClientFailure.invalidResponse
    }
    if savedToken.hasBinding {
      connection = .token(savedToken.binding, revision)
    } else if savedApp.hasBinding {
      connection = .app(savedApp.binding, revision)
    } else {
      connection = .disconnected(revision)
    }
  }

  func startEditing() {
    switch connection {
    case .token(let binding, _):
      mode = .token
      tokenID = binding.grant.id
      computerAuthentication = binding.computerAuthentication
    case .app(let binding, _):
      if case .bot = binding.source { mode = .bot } else { mode = .user }
      computerAuthentication = binding.computerAuthentication
    case .disconnected, nil:
      mode = .token
      computerAuthentication = false
    }
  }

  func loadCatalog() async {
    await perform {
      switch mode {
      case .token:
        tokens = try await collectClientPages { cursor in
          let page = try await active.listGitHubPatGrants(
            .with { if let cursor { $0.after = cursor } })
          return (page.items, page.hasNextAfter ? page.nextAfter : nil)
        }
      case .user:
        let registrationScope = scope
        registrations = try await collectClientPages { cursor in
          let page = try await active.listGitHubApps(
            .with {
              $0.scope = registrationScope
              if let cursor { $0.after = cursor }
            })
          return (page.items, page.hasNextAfter ? page.nextAfter : nil)
        }
      case .bot:
        break
      }
    }
  }

  func clearScope() {
    installations = []
    repositories = []
    installationID = nil
    repositoryIDs = []
    permissions = [:]
    actor = ""
  }

  private func readGrants(_ registration: String, scope: Chapchoo_Authentication_Scope)
    async throws -> [Chapchoo_Computers_GitHubAppGrant]
  {
    try await collectClientPages { cursor in
      let page = try await active.listGitHubAppGrants(
        .with {
          $0.scope = scope
          $0.registrationID = registration
          if let cursor { $0.after = cursor }
        })
      return (page.items, page.hasNextAfter ? page.nextAfter : nil)
    }
  }

  func changeRegistration() async {
    retireDevice()
    clearScope()
    grantID = nil
    grants = []
    guard let registrationID, mode == .user else { return }
    let registrationScope = scope
    await perform {
      let accounts = try await readGrants(registrationID, scope: registrationScope)
      try Task.checkCancellation()
      guard matchesRegistration(registrationID, scope: registrationScope) else { return }
      grants = accounts
    }
  }

  private func matchesRegistration(
    _ registration: String, scope registrationScope: Chapchoo_Authentication_Scope
  ) -> Bool {
    mode == .user && registrationID == registration && scope == registrationScope
  }

  func registerApp() async {
    await perform {
      let registrationScope = scope
      let registration = try await active.saveGitHubApp(
        .with {
          $0.scope = registrationScope
          $0.requestID = UUID().uuidString
          $0.name = appName.trimmingCharacters(in: .whitespacesAndNewlines)
          $0.clientID = clientID.trimmingCharacters(in: .whitespacesAndNewlines)
          $0.clientSecret = Data(clientSecret.utf8)
        })
      try Task.checkCancellation()
      clientSecret = ""
      retireDevice()
      registrations.append(registration)
      registrationID = registration.id
      grantID = nil
      grants = []
      clearScope()
    }
  }

  func startDevice(renew: Bool) async {
    guard let registrationID, mode == .user else { return }
    await perform {
      retireDevice()
      let generation = deviceGeneration
      let registrationScope = scope
      let session = try await active.startGitHubDevice(
        .with {
          $0.scope = registrationScope
          $0.registrationID = registrationID
          $0.requestID = UUID().uuidString
          if renew, let grantID { $0.reauthorizeGrantID = grantID }
        })
      let attempt = DeviceAttempt(
        scope: registrationScope, registration: registrationID, generation: generation,
        session: session)
      guard !Task.isCancelled, generation == deviceGeneration,
        matchesRegistration(registrationID, scope: registrationScope)
      else {
        cancel(attempt)
        return
      }
      device = attempt
    }
  }

  private func currentAttempt(id: String) -> DeviceAttempt? {
    guard let device, device.session.id == id, device.generation == deviceGeneration,
      matchesRegistration(device.registration, scope: device.scope)
    else { return nil }
    return device
  }

  func observeDevice(id: String) async {
    do {
      while var attempt = currentAttempt(id: id) {
        let delay: TimeInterval
        switch attempt.session.state {
        case .authorized(let result):
          let accounts = try await readGrants(attempt.registration, scope: attempt.scope)
          try Task.checkCancellation()
          guard currentAttempt(id: id) != nil else { return }
          grants = accounts
          grantID = result.grantID
          device = nil
          clearScope()
          return
        case .pending(let challenge):
          delay = max(0.25, challenge.nextPollAt.date.timeIntervalSinceNow)
        case .starting, .polling:
          delay = 1
        case .failed, .cancelled, nil:
          error = String(localized: "GitHub sign-in ended. Start sign-in again.")
          device = nil
          return
        }
        try await Task.sleep(for: .seconds(delay))
        guard currentAttempt(id: id) != nil else { return }
        attempt.session = try await active.pollGitHubDevice(attempt.request)
        try Task.checkCancellation()
        guard currentAttempt(id: id) != nil else { return }
        device = attempt
      }
    } catch is CancellationError {
      return
    } catch {
      guard !Task.isCancelled, currentAttempt(id: id) != nil else { return }
      retireDevice()
      self.error = ClientModel.message(error)
    }
  }

  func retireDevice() {
    deviceGeneration &+= 1
    guard let attempt = device else { return }
    device = nil
    cancel(attempt)
  }

  private func cancel(_ attempt: DeviceAttempt) {
    switch attempt.session.state {
    case .starting, .pending, .polling:
      Task { [active] in _ = try? await active.cancelGitHubDevice(attempt.request) }
    case .authorized, .failed, .cancelled, nil:
      break
    }
  }

  private func scopePage(page: UInt32, installationID: UInt64) async throws
    -> Chapchoo_Computers_GitHubScopeChoices
  {
    let request = Chapchoo_Computers_GitHubScopeChoicesRequest.with {
      $0.agentID = agentID
      $0.page = page
      $0.installationID = installationID
      if let userSelection, mode == .user { $0.user = userSelection }
      if let botSelection, mode == .bot { $0.bot = botSelection }
    }
    return try await active.gitHubScopeChoices(request)
  }

  func discoverInstallations() async {
    guard device == nil else { return }
    await perform {
      var page: UInt32 = 1
      var result: [Chapchoo_Computers_GitHubInstallationChoice] = []
      var login = ""
      while page != 0 {
        let choices = try await scopePage(page: page, installationID: 0)
        guard choices.nextPage == 0 || choices.nextPage > page else {
          throw ClientFailure.invalidResponse
        }
        result.append(contentsOf: choices.installations)
        login = choices.actorLogin
        page = choices.nextPage
      }
      try Task.checkCancellation()
      clearScope()
      installations = result
      actor = login
    }
  }

  func loadRepositories() async {
    guard device == nil else { return }
    repositories = []
    repositoryIDs = []
    permissions = [:]
    guard let installationID else { return }
    await perform {
      var page: UInt32 = 1
      var result: [Chapchoo_Computers_GitHubRepositoryChoice] = []
      while page != 0 {
        let choices = try await scopePage(page: page, installationID: installationID)
        guard choices.nextPage == 0 || choices.nextPage > page else {
          throw ClientFailure.invalidResponse
        }
        result.append(contentsOf: choices.repositories)
        page = choices.nextPage
      }
      try Task.checkCancellation()
      repositories = result
    }
  }

  func addToken() async {
    let newToken = token.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !newToken.isEmpty else { return }
    await perform {
      let grant = try await active.registerGitHubPat(
        .with {
          $0.requestID = UUID().uuidString
          $0.token = Data(newToken.utf8)
        })
      try Task.checkCancellation()
      if !tokens.contains(where: { $0.id == grant.id }) { tokens.insert(grant, at: 0) }
      tokenID = grant.id
      token = ""
    }
  }

  private func confirmChange(_ requestID: String, write: () async throws -> Void) async throws {
    do {
      try await write()
    } catch {
      try Task.checkCancellation()
      let result = try await active.githubIntegrationResult(
        .with {
          $0.agentID = agentID
          $0.requestID = requestID
        })
      guard result.hasReceipt else { throw error }
    }
    try await readConnection()
  }

  func save() async -> Bool {
    let prior = connection?.revision
    let requestID = UUID().uuidString
    var saved = false
    await perform {
      try await confirmChange(requestID) {
        switch mode {
        case .token:
          guard let tokenID else { throw ClientFailure.invalidResponse }
          _ = try await active.changeGitHubPat(
            .with {
              $0.agentID = agentID
              $0.requestID = requestID
              if let prior { $0.priorRevision = prior }
              $0.select = .with {
                $0.grantID = tokenID
                $0.computerAuthentication = computerAuthentication
              }
            })
        case .user, .bot:
          guard let installation else { throw ClientFailure.invalidResponse }
          _ = try await active.selectGitHubApp(
            .with {
              $0.agentID = agentID
              $0.requestID = requestID
              if let prior { $0.priorRevision = prior }
              $0.installationID = installation.id
              $0.computerAuthentication = computerAuthentication
              $0.repositoryAccess = .with {
                $0.accountID = installation.accountID
                $0.repositoryIds = repositoryIDs.sorted()
                $0.permissions = permissions.map { permission, access in
                  .with {
                    $0.permission = permission
                    $0.access = access
                  }
                }
              }
              if let userSelection, mode == .user { $0.user = userSelection }
              if let botSelection, mode == .bot { $0.bot = botSelection }
            })
        }
      }
      clearSecrets()
      saved = true
    }
    return saved
  }

  func setComputerAuthentication(_ enabled: Bool) async {
    guard let priorRevision = connection?.revision else { return }
    let requestID = UUID().uuidString
    await perform {
      try await confirmChange(requestID) {
        _ = try await active.changeGitHubPat(
          .with {
            $0.agentID = agentID
            $0.requestID = requestID
            $0.priorRevision = priorRevision
            $0.computerAuthentication = .with { $0.enabled = enabled }
          })
      }
    }
  }

  func disconnect() async {
    let prior = connection?.revision
    let requestID = UUID().uuidString
    await perform {
      try await confirmChange(requestID) {
        _ = try await active.changeGitHubPat(
          .with {
            $0.agentID = agentID
            $0.requestID = requestID
            if let prior { $0.priorRevision = prior }
            $0.disconnect = .init()
          })
      }
    }
  }

  func clearSecrets() {
    token = ""
    clientSecret = ""
    botPrivateKey = ""
  }
}
