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

  func listWorkSessions(
    _ request: Chapchoo_Computers_WorkSessionListRequest
  ) async throws -> Chapchoo_Computers_WorkSessionList {
    try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).listWorkSessions(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).listWorkSessions(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func workSessionHistory(
    _ request: Chapchoo_Computers_WorkSessionTimelineRequest
  ) async throws -> Chapchoo_Computers_WorkSessionTimeline {
    var page: Chapchoo_Computers_WorkSessionTimeline = try await connection.call(credential) {
      rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).workSessionHistory(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).workSessionHistory(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
    for index in page.items.indices {
      var item = page.items[index]
      var fields: [Chapchoo_Computers_WorkSessionTimelineField] = []
      for var field in item.fields {
        while Int64(field.body.count) < field.totalBytes {
          try Task.checkCancellation()
          guard let offset = UInt32(exactly: field.body.count) else {
            throw ClientFailure.invalidResponse
          }
          var query = Chapchoo_Computers_WorkSessionTimelineMore()
          query.scope = request.scope
          query.ordinal = item.ordinal
          query.field = field.name
          query.offset = offset
          let piece = try await readWorkSessionField(query)
          guard piece.name == field.name, piece.totalBytes == field.totalBytes,
            !piece.body.isEmpty,
            Int64(piece.body.count) <= field.totalBytes - Int64(field.body.count)
          else { throw ClientFailure.invalidResponse }
          field.body.append(piece.body)
        }
        if field.name == "INSTRUCTION" {
          item.instructionText = String(decoding: field.body, as: UTF8.self)
        } else {
          fields.append(field)
        }
      }
      item.fields = fields
      page.items[index] = item
    }
    return page
  }

  func readWorkSessionField(
    _ request: Chapchoo_Computers_WorkSessionTimelineMore
  ) async throws -> Chapchoo_Computers_WorkSessionTimelineField {
    try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).readWorkSessionField(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).readWorkSessionField(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func instructWorkSession(
    _ request: Chapchoo_Computers_WorkSessionOwnerInstruction
  ) async throws -> Chapchoo_Computers_WorkSessionInstructionReceipt {
    try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).instructWorkSession(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).instructWorkSession(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func stopWorkSession(
    _ request: Chapchoo_Computers_WorkSessionOwnerStop
  ) async throws {
    _ = try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).stopWorkSession(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).stopWorkSession(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func getWorkSessionLimit(
    _ request: Chapchoo_Computers_AgentRequest
  ) async throws -> Chapchoo_Computers_WorkSessionLimitStatus {
    try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).getWorkSessionLimit(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).getWorkSessionLimit(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func setWorkSessionLimit(
    _ request: Chapchoo_Computers_WorkSessionOwnerLimit
  ) async throws -> Chapchoo_Computers_WorkSessionLimitStatus {
    try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).setWorkSessionLimit(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).setWorkSessionLimit(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func workSessionApprovals(
    _ request: Chapchoo_Computers_WorkSessionApprovalQuery
  ) async throws -> Chapchoo_Computers_WorkSessionLiveApprovals {
    do {
      return try await connection.call(credential) { rpc, headers in
        if self.isMac {
          return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc)
            .workSessionApprovals(
              request, metadata: headers, options: VerifiedConnection.deadline)
        }
        return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).workSessionApprovals(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
    } catch let failure as RPCError where failure.code == .unimplemented {
      return Chapchoo_Computers_WorkSessionLiveApprovals()
    }
  }

  func answerWorkSession(
    _ request: Chapchoo_Computers_WorkSessionOwnerAnswer
  ) async throws {
    _ = try await connection.call(credential) { rpc, headers in
      if self.isMac {
        return try await Chapchoo_Computers_LocalAgents.Client(wrapping: rpc).answerWorkSession(
          request, metadata: headers, options: VerifiedConnection.deadline)
      }
      return try await Chapchoo_Computers_Agents.Client(wrapping: rpc).answerWorkSession(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }

  func stopAllAgentWork(_ request: Chapchoo_Conversations_OwnerAllStopRequest) async throws {
    _ = try await connection.call(credential) { rpc, headers in
      try await Chapchoo_Conversations_Conversations.Client(wrapping: rpc).stopAllWork(
        request, metadata: headers, options: VerifiedConnection.deadline)
    }
  }
}
