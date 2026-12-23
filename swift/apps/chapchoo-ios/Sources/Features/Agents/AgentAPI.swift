import Foundation
import GRPCCore
import SwiftProtobuf

struct ModelConnection: Identifiable, Hashable, Sendable {
  let id: String
  let name: String
  let email: String?
  let kind: Chapchoo_Authentication_Kind
  let createdAt: Date?

  init(_ value: Chapchoo_Authentication_Authentication) {
    id = value.id
    name = value.name
    email = value.hasEmail ? value.email : nil
    kind = value.kind
    createdAt = value.hasCreatedAt ? value.createdAt.date : nil
  }
}

enum ModelDeviceProgress: Sendable {
  case waiting(String)
  case browser(attempt: String, code: String, url: URL, checkAt: Date)
  case registered
  case ended

  init(_ progress: Chapchoo_Authentication_DeviceProgress) {
    switch progress.state {
    case .starting, .checking, .exchanging:
      self = .waiting(progress.attemptID)
    case .pending(let action):
      if let url = URL(string: action.verificationUri), url.scheme == "https", url.host() != nil {
        self = .browser(
          attempt: progress.attemptID, code: action.userCode, url: url,
          checkAt: action.nextCheckAt.date)
      } else {
        self = .ended
      }
    case .registered:
      self = .registered
    default:
      self = .ended
    }
  }
}

struct AgentCatalog: Sendable {
  let environments: [Chapchoo_Computers_ProviderChoice]
  let mascots: [Chapchoo_Computers_AgentProfileImage]
}

struct AgentProfileDraft: Sendable {
  var name = ""
  var handle = ""
  var mascot = ""
  var palette = "butter"
}

enum AgentCreationLookup: Sendable {
  case pending
  case present(String)
  case removed
}

struct UnconfirmedAgentCreation: Error {
  let requestID: String
}

struct AgentCreation: Sendable {
  let requestID: String
  let providerID: String
  let authenticationID: String
  let profile: AgentProfileDraft
}

struct AgentRecord: Sendable {
  let agent: ClientAgent
  let computer: Chapchoo_Computers_Computer
  let modelConnectionName: String?

  init(_ value: Chapchoo_Computers_Agent, workspaceID: String) throws {
    guard value.teamID == workspaceID, value.hasComputer else {
      throw ClientFailure.invalidResponse
    }
    agent = try ClientAgent(value)
    computer = value.computer
    modelConnectionName = value.hasAuthentication ? value.authentication.name : nil
  }
}

extension ActiveClient {
  func agent(_ agent: ClientAgent) async throws -> AgentRecord {
    try await self.agent(id: agent.id)
  }

  func agent(id: String) async throws -> AgentRecord {
    let team = workspace.id
    return try await connection.call(credential) { rpc, headers in
      var request = Chapchoo_Computers_AgentRequest()
      request.agentID = id
      let value: Chapchoo_Computers_Agent =
        if self.isMac {
          try await Chapchoo_Computers_LocalAgents.Client(
            wrapping: rpc
          )
          .get(request, metadata: headers, options: VerifiedConnection.deadline)
        } else {
          try await Chapchoo_Computers_Agents.Client(
            wrapping: rpc
          )
          .get(request, metadata: headers, options: VerifiedConnection.deadline)
        }
      guard value.id == id, value.teamID == team else { throw ClientFailure.unavailable }
      return try AgentRecord(value, workspaceID: team)
    }
  }

  func agentCatalog() async throws -> AgentCatalog {
    if isMac {
      var local = Chapchoo_Computers_ProviderChoice()
      local.id = "local-installation"
      local.name = String(localized: "Use this Mac")
      return try await AgentCatalog(environments: [local], mascots: agentMascots())
    }
    async let environments = connection.call(credential) { rpc, headers in
      let api = Chapchoo_Computers_ProviderCatalog.Client(wrapping: rpc)
      return try await collectClientPages { cursor in
        let page: Chapchoo_Computers_ProviderChoices = try await api.list(
          agentCatalogPage(after: cursor), metadata: headers, options: VerifiedConnection.deadline)
        return (page.items, page.hasNextAfter ? page.nextAfter : nil)
      }
    }
    async let mascots = agentMascots()
    return try await AgentCatalog(environments: environments, mascots: mascots)
  }

  func agentMascots() async throws -> [Chapchoo_Computers_AgentProfileImage] {
    try await connection.call(credential) { rpc, headers in
      let api = Chapchoo_Computers_Agents.Client(wrapping: rpc)
      return try await collectClientPages { cursor in
        let page: Chapchoo_Computers_AgentProfileImages =
          if self.isMac {
            try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).listProfileImages(
              agentCatalogPage(after: cursor), metadata: headers,
              options: VerifiedConnection.deadline)
          } else {
            try await api.listProfileImages(
              agentCatalogPage(after: cursor), metadata: headers,
              options: VerifiedConnection.deadline)
          }
        return (page.items, page.hasNextAfter ? page.nextAfter : nil)
      }
    }
  }

  func modelConnections() async throws -> [ModelConnection] {
    if isMac {
      return try await connection.call(credential) { rpc, headers in
        let api = Chapchoo_Computers_LocalAgents.Client(wrapping: rpc)
        return try await collectClientPages { cursor in
          let page: Chapchoo_Authentication_AuthenticationList = try await api.listConnections(
            agentCatalogPage(after: cursor), metadata: headers, options: VerifiedConnection.deadline
          )
          return (page.items.map(ModelConnection.init), page.hasNextAfter ? page.nextAfter : nil)
        }
      }
    }
    let team = modelWorkspaceScope
    async let personal = modelConnections(scope: .personal(.init()))
    if let team {
      async let shared = modelConnections(scope: .teamID(team))
      return try await personal + shared
    }
    return try await personal
  }

  private var modelWorkspaceScope: String? { workspace.isPersonal ? nil : workspace.id }

  private func modelConnections(scope: Chapchoo_Authentication_Scope.OneOf_Owner) async throws
    -> [ModelConnection]
  {
    try await connection.call(credential) { rpc, headers in
      let api = Chapchoo_Authentication_Authentications.Client(wrapping: rpc)
      return try await collectClientPages { cursor in
        var request = Chapchoo_Authentication_ListRequest()
        request.scope.owner = scope
        request.limit = 50
        if let cursor { request.after = cursor }
        let page: Chapchoo_Authentication_AuthenticationList = try await api.list(
          request, metadata: headers, options: VerifiedConnection.deadline)
        return (page.items.map(ModelConnection.init), page.hasNextAfter ? page.nextAfter : nil)
      }
    }
  }

  func registerModelKey(name: String, key: String, requestID: String) async throws {
    try await connection.call(credential) { rpc, headers in
      let api = Chapchoo_Authentication_Authentications.Client(wrapping: rpc)
      var request = Chapchoo_Authentication_RegisterKeyRequest()
      request.scope.owner = .personal(.init())
      request.name = name
      request.requestID = requestID
      request.key = Data(key.utf8)
      do {
        let _: Chapchoo_Authentication_AcceptedResult = try await api.registerKey(
          request, metadata: headers, options: VerifiedConnection.deadline)
      } catch let error where uncertainClientResult(error) {
        var lookup = Chapchoo_Authentication_RequestResultRequest()
        lookup.requestID = requestID
        let recovered: Chapchoo_Authentication_HistoricalResult = try await api.requestResult(
          lookup, metadata: headers, options: VerifiedConnection.deadline)
        guard recovered.operation == .registerKey, recovered.hasAccepted else { throw error }
      }
    }
  }

  func startModelDevice(name: String, requestID: String) async throws -> ModelDeviceProgress {
    try await connection.call(credential) { rpc, headers in
      let api = Chapchoo_Authentication_Authentications.Client(wrapping: rpc)
      var request = Chapchoo_Authentication_StartDeviceRequest()
      request.scope.owner = .personal(.init())
      request.name = name
      request.requestID = requestID
      let value: Chapchoo_Authentication_DeviceProgress = try await api.startDevice(
        request, metadata: headers, options: VerifiedConnection.deadline)
      return ModelDeviceProgress(value)
    }
  }

  func pollModelDevice(_ attempt: String) async throws -> ModelDeviceProgress {
    try await connection.call(credential) { rpc, headers in
      var request = Chapchoo_Authentication_DeviceRequest()
      request.attemptID = attempt
      let value: Chapchoo_Authentication_DeviceProgress =
        try await Chapchoo_Authentication_Authentications.Client(wrapping: rpc)
        .pollDevice(request, metadata: headers, options: VerifiedConnection.deadline)
      return ModelDeviceProgress(value)
    }
  }

  func cancelModelDevice(_ attempt: String) async throws {
    try await connection.call(credential) { rpc, headers in
      var request = Chapchoo_Authentication_CancelDeviceRequest()
      request.attemptID = attempt
      request.requestID = UUID().uuidString
      let _: Chapchoo_Authentication_DeviceProgress =
        try await Chapchoo_Authentication_Authentications.Client(wrapping: rpc)
        .cancelDevice(request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func checkAgentHandle(_ handle: String) async throws -> Bool {
    let team = workspace.id
    return try await connection.call(credential) { rpc, headers in
      var request = Chapchoo_Computers_AgentHandleRequest()
      request.teamID = team
      request.candidate = handle
      let result: Chapchoo_Computers_HandleAvailability =
        if self.isMac {
          try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc)
            .checkHandle(request, metadata: headers, options: VerifiedConnection.deadline)
        } else {
          try await Chapchoo_Computers_Agents.Client(wrapping: rpc)
            .checkHandle(request, metadata: headers, options: VerifiedConnection.deadline)
        }
      return result.available
    }
  }

  func createAgent(_ draft: AgentCreation) async throws -> String {
    let team = workspace.id
    return try await connection.call(credential) { rpc, headers in
      var request = Chapchoo_Computers_CreateAgentRequest()
      request.requestID = draft.requestID
      request.environment = self.isMac ? .localInstallation(.init()) : .providerID(draft.providerID)
      request.teamID = team
      request.name = draft.profile.name
      request.handle = draft.profile.handle
      request.profileImageID = draft.profile.mascot
      request.paletteKey = draft.profile.palette
      request.authenticationID = draft.authenticationID
      do {
        let result: Chapchoo_Computers_CreateAgentResult =
          if self.isMac {
            try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc)
              .create(request, metadata: headers, options: VerifiedConnection.deadline)
          } else {
            try await Chapchoo_Computers_Agents.Client(wrapping: rpc)
              .create(request, metadata: headers, options: VerifiedConnection.deadline)
          }
        guard case .agent(let agent) = result.outcome, agent.teamID == team, !agent.id.isEmpty
        else { throw ClientFailure.invalidResponse }
        return agent.id
      } catch let error where uncertainClientResult(error) {
        do {
          if case .present(let id) = try await self.findCreatedAgent(draft.requestID) {
            return id
          }
          throw UnconfirmedAgentCreation(requestID: draft.requestID)
        } catch ClientFailure.sessionExpired {
          throw ClientFailure.sessionExpired
        } catch is CancellationError {
          throw CancellationError()
        } catch {
          throw UnconfirmedAgentCreation(requestID: draft.requestID)
        }
      }
    }
  }

  func findCreatedAgent(_ requestID: String) async throws -> AgentCreationLookup {
    let team = workspace.id
    return try await connection.call(credential) { rpc, headers in
      var lookup = Chapchoo_Computers_CreationResultRequest()
      lookup.requestID = requestID
      let result: Chapchoo_Computers_HistoricalCreationResult =
        if self.isMac {
          try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).creationResult(
            lookup, metadata: headers, options: VerifiedConnection.deadline)
        } else {
          try await Chapchoo_Computers_Agents.Client(wrapping: rpc).creationResult(
            lookup, metadata: headers, options: VerifiedConnection.deadline)
        }
      switch result.outcome {
      case .present(let value):
        guard value.teamID == team, !value.assignedAgentID.isEmpty
        else { throw ClientFailure.invalidResponse }
        return .present(value.assignedAgentID)
      case .removed:
        return .removed
      case nil:
        return .pending
      }
    }
  }

  func updateAgent(_ current: ClientAgent, draft: AgentProfileDraft) async throws -> AgentRecord {
    let team = workspace.id
    return try await connection.call(credential) { rpc, headers in
      var request = Chapchoo_Computers_UpdateAgentProfileRequest()
      request.agentID = current.id
      request.name = draft.name
      request.profileImageID = draft.mascot
      request.paletteKey = draft.palette
      request.expected.name = current.name
      request.expected.profileImageID = current.imageID
      request.expected.paletteKey = current.palette
      let value: Chapchoo_Computers_Agent =
        if self.isMac {
          try await Chapchoo_Computers_LocalAgents.Client(
            wrapping: rpc
          )
          .updateProfile(request, metadata: headers, options: VerifiedConnection.deadline)
        } else {
          try await Chapchoo_Computers_Agents.Client(
            wrapping: rpc
          )
          .updateProfile(request, metadata: headers, options: VerifiedConnection.deadline)
        }
      guard value.id == current.id else { throw ClientFailure.invalidResponse }
      return try AgentRecord(value, workspaceID: team)
    }
  }

  func systemPrompt(agentID: String) async throws -> String {
    try await connection.call(credential) { rpc, headers in
      var request = Chapchoo_Computers_AgentRequest()
      request.agentID = agentID
      let prompt: Chapchoo_Computers_SystemPrompt =
        if self.isMac {
          try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc)
            .getSystemPrompt(request, metadata: headers, options: VerifiedConnection.deadline)
        } else {
          try await Chapchoo_Computers_Agents.Client(wrapping: rpc)
            .getSystemPrompt(request, metadata: headers, options: VerifiedConnection.deadline)
        }
      return prompt.content
    }
  }

  func saveSystemPrompt(agentID: String, content: String) async throws {
    try await connection.call(credential) { rpc, headers in
      var request = Chapchoo_Computers_SaveSystemPromptRequest()
      request.agentID = agentID
      request.content = content
      let saved: Chapchoo_Computers_SystemPrompt =
        if self.isMac {
          try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc)
            .saveSystemPrompt(request, metadata: headers, options: VerifiedConnection.deadline)
        } else {
          try await Chapchoo_Computers_Agents.Client(wrapping: rpc)
            .saveSystemPrompt(request, metadata: headers, options: VerifiedConnection.deadline)
        }
      guard saved.content == content else { throw ClientFailure.invalidResponse }
    }
  }

  func computerAction(_ action: Chapchoo_Computers_Action, current: AgentRecord) async throws
    -> AgentRecord
  {
    let team = workspace.id
    return try await connection.call(credential) { rpc, headers in
      var request = Chapchoo_Computers_LifecycleRequest()
      request.agentID = current.agent.id
      request.requestID = UUID().uuidString
      request.expectedRequestID = current.computer.requestID
      request.action = action
      let value: Chapchoo_Computers_Agent = try await Chapchoo_Computers_Computers.Client(
        wrapping: rpc
      )
      .requestLifecycle(request, metadata: headers, options: VerifiedConnection.deadline)
      return try AgentRecord(value, workspaceID: team)
    }
  }

  func retryComputerPreparation(_ current: AgentRecord) async throws -> AgentRecord {
    let team = workspace.id
    return try await connection.call(credential) { rpc, headers in
      var request = Chapchoo_Computers_PreparationRetryRequest()
      request.agentID = current.agent.id
      request.requestID = UUID().uuidString
      request.expectedRequestID = current.computer.requestID
      let value: Chapchoo_Computers_Agent = try await Chapchoo_Computers_Computers.Client(
        wrapping: rpc
      )
      .retryPreparation(request, metadata: headers, options: VerifiedConnection.deadline)
      return try AgentRecord(value, workspaceID: team)
    }
  }
}

func agentCatalogPage(after cursor: String?) -> Chapchoo_Computers_Page {
  var query = Chapchoo_Computers_Page()
  query.limit = 20
  if let cursor { query.after = cursor }
  return query
}

func collectClientPages<Row: Sendable>(
  isolation: isolated (any Actor)? = #isolation,
  _ read: (String?) async throws -> ([Row], String?)
) async throws -> [Row] {
  var rows: [Row] = []
  var cursor: String?
  var observed = Set<String>()
  repeat {
    try Task.checkCancellation()
    let (page, next) = try await read(cursor)
    rows.append(contentsOf: page)
    if let next, next.isEmpty || !observed.insert(next).inserted {
      throw ClientFailure.invalidResponse
    }
    cursor = next
  } while cursor != nil
  return rows
}

func uncertainClientResult(_ error: any Error) -> Bool {
  guard let status = error as? RPCError else { return false }
  return status.code == .unavailable || status.code == .deadlineExceeded || status.code == .unknown
}
