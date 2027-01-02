import Foundation
import GRPCCore
import SwiftProtobuf

struct LiveChatQuestion: Identifiable, Sendable {
  struct PermissionOption: Decodable, Identifiable, Sendable {
    let optionId: String
    let name: String
    let kind: String
    var id: String { optionId }
  }

  struct Permission: Decodable, Sendable {
    struct GitHubComment: Decodable, Sendable {
      enum Result: String, Decodable, Sendable {
        case posted, providerError, verificationFailed, authenticationRequired, cancelled

        var beforeDispatch: Bool {
          self == .authenticationRequired || self == .cancelled
        }
      }

      let login: String?
      let repository: String?
      let number: Int?
      let pullRequest: Bool?
      let url: URL?
      let body: String
      let commentId: String?
      let result: Result?

      var targetURL: URL? {
        guard let number, number > 0, let repository, let pullRequest, let url,
          url.scheme == "https",
          url.host() == "github.com",
          url.user() == nil,
          url.password() == nil,
          url.port == nil,
          url.query() == nil,
          url.fragment() == nil
        else { return nil }
        let segments = repository.split(separator: "/", omittingEmptySubsequences: false)
        guard segments.count == 2, segments.allSatisfy({ !$0.isEmpty && $0 != "." && $0 != ".." })
        else { return nil }
        let target = pullRequest ? "pull" : "issues"
        guard url.path() == "/\(repository)/\(target)/\(number)" else { return nil }
        if let commentId {
          guard let id = UInt64(commentId), id > 0,
            var components = URLComponents(url: url, resolvingAgainstBaseURL: false)
          else { return nil }
          components.fragment = "issuecomment-\(id)"
          return components.url
        }
        return url
      }
    }

    struct Subject: Decodable, Sendable {
      struct ToolCall: Decodable, Sendable {
        struct Location: Decodable, Sendable {
          let path: String
          let line: Int?
        }

        let title: String?
        let content: [ContentPart]?
        let locations: [Location]?
      }

      let command: String?
      let cwd: String?
      let toolCall: ToolCall?
    }

    indirect enum ContentPart: Decodable, Sendable {
      case text(String)
      case diff(path: String, old: String?, new: String)
      case image(Data)
      case resource(title: String, text: String?)
      case unavailable

      private enum CodingKeys: String, CodingKey {
        case type, content, text, path, oldText, newText, data, title, name, uri, resource
      }

      private struct Resource: Decodable {
        let uri: String
        let text: String?
      }

      init(from decoder: any Swift.Decoder) throws {
        if let scalar = try? decoder.singleValueContainer().decode(String.self) {
          self = .text(scalar)
          return
        }
        let value = try decoder.container(keyedBy: CodingKeys.self)
        switch try value.decodeIfPresent(String.self, forKey: .type) {
        case "content":
          self = try value.decode(Self.self, forKey: .content)
        case "text":
          self = .text(try value.decode(String.self, forKey: .text))
        case "diff":
          self = .diff(
            path: try value.decode(String.self, forKey: .path),
            old: try value.decodeIfPresent(String.self, forKey: .oldText),
            new: try value.decode(String.self, forKey: .newText))
        case "image":
          let encoded = try value.decode(String.self, forKey: .data)
          if encoded.utf8.count <= 1_400_000, let bytes = Data(base64Encoded: encoded) {
            self = .image(bytes)
          } else {
            self = .unavailable
          }
        case "resource":
          let resource = try value.decode(Resource.self, forKey: .resource)
          self = .resource(title: resource.uri, text: resource.text)
        case "resource_link":
          let title = try value.decodeIfPresent(String.self, forKey: .title)
          let uri = try value.decode(String.self, forKey: .uri)
          self = .resource(title: title ?? uri, text: title == nil ? nil : uri)
        default:
          self = .unavailable
        }
      }
    }

    let sessionId: String
    let title: String
    let description: String?
    let options: [PermissionOption]
    let subject: Subject?
    let githubComment: GitHubComment?
  }

  struct Form: Decodable, Sendable {
    let sessionId: String
    let message: String
    let requestedSchema: Schema
  }

  struct Schema: Decodable, Sendable {
    let title: String?
    let description: String?
    let required: [String]?
    let properties: [String: Property]
  }

  struct Choice: Decodable, Hashable, Sendable {
    let value: String
    let label: String

    private enum CodingKeys: String, CodingKey {
      case value = "const"
      case label = "title"
    }
  }

  struct Items: Decodable, Sendable {
    let choices: [String]?
    let anyOf: [Choice]?
    enum CodingKeys: String, CodingKey {
      case choices = "enum"
      case anyOf
    }
  }

  struct Property: Decodable, Sendable {
    enum Kind: String, Decodable, Sendable {
      case string, boolean, number, integer, array, unsupported

      init(from decoder: any Swift.Decoder) throws {
        let name = try decoder.singleValueContainer().decode(String.self)
        self = Self(rawValue: name) ?? .unsupported
      }
    }

    let type: Kind?
    let title: String?
    let description: String?
    let choices: [String]?
    let oneOf: [Choice]?
    let items: Items?
    let minimum: Double?
    let maximum: Double?
    let minLength: Int?
    let maxLength: Int?
    let minItems: Int?
    let maxItems: Int?

    enum CodingKeys: String, CodingKey {
      case type, title, description, oneOf, items, minimum, maximum, minLength, maxLength, minItems,
        maxItems
      case choices = "enum"
    }
  }

  enum Content: Sendable {
    case permission(Permission)
    case form(Form)
  }

  let token: String
  let content: Content
  let target: Chapchoo_Conversations_NativeTarget
  let conversationID: String
  var occurrenceID: String? = nil
  var id: String { token }
}

struct AgentWorkRecord: Identifiable, Sendable {
  let metadata: Chapchoo_Conversations_RecordMetadata
  var id: String { "\(metadata.anchor.ordinal)-\(metadata.anchor.index)" }
  var title: String { recordTitle(metadata.kind) }
}

struct AgentWorkField: Identifiable, Sendable {
  let kind: Chapchoo_Conversations_RecordField
  let body: String
  var id: Chapchoo_Conversations_RecordField { kind }
}

struct AgentExecutionSettings: Sendable {
  let model: Chapchoo_Conversations_OwnerConversationModel
  let supply: Chapchoo_Conversations_SavedSupply
  let appliedSupply: Chapchoo_Conversations_HarnessSupply?
  let instructions: String?
}

enum ExecutionModelEdit: Sendable {
  case model(id: String, effort: String?, speed: Chapchoo_Conversations_ModelSpeed?)
  case permission(Chapchoo_Conversations_PermissionMode)

  func request(
    agentID: String, current: Chapchoo_Conversations_OwnerConversationModel, requestID: String
  ) throws -> Chapchoo_Conversations_OwnerModelSave {
    guard current.hasTarget else { throw ClientFailure.unavailable }
    var request = Chapchoo_Conversations_OwnerModelSave()
    request.agentID = agentID
    request.requestID = requestID
    request.target = current.target
    if current.hasSavedRequestID { request.expectedRequestID = current.savedRequestID }
    switch self {
    case .model(let id, let effort, let speed):
      request.modelID = id
      if let effort { request.tuning.effort = effort }
      if let speed { request.tuning.speed = speed }
    case .permission(let mode):
      request.tuning.permissionMode = mode
    }
    return request
  }

  func apply(
    _ receipt: Chapchoo_Conversations_ModelSaveReceipt,
    to current: Chapchoo_Conversations_OwnerConversationModel
  ) throws -> Chapchoo_Conversations_OwnerConversationModel {
    var result = current
    result.savedRequestID = receipt.requestID
    switch self {
    case .model(let id, _, _):
      guard receipt.hasModel, receipt.model.id == id,
        let choice = current.options.choices.first(where: { $0.id == id })
      else { throw ClientFailure.invalidResponse }
      result.current = choice
      result.clearRecovery()
      if receipt.tuning.hasEffort {
        result.savedTuning.effort = receipt.tuning.effort
      } else {
        result.savedTuning.clearEffort()
      }
      if receipt.tuning.hasSpeed {
        result.savedTuning.speed = receipt.tuning.speed
      } else {
        result.savedTuning.clearSpeed()
      }
    case .permission(let mode):
      guard receipt.tuning.hasPermissionMode, receipt.tuning.permissionMode == mode
      else { throw ClientFailure.invalidResponse }
      result.savedTuning.permissionMode = mode
    }
    return result
  }
}

extension ActiveClient {
  func liveQuestions(_ snapshot: ChatSnapshot) async throws -> [LiveChatQuestion] {
    let observed = snapshot.conversation.observedNative
    guard snapshot.conversation.hasObservedNative, observed.hasTarget,
      !snapshot.capture.conversationID.isEmpty
    else { return [] }
    return try await connection.call(credential) { rpc, headers in
      let api = Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
      var request = Chapchoo_Conversations_OwnerLiveRequests()
      request.agentID = snapshot.record.agent.id
      request.conversationID = snapshot.capture.conversationID
      request.target = observed.target
      let live: Chapchoo_Conversations_LiveRequestList = try await api.liveRequests(
        request, metadata: headers, options: VerifiedConnection.deadline)
      var output: [LiveChatQuestion] = []
      for item in live.requests where !item.hasAnswerRequestID {
        var record = Chapchoo_Conversations_OwnerFieldsRequest()
        record.source = recordSource(snapshot)
        record.kind = .request
        record.nativeID = item.occurrence.occurrenceID
        let fields: Chapchoo_Conversations_RecordFields = try await api.fields(
          record, metadata: headers, options: VerifiedConnection.deadline)
        guard let metadata = fields.fields.first(where: { $0.field == .request }) else { continue }
        let bytes = try await readRecordField(
          record, metadata: metadata, api: api, headers: headers)
        let content = try decodeQuestion(
          item, bytes: bytes, session: observed.target.nativeSessionID)
        output.append(
          LiveChatQuestion(
            token: item.responderToken, content: content, target: observed.target,
            conversationID: snapshot.capture.conversationID,
            occurrenceID: item.occurrence.occurrenceID
          ))
      }
      return output
    }
  }

  func submitAnswer(
    _ answer: Chapchoo_Conversations_TypedAnswer, to question: LiveChatQuestion, agent: ClientAgent
  ) async throws {
    let bytes = try answer.serializedData()
    guard let length = UInt32(exactly: bytes.count), length > 0 else {
      throw ClientFailure.invalidResponse
    }
    try await connection.call(credential) { rpc, headers in
      let api = Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
      var request = Chapchoo_Conversations_OwnerAnswerPiece()
      request.agentID = agent.id
      request.conversationID = question.conversationID
      request.requestID = UUID().uuidString
      request.target = question.target
      request.responderToken = question.token
      request.totalBytes = length
      var offset = 0
      do {
        while offset < bytes.count {
          let end = min(offset + 32_768, bytes.count)
          request.offset = UInt32(offset)
          request.content = bytes.subdata(in: offset..<end)
          let status: Chapchoo_Conversations_OwnerAnswerProgress = try await api.submitAnswer(
            request, metadata: headers, options: VerifiedConnection.deadline)
          if case .accepted(let receipt) = status.outcome {
            guard end == bytes.count, receipt.requestID == request.requestID else {
              throw ClientFailure.invalidResponse
            }
            return
          }
          guard case .uploading = status.outcome else { throw ClientFailure.invalidResponse }
          offset = end
        }
        throw ClientFailure.invalidResponse
      } catch let error where uncertainClientResult(error) {
        var lookup = Chapchoo_Conversations_OwnerAnswerResultRequest()
        lookup.agentID = agent.id
        lookup.conversationID = question.conversationID
        lookup.requestID = request.requestID
        let status: Chapchoo_Conversations_OwnerAnswerStatus = try await api.answerResult(
          lookup, metadata: headers, options: VerifiedConnection.deadline)
        guard status.hasAcceptance else { throw error }
      }
    }
  }

  func workRecords(
    _ snapshot: ChatSnapshot, before: Chapchoo_Conversations_RecordAnchor?, limit: UInt32
  ) async throws -> [AgentWorkRecord] {
    guard snapshot.capture.hasSnapshotID else { return [] }
    return try await connection.call(credential) { rpc, headers in
      let api = Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
      var request = Chapchoo_Conversations_OwnerRecordsRequest()
      request.source = recordSource(snapshot)
      request.limit = limit
      if let before { request.before = before }
      let region: Chapchoo_Conversations_RecordRegion = try await api.records(
        request, metadata: headers, options: VerifiedConnection.deadline)
      return region.records.map(AgentWorkRecord.init)
    }
  }

  func workRecordFields(
    _ item: AgentWorkRecord, in snapshot: ChatSnapshot, preview: Bool = false
  ) async throws -> (fields: [AgentWorkField], hasDetails: Bool) {
    try await connection.call(credential) { rpc, headers in
      let api = Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
      var record = Chapchoo_Conversations_OwnerFieldsRequest()
      record.source = recordSource(snapshot)
      record.kind = item.metadata.kind
      record.nativeID = item.metadata.nativeID
      let available: Chapchoo_Conversations_RecordFields = try await api.fields(
        record, metadata: headers, options: VerifiedConnection.deadline)
      guard Set(available.fields.map(\.field)).count == available.fields.count else {
        throw ClientFailure.invalidResponse
      }
      let previewFields: Set<Chapchoo_Conversations_RecordField> = [
        .title, .kind, .status, .content, .description_, .locations, .toolInput,
      ]
      var fields: [AgentWorkField] = []
      for field in available.fields where field.totalBytes > 0 {
        if preview, !previewFields.contains(field.field) {
          guard field.field == .toolOutput, field.totalBytes <= 32_768,
            fields.contains(where: { $0.kind == .description_ && $0.body == "GitHub comment" })
          else { continue }
        }
        let bytes = try await readRecordField(
          record, metadata: field, api: api, headers: headers, limit: preview ? 32_768 : nil)
        let content = presentRecordField(bytes, kind: field.field, preview: preview)
        if !content.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
          fields.append(AgentWorkField(kind: field.field, body: content))
        }
      }
      let unread = available.fields.contains {
        $0.totalBytes > 0 && !previewFields.contains($0.field)
      }
      return (fields, !fields.isEmpty || (preview && unread))
    }
  }

  func stopAgentWork(_ snapshot: ChatSnapshot) async throws {
    let live = snapshot.conversation.observedNative
    guard live.hasTarget, live.hasWorkID else { throw ClientFailure.unavailable }
    try await connection.call(credential) { rpc, headers in
      let api = Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
      var request = Chapchoo_Conversations_OwnerStopRequest()
      request.agentID = snapshot.record.agent.id
      request.conversationID = snapshot.capture.conversationID
      request.requestID = UUID().uuidString
      request.target.source = live.target
      request.target.workID = live.workID
      do {
        let _: Chapchoo_Conversations_StopReceipt = try await api.stop(
          request, metadata: headers, options: VerifiedConnection.deadline)
      } catch let error where uncertainClientResult(error) {
        var lookup = Chapchoo_Conversations_OwnerStopResultRequest()
        lookup.agentID = request.agentID
        lookup.conversationID = request.conversationID
        lookup.requestID = request.requestID
        let outcome: Chapchoo_Conversations_OptionalStopReceipt = try await api.stopResult(
          lookup, metadata: headers, options: VerifiedConnection.deadline)
        guard outcome.hasReceipt else { throw error }
      }
    }
  }

  func executionSettings(_ snapshot: ChatSnapshot) async throws -> AgentExecutionSettings {
    try await connection.call(credential) { rpc, headers in
      let api = Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
      let request = conversationRequest(snapshot.record.agent.id)
      let options = VerifiedConnection.deadline
      async let model: Chapchoo_Conversations_OwnerConversationModel = api.model(
        request, metadata: headers, options: options)
      async let supply: Chapchoo_Conversations_SavedSupply =
        self.isMac
        ? .init()
        : api.getSupply(
          request, metadata: headers, options: options)
      async let prompt: Chapchoo_Conversations_CurrentSystemPrompt = api.systemPrompt(
        request, metadata: headers, options: options)
      let (selection, saved, applied) = try await (model, supply, prompt)
      let observation = snapshot.conversation.observedNative
      return AgentExecutionSettings(
        model: selection, supply: saved,
        appliedSupply: observation.hasAppliedSupply ? observation.appliedSupply : nil,
        instructions: applied.hasPrompt ? applied.prompt.renderedDocument : nil
      )
    }
  }

  func saveExecutionModel(
    agent: ClientAgent, model: Chapchoo_Conversations_OwnerConversationModel,
    edit: ExecutionModelEdit
  ) async throws -> Chapchoo_Conversations_OwnerConversationModel {
    let request = try edit.request(
      agentID: agent.id, current: model, requestID: UUID().uuidString)
    let receipt: Chapchoo_Conversations_ModelSaveReceipt = try await connection.call(credential) {
      rpc, headers in
      let api = Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
      do {
        return try await api.saveModel(
          request, metadata: headers, options: VerifiedConnection.deadline)
      } catch let error where uncertainClientResult(error) {
        var lookup = Chapchoo_Conversations_OwnerModelSaveResult()
        lookup.agentID = request.agentID
        lookup.requestID = request.requestID
        let outcome: Chapchoo_Conversations_OptionalModelSaveReceipt =
          try await api.modelSaveResult(
            lookup, metadata: headers, options: VerifiedConnection.deadline)
        guard outcome.hasReceipt else { throw error }
        return outcome.receipt
      }
    }
    guard receipt.requestID == request.requestID else { throw ClientFailure.invalidResponse }
    return try edit.apply(receipt, to: model)
  }

  func saveExecutionSupply(
    agent: ClientAgent, settings: AgentExecutionSettings,
    supply: Chapchoo_Conversations_HarnessSupply
  ) async throws {
    try await connection.call(credential) { rpc, headers in
      let api = Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
      var request = Chapchoo_Conversations_SaveSupplyRequest()
      request.agentID = agent.id
      request.requestID = UUID().uuidString
      if settings.supply.hasRequestID { request.expectedRequestID = settings.supply.requestID }
      request.supply = supply
      do {
        let _: Chapchoo_Conversations_SavedSupply = try await api.saveSupply(
          request, metadata: headers, options: VerifiedConnection.deadline)
      } catch let error where uncertainClientResult(error) {
        var lookup = Chapchoo_Conversations_SupplySaveResultRequest()
        lookup.agentID = request.agentID
        lookup.requestID = request.requestID
        let outcome: Chapchoo_Conversations_OptionalSavedSupply = try await api.supplySaveResult(
          lookup, metadata: headers, options: VerifiedConnection.deadline)
        guard outcome.hasReceipt else { throw error }
      }
    }
  }
}

private func recordSource(_ snapshot: ChatSnapshot) -> Chapchoo_Conversations_RecordSource {
  var source = Chapchoo_Conversations_RecordSource()
  source.agentID = snapshot.record.agent.id
  source.conversationID = snapshot.capture.conversationID
  source.snapshotID = snapshot.capture.snapshotID
  return source
}

private func readRecordField(
  _ record: Chapchoo_Conversations_OwnerFieldsRequest,
  metadata: Chapchoo_Conversations_FieldMetadata,
  api: Chapchoo_Conversations_Conversations.Client<ServerTransport>, headers: Metadata,
  limit: Int? = nil
) async throws -> Data {
  guard metadata.totalBytes >= 0, metadata.totalBytes <= UInt32.max else {
    throw ClientFailure.invalidResponse
  }
  var request = Chapchoo_Conversations_OwnerFieldRead()
  request.record = record
  request.field = metadata.field
  request.updatedOrdinal = metadata.updatedOrdinal
  let extent = min(Int(metadata.totalBytes), limit ?? Int(metadata.totalBytes))
  var bytes = Data()
  while bytes.count < extent {
    request.offset = UInt32(bytes.count)
    request.length = UInt32(min(32_768, extent - bytes.count))
    let chunk: Chapchoo_Conversations_FieldChunk = try await api.readField(
      request, metadata: headers, options: VerifiedConnection.deadline)
    guard chunk.offset == bytes.count, chunk.totalBytes == metadata.totalBytes,
      !chunk.content.isEmpty, bytes.count + chunk.content.count <= extent
    else { throw ClientFailure.invalidResponse }
    bytes.append(chunk.content)
  }
  if extent < metadata.totalBytes {
    guard let lastLine = bytes.lastIndex(of: 10) else { return Data() }
    bytes.removeSubrange((lastLine + 1)..<bytes.endIndex)
  }
  return bytes
}

private func decodeQuestion(
  _ request: Chapchoo_Conversations_LiveRequest, bytes: Data, session: String
) throws -> LiveChatQuestion.Content {
  try decodeLiveQuestion(request.kind, bytes: bytes, session: session)
}

func decodeLiveQuestion(
  _ kind: Chapchoo_Conversations_RequestKind, bytes: Data, session: String?
) throws -> LiveChatQuestion.Content {
  guard let first = bytes.split(separator: 10).last else { throw ClientFailure.invalidResponse }
  let decoder = JSONDecoder()
  switch kind {
  case .permission:
    let value = try decoder.decode(LiveChatQuestion.Permission.self, from: Data(first))
    guard session == nil || value.sessionId == session,
      Set(value.options.map(\.id)).count == value.options.count
    else { throw ClientFailure.invalidResponse }
    return .permission(value)
  case .form:
    let value = try decoder.decode(LiveChatQuestion.Form.self, from: Data(first))
    guard session == nil || value.sessionId == session,
      value.requestedSchema.properties.count <= 64,
      (value.requestedSchema.required ?? []).allSatisfy({
        guard let kind = value.requestedSchema.properties[$0]?.type else { return false }
        return kind != .unsupported
      })
    else { throw ClientFailure.invalidResponse }
    return .form(value)
  default:
    throw ClientFailure.invalidResponse
  }
}

private struct RecordText: Decodable {
  let text: String?
  let title: String?
  let path: String?
}

private func presentRecordField(
  _ bytes: Data, kind: Chapchoo_Conversations_RecordField, preview: Bool
) -> String {
  let decoder = JSONDecoder()
  let lines = bytes.split(separator: 10)
  switch kind {
  case .toolInput, .toolOutput, .locations:
    return lines.last.map { String(decoding: $0, as: UTF8.self) } ?? ""
  case .title, .status, .kind:
    return lines.last.flatMap { try? decoder.decode(String.self, from: Data($0)) } ?? ""
  case .content, .description_:
    return lines.compactMap { line in
      let data = Data(line)
      if let text = try? decoder.decode(String.self, from: data) { return text }
      if let value = try? decoder.decode(RecordText.self, from: data),
        let text = value.text ?? value.title ?? value.path
      {
        return text
      }
      return preview ? nil : String(decoding: line, as: UTF8.self)
    }.joined(separator: kind == .content ? "" : "\n")
  default:
    return lines.map { String(decoding: $0, as: UTF8.self) }.joined(separator: "\n")
  }
}

private func recordTitle(_ kind: Chapchoo_Conversations_RecordKind) -> String {
  switch kind {
  case .user: String(localized: "You")
  case .assistant: String(localized: "Output")
  case .thought: String(localized: "Thinking")
  case .tool: String(localized: "Tool")
  case .plan: String(localized: "Plan")
  case .terminal: String(localized: "Terminal")
  case .request: String(localized: "Request")
  case .state: String(localized: "State")
  default: String(localized: "Record")
  }
}
