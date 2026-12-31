import CryptoKit
import Foundation

struct StoredChatFile: Codable, Sendable {
  let id: UUID
  let name: String
  let size: Int
}

struct StoredChatAttempt: Codable, Sendable {
  var draft: PreparedInput
  let bubbleID: String
  let files: [StoredChatFile]
  var removalRequested = false

  static func latestByBubble(_ entries: [Self]) -> [Self] {
    var seen: Set<String> = []
    return entries.sorted { $0.draft.expiresAt > $1.draft.expiresAt }
      .filter { seen.insert($0.bubbleID).inserted }
      .reversed()
  }
}

/// Owns only pre-admission recovery. Server-owned payloads use the retained input API.
actor ChatAttemptStorage {
  private let byteLimit = 256 * 1024 * 1024
  private let attemptLimit = 32
  private var reconciled = false
  private let directory = URL.applicationSupportDirectory.appending(
    path: "ChapchooChatAttempts", directoryHint: .isDirectory)

  func pin(_ source: URL, name: String, size: Int, scope: AgentReadScope) throws -> StoredChatFile {
    reconcilePins()
    let bytes = try Data(contentsOf: source, options: .mappedIfSafe)
    guard bytes.count == size, size >= 0, size <= ChatUpload.byteLimit else {
      throw UploadIssue.reselect
    }
    let file = StoredChatFile(id: UUID(), name: name, size: size)
    try write(bytes, to: path(file, scope: scope))
    return file
  }

  func file(_ entry: StoredChatFile, scope: AgentReadScope) throws -> URL {
    let url = try path(entry, scope: scope)
    let value = try url.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey])
    guard value.isRegularFile == true, value.fileSize == entry.size else {
      throw UploadIssue.reselect
    }
    return url
  }

  func save(_ attempt: StoredChatAttempt, scope: AgentReadScope) throws {
    try Task.checkCancellation()
    let url = try path(attempt.draft.requestID, scope: scope)
    let entries = try index(scope)
    guard entries.count < attemptLimit || FileManager.default.fileExists(atPath: url.path) else {
      throw UploadIssue.failed
    }
    for entry in attempt.files { _ = try file(entry, scope: scope) }
    try write(JSONEncoder().encode(attempt), to: url)
  }

  func attempts(_ scope: AgentReadScope) throws -> [StoredChatAttempt] {
    reconcilePins()
    return try index(scope).compactMap { path in
      try? JSONDecoder().decode(StoredChatAttempt.self, from: Data(contentsOf: path))
    }
  }

  func remove(_ requestID: String, scope: AgentReadScope) throws {
    let url = try path(requestID, scope: scope)
    guard FileManager.default.fileExists(atPath: url.path) else { return }
    let item = try JSONDecoder().decode(StoredChatAttempt.self, from: Data(contentsOf: url))
    try FileManager.default.removeItem(at: url)
    let referenced = Set(try attempts(scope).flatMap(\.files).map(\.id))
    for entry in item.files where !referenced.contains(entry.id) {
      discard(try path(entry, scope: scope))
    }
  }

  func handOff(_ attempt: StoredChatAttempt, scope: AgentReadScope) throws {
    for saved in try attempts(scope)
    where saved.bubbleID == attempt.bubbleID
      && saved.draft.expiresAt <= attempt.draft.expiresAt
    {
      try remove(saved.draft.requestID, scope: scope)
    }
  }

  func discardUnownedFiles(_ entries: [StoredChatFile], scope: AgentReadScope) {
    guard let attempts = try? attempts(scope) else { return }
    let referenced = Set(attempts.flatMap(\.files).map(\.id))
    for entry in entries where !referenced.contains(entry.id) {
      discard(entry, scope: scope)
    }
  }

  func discard(_ entry: StoredChatFile, scope: AgentReadScope) {
    if let url = try? path(entry, scope: scope) { discard(url) }
  }

  func clear(_ scope: AgentReadScope) {
    if let url = try? agentDirectory(scope) { discard(url) }
  }

  func clear(_ session: SessionScope) {
    if let url = try? sessionDirectory(session) { discard(url) }
  }

  private func reconcilePins() {
    guard !reconciled else { return }
    reconciled = true
    guard let files = FileManager.default.enumerator(at: directory, includingPropertiesForKeys: nil)
    else { return }
    var candidates: [URL] = []
    var referenced: Set<URL> = []
    var uncertain: Set<URL> = []
    for case let url as URL in files {
      let parent = url.deletingLastPathComponent()
      switch url.pathExtension {
      case "file":
        candidates.append(url)
      case "attempt":
        guard let data = try? Data(contentsOf: url),
          let attempt = try? JSONDecoder().decode(StoredChatAttempt.self, from: data)
        else {
          uncertain.insert(parent)
          continue
        }
        for entry in attempt.files {
          referenced.insert(parent.appending(path: entry.id.uuidString + ".file"))
        }
      default:
        break
      }
    }
    for url in candidates
    where !referenced.contains(url)
      && !uncertain.contains(url.deletingLastPathComponent())
    {
      discard(url)
    }
  }

  private func discard(_ url: URL) {
    try? FileManager.default.removeItem(at: url)
  }

  private func index(_ scope: AgentReadScope) throws -> [URL] {
    let url = try agentDirectory(scope)
    guard FileManager.default.fileExists(atPath: url.path) else { return [] }
    return try FileManager.default.contentsOfDirectory(at: url, includingPropertiesForKeys: nil)
      .filter { $0.pathExtension == "attempt" }
  }

  private func write(_ data: Data, to path: URL) throws {
    let manager = FileManager.default
    let existing = (try? path.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
    let files = manager.enumerator(
      at: directory, includingPropertiesForKeys: [.fileSizeKey, .isRegularFileKey])
    var occupied = 0
    while let url = files?.nextObject() as? URL {
      let value = try url.resourceValues(forKeys: [.fileSizeKey, .isRegularFileKey])
      if value.isRegularFile == true { occupied += value.fileSize ?? 0 }
    }
    guard data.count <= byteLimit - occupied + existing else { throw UploadIssue.totalSize }
    try manager.createDirectory(
      at: path.deletingLastPathComponent(), withIntermediateDirectories: true)
    var root = directory
    var values = URLResourceValues()
    values.isExcludedFromBackup = true
    try root.setResourceValues(values)
    try data.write(to: path, options: [.atomic, .completeFileProtection])
  }

  private func path(_ entry: StoredChatFile, scope: AgentReadScope) throws -> URL {
    try agentDirectory(scope).appending(path: entry.id.uuidString + ".file")
  }

  private func path(_ requestID: String, scope: AgentReadScope) throws -> URL {
    try agentDirectory(scope).appending(path: name(requestID) + ".attempt")
  }

  private func agentDirectory(_ scope: AgentReadScope) throws -> URL {
    try sessionDirectory(scope.session).appending(path: name(scope), directoryHint: .isDirectory)
  }

  private func sessionDirectory(_ session: SessionScope) throws -> URL {
    try directory.appending(path: name(session), directoryHint: .isDirectory)
  }

  private func name(_ value: some Encodable) throws -> String {
    let encoder = JSONEncoder()
    encoder.outputFormatting = .sortedKeys
    return SHA256.hash(data: try encoder.encode(value)).map { String(format: "%02x", $0) }.joined()
  }
}
