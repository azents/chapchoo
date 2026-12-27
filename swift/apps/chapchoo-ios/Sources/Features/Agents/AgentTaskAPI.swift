import GRPCCore

extension ActiveClient {
  func listTasks(
    _ request: Chapchoo_Computers_AgentTaskPageRequest
  ) async throws -> Chapchoo_Computers_AgentTaskPage {
    try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).listTasks(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).listTasks(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func getTask(
    _ request: Chapchoo_Computers_AgentTaskRequest
  ) async throws -> Chapchoo_Computers_AgentTaskDetail {
    try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).getTask(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).getTask(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func readTaskDocument(
    _ request: Chapchoo_Computers_AgentTaskDocumentRequest
  ) async throws -> Chapchoo_Computers_AgentTaskDocumentChunk {
    try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).readTaskDocument(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).readTaskDocument(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func taskActivity(
    _ request: Chapchoo_Computers_AgentTaskActivityRequest
  ) async throws -> Chapchoo_Computers_AgentTaskActivity {
    try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).taskActivity(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).taskActivity(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func controlTaskExecution(
    _ request: Chapchoo_Computers_AgentTaskExecutionCommand
  ) async throws -> Chapchoo_Computers_AgentTaskExecutionReceipt {
    try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).controlTaskExecution(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).controlTaskExecution(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func changeTask(
    _ request: Chapchoo_Computers_AgentTaskChange
  ) async throws -> Chapchoo_Computers_AgentTaskChangeReceipt {
    try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).changeTask(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).changeTask(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }
}
