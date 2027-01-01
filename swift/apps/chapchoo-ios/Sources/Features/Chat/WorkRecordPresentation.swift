import Foundation

struct WorkRecordPresentation {
  private struct ToolInput: Decodable {
    struct Arguments: Decodable {
      let message: String?
    }

    let server: String?
    let tool: String?
    let arguments: Arguments?
    let command: String?
    let cmd: String?
    let path: String?
    let filePath: String?
    let query: String?
    let pattern: String?
    let url: String?
    let mode: String?

    enum CodingKeys: String, CodingKey {
      case server, tool, arguments, command, cmd, path, query, pattern, url, mode
      case filePath = "file_path"
    }

    var subject: String? {
      command ?? cmd ?? path ?? filePath ?? query ?? pattern ?? url ?? mode
    }
  }

  private struct Location: Decodable {
    let path: String
  }

  let title: String
  let symbol: String
  let preview: String
  let status: String?
  let failed: Bool
  let publication: String?
  let command: String?
  let running: Bool
  let hasDetails: Bool
  let githubResult: LiveChatQuestion.Permission.GitHubComment?

  static func githubToolResult(_ fields: [AgentWorkField]) -> LiveChatQuestion.Permission
    .GitHubComment?
  {
    struct ToolOutput: Decodable {
      let githubCommentResult: LiveChatQuestion.Permission.GitHubComment
    }
    guard let output = fields.first(where: { $0.kind == .toolOutput }) else { return nil }
    do {
      let result = try JSONDecoder().decode(ToolOutput.self, from: Data(output.body.utf8))
      let comment = result.githubCommentResult
      return comment.targetURL != nil || comment.result?.beforeDispatch == true ? comment : nil
    } catch {
      return nil
    }
  }

  init(_ record: AgentWorkRecord, fields: [AgentWorkField], hasDetails: Bool = true) {
    func field(_ kind: Chapchoo_Conversations_RecordField) -> String? {
      fields.first { $0.kind == kind && !$0.body.isEmpty }?.body
    }

    let decoder = JSONDecoder()
    let input = field(.toolInput).flatMap {
      try? decoder.decode(ToolInput.self, from: Data($0.utf8))
    }
    self.hasDetails = hasDetails
    githubResult = Self.githubToolResult(fields)
    publication =
      record.metadata.kind == .tool && input?.server == "chapchoo" && input?.tool == "send"
      ? input?.arguments?.message : nil
    command = field(.kind) == "execute" ? (input?.command ?? input?.cmd) : nil
    running = field(.status) == "in_progress"
    let path = field(.locations).flatMap {
      (try? decoder.decode([Location].self, from: Data($0.utf8)))?.first?.path
    }
    let content = field(.content) ?? field(.description_)
    let capturedTitle = field(.title)
    var text = content
    switch record.metadata.kind {
    case .user:
      title = record.title
      symbol = "person"
    case .assistant:
      title = record.title
      symbol = "text.alignleft"
    case .tool:
      if let message = publication {
        title = String(localized: "Published message")
        symbol = "paperplane"
        text = message
      } else {
        let tool = Self.tool(field(.kind))
        switch capturedTitle {
        case "webSearch": title = String(localized: "Web search")
        case "imageView": title = String(localized: "Image viewed")
        default: title = field(.kind) == nil ? capturedTitle ?? tool.title : tool.title
        }
        symbol = tool.symbol
        text = command ?? path ?? input?.subject ?? content
      }
    case .thought:
      title = capturedTitle ?? record.title
      symbol = "sparkle"
      if content == nil && field(.status) == "completed" { text = String(localized: "No summary") }
    case .notice:
      switch capturedTitle {
      case "turn":
        title = String(localized: "Work")
        switch content {
        case "inProgress": text = String(localized: "Started")
        case "completed": text = String(localized: "Completed")
        case "failed": text = String(localized: "Failed")
        case "interrupted": text = String(localized: "Interrupted")
        default: break
        }
      case "thread/status/changed":
        title = String(localized: "Idle")
        text = nil
      case "contextCompaction": title = String(localized: "Context compacted")
      case "plan": title = String(localized: "Plan")
      default:
        if record.metadata.nativeID.hasPrefix("app-server:") {
          title = String(localized: "Other event")
          text = capturedTitle
        } else {
          title = capturedTitle ?? record.title
        }
      }
      symbol = "square.stack"
    case .plan:
      title = capturedTitle ?? record.title
      symbol = "checklist"
    case .terminal:
      title = capturedTitle ?? record.title
      symbol = "terminal"
    default:
      title = capturedTitle ?? record.title
      symbol = "text.bubble"
    }
    preview = Self.plainText(text ?? "")
    failed = field(.status) == "failed"
    switch field(.status) {
    case "pending": status = String(localized: "Pending")
    case "in_progress": status = String(localized: "Working")
    case "completed": status = String(localized: "Completed")
    case "failed": status = String(localized: "Failed")
    default: status = nil
    }
  }

  private static func plainText(_ value: String) -> String {
    let opening = String(value.prefix(512))
    let text = MarkdownDocument(opening).plainText
    return String(text.split(whereSeparator: \.isWhitespace).joined(separator: " ").prefix(180))
  }

  private static func tool(_ kind: String?) -> (title: String, symbol: String) {
    switch kind {
    case "read": (String(localized: "Read"), "doc.text")
    case "edit": (String(localized: "Edit"), "pencil")
    case "delete": (String(localized: "Delete"), "trash")
    case "move": (String(localized: "Move"), "arrow.right")
    case "search": (String(localized: "Search"), "magnifyingglass")
    case "execute": (String(localized: "Run Command"), "terminal")
    case "think": (String(localized: "Think"), "sparkle")
    case "fetch": (String(localized: "Fetch"), "arrow.down")
    case "switch_mode": (String(localized: "Switch Mode"), "arrow.left.arrow.right")
    default: (String(localized: "Tool"), "wrench")
    }
  }
}
