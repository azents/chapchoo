import Observation

@MainActor
@Observable
final class WorkspaceAgentRead {
  enum State {
    case loading
    case loaded([ClientAgent])
    case failed(String)
  }

  private(set) var state = State.loading
  let active: ActiveClient
  private let session: ClientModel
  private var generation = 0

  init(active: ActiveClient, session: ClientModel) {
    self.active = active
    self.session = session
  }

  @discardableResult
  func refresh() async -> [ClientAgent]? {
    generation += 1
    let requested = generation
    if case .failed = state { state = .loading }
    do {
      let agents = try await active.agents()
      try Task.checkCancellation()
      guard generation == requested else { return nil }
      state = .loaded(agents)
      return agents
    } catch is CancellationError {
      return nil
    } catch ClientFailure.sessionExpired {
      if generation == requested && !Task.isCancelled { session.reauthenticate(active) }
      return nil
    } catch {
      if generation == requested && !Task.isCancelled {
        state = .failed(ClientModel.message(error))
      }
      return nil
    }
  }
}
