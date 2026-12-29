import GRPCCore
import Observation

@MainActor
@Observable
final class WorkspaceAgentRead {
  enum State {
    case loading
    case loaded([ClientAgent])
    case failed(String)
  }

  enum Restoration {
    case none
    case opening
    case found(ClientAgent)
    case failed(String)
  }

  private(set) var state: State
  private(set) var restoration = Restoration.none
  private(set) var notifications: [String: AgentNotificationState] = [:]
  let active: ActiveClient
  private let session: ClientModel
  private var generation = 0

  init(active: ActiveClient, session: ClientModel) {
    self.active = active
    self.session = session
    self.state = session.reads[active].map(State.loaded) ?? .loading
  }

  func restore(_ id: String) async {
    restoration = .opening
    do {
      let result = try await active.agent(id: id)
      try Task.checkCancellation()
      guard session.isCurrent(active) else { return }
      restoration = .found(result.agent)
    } catch is CancellationError {
      return
    } catch ClientFailure.sessionExpired {
      session.reauthenticate(active)
    } catch let error as RPCError where error.code == .notFound || error.code == .permissionDenied {
      guard session.isCurrent(active), !Task.isCancelled else { return }
      session.reads.clear(AgentReadScope(active, agentID: id))
      session.rememberChat(nil, in: active)
      restoration = .none
    } catch {
      if session.isCurrent(active) && !Task.isCancelled {
        restoration = .failed(ClientModel.message(error))
      }
    }
  }

  func refreshNotifications() async {
    do {
      let (states, unreadTotal) = try await retryNotificationRequest {
        try Task.checkCancellation()
        guard session.isCurrent(active) else { throw CancellationError() }
        async let total = active.notificationState(inWorkspace: false, limit: 1)
        var states: [String: AgentNotificationState] = [:]
        var cursors = Set<String>()
        var after: String?
        repeat {
          let page = try await active.notificationState(after: after)
          for agent in page.agents { states[agent.agentID] = agent }
          after = page.hasNextAgentID ? page.nextAgentID : nil
          if let after, after.isEmpty || !cursors.insert(after).inserted {
            throw ClientFailure.invalidResponse
          }
        } while after != nil
        return try await (states, total.unreadTotal)
      }
      try Task.checkCancellation()
      guard session.isCurrent(active) else { return }
      notifications = states
      session.updateUnreadTotal(unreadTotal, scope: active.scope)
    } catch is CancellationError {
      return
    } catch ClientFailure.sessionExpired {
      if session.isCurrent(active) { session.reauthenticate(active) }
    } catch let error as RPCError where error.code == .permissionDenied {
      guard session.isCurrent(active) else { return }
      notifications = [:]
      session.updateUnreadTotal(0, scope: active.scope)
    } catch {
      // A disconnected scope can reconcile when the account watch reports ready.
    }
  }

  @discardableResult
  func refresh() async -> [ClientAgent]? {
    generation += 1
    let requested = generation
    if case .failed = state { state = .loading }
    do {
      let agents = try await active.agents()
      try Task.checkCancellation()
      guard generation == requested, session.isCurrent(active) else { return nil }
      session.reads[active] = agents
      state = .loaded(agents)
      return agents
    } catch is CancellationError {
      return nil
    } catch ClientFailure.sessionExpired {
      if generation == requested && !Task.isCancelled { session.reauthenticate(active) }
      return nil
    } catch {
      if generation == requested && !Task.isCancelled, case .loading = state {
        state = .failed(ClientModel.message(error))
      }
      return nil
    }
  }
}
