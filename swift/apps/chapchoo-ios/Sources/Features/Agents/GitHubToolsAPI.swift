import GRPCCore
import SwiftProtobuf

extension ActiveClient {
  func getGitHubPat(
    _ request: Chapchoo_Computers_AgentRequest
  ) async throws -> Chapchoo_Computers_AgentGitHubPatSelection {
    try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).getGitHubPat(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).getGitHubPat(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func registerGitHubPat(
    _ request: Chapchoo_Computers_RegisterGitHubPatRequest
  ) async throws -> Chapchoo_Computers_GitHubPatGrant {
    try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).registerGitHubPat(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).registerGitHubPat(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func listGitHubPatGrants(
    _ request: Chapchoo_Computers_GitHubPatPageRequest
  ) async throws -> Chapchoo_Computers_GitHubPatGrants {
    try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).listGitHubPatGrants(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).listGitHubPatGrants(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func githubIntegrationResult(
    _ request: Chapchoo_Computers_AgentIntegrationResultRequest
  ) async throws -> Chapchoo_Computers_AgentIntegrationResult {
    try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).integrationResult(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).integrationResult(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func changeGitHubPat(
    _ request: Chapchoo_Computers_ChangeGitHubPatRequest
  ) async throws -> Chapchoo_Computers_AgentIntegrationReceipt {
    try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).changeGitHubPat(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).changeGitHubPat(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func getGitHubApp(
    _ request: Chapchoo_Computers_AgentRequest
  ) async throws -> Chapchoo_Computers_AgentGitHubAppSelection {
    try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).getGitHubApp(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).getGitHubApp(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func saveGitHubApp(
    _ request: Chapchoo_Computers_SaveGitHubAppRequest
  ) async throws -> Chapchoo_Computers_GitHubAppRegistration {
    try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).saveGitHubApp(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).saveGitHubApp(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func listGitHubApps(
    _ request: Chapchoo_Computers_GitHubAppsRequest
  ) async throws -> Chapchoo_Computers_GitHubApps {
    try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).listGitHubApps(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).listGitHubApps(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func listGitHubAppGrants(
    _ request: Chapchoo_Computers_GitHubAppGrantsRequest
  ) async throws -> Chapchoo_Computers_GitHubAppGrants {
    try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).listGitHubAppGrants(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).listGitHubAppGrants(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func startGitHubDevice(
    _ request: Chapchoo_Computers_StartGitHubDeviceRequest
  ) async throws -> Chapchoo_Computers_GitHubDeviceSession {
    try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).startGitHubDevice(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).startGitHubDevice(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func pollGitHubDevice(
    _ request: Chapchoo_Computers_GitHubDeviceRequest
  ) async throws -> Chapchoo_Computers_GitHubDeviceSession {
    try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).pollGitHubDevice(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).pollGitHubDevice(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func cancelGitHubDevice(
    _ request: Chapchoo_Computers_GitHubDeviceRequest
  ) async throws -> Chapchoo_Computers_GitHubDeviceSession {
    try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).cancelGitHubDevice(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).cancelGitHubDevice(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func gitHubScopeChoices(
    _ request: Chapchoo_Computers_GitHubScopeChoicesRequest
  ) async throws -> Chapchoo_Computers_GitHubScopeChoices {
    try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).gitHubScopeChoices(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).gitHubScopeChoices(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func selectGitHubApp(
    _ request: Chapchoo_Computers_SelectGitHubAppRequest
  ) async throws -> Chapchoo_Computers_AgentIntegrationReceipt {
    try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).selectGitHubApp(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).selectGitHubApp(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }
}
