import CryptoKit
import Foundation
import Observation
import Security

struct AgentReadScope: Codable, Hashable, Sendable {
  let session: SessionScope
  let workspaceID: String
  let agentID: String

  init(_ active: ActiveClient, agent: ClientAgent) {
    self.init(active, agentID: agent.id)
  }

  init(_ active: ActiveClient, agentID: String) {
    self.init(session: active.scope, workspaceID: active.workspace.id, agentID: agentID)
  }

  init(session: SessionScope, workspaceID: String, agentID: String) {
    self.session = session
    self.workspaceID = workspaceID
    self.agentID = agentID
  }
}

struct ChatReadState: Sendable {
  var conversationID: String?
  var messages: [ChatMessage] = []
  var draft = ""
  var uploads: [ChatUpload] = []
  var firstVisibleID: String?
  var loaded = false
  var outgoing: [OutgoingMessage] = []
}

@MainActor
@Observable
final class ClientReadStore {
  struct WorkspaceKey: Hashable {
    let session: SessionScope
    let workspaceID: String
  }

  private var chat: [AgentReadScope: ChatReadState] = [:]
  private var workspace: [WorkspaceKey: [ClientAgent]] = [:]
  private let cache = EncryptedChatCache()
  let attempts = ChatAttemptStorage()
  private var outgoing: [AgentReadScope: [OutgoingMessage]] = [:]
  private struct InputAction {
    let owner: UUID
    var task: Task<Void, Never>?
  }
  private var activeInputs: [AgentReadScope: [String: InputAction]] = [:]

  func inputBusy(_ scope: AgentReadScope, _ bubbleID: String) -> Bool {
    activeInputs[scope]?[bubbleID] != nil
  }

  func beginInput(_ scope: AgentReadScope, _ bubbleID: String) -> UUID? {
    guard !inputBusy(scope, bubbleID) else { return nil }
    let owner = UUID()
    activeInputs[scope, default: [:]][bubbleID] = InputAction(owner: owner)
    return owner
  }

  func trackInput(
    _ task: Task<Void, Never>, scope: AgentReadScope, bubbleID: String, owner: UUID
  ) {
    guard activeInputs[scope]?[bubbleID]?.owner == owner else {
      task.cancel()
      return
    }
    activeInputs[scope]?[bubbleID]?.task = task
  }

  func finishInput(_ scope: AgentReadScope, _ bubbleID: String, owner: UUID) {
    guard activeInputs[scope]?[bubbleID]?.owner == owner else { return }
    activeInputs[scope]?.removeValue(forKey: bubbleID)
    if activeInputs[scope]?.isEmpty == true { activeInputs.removeValue(forKey: scope) }
  }

  func cancelInput(_ scope: AgentReadScope, _ bubbleID: String, owner: UUID) {
    guard let action = activeInputs[scope]?[bubbleID], action.owner == owner else { return }
    finishInput(scope, bubbleID, owner: owner)
    action.task?.cancel()
  }

  func outgoingMessages(_ scope: AgentReadScope) -> [OutgoingMessage] {
    outgoing[scope] ?? []
  }

  func updateOutgoing(_ scope: AgentReadScope, _ update: (inout [OutgoingMessage]) -> Void) {
    update(&outgoing[scope, default: []])
  }
  private var cacheWrites: [AgentReadScope: Task<Void, Never>] = [:]

  func cachedPage(_ scope: AgentReadScope) async -> ChatMessagePage? {
    await cache.page(scope)
  }

  func storeVerifiedPage(_ page: ChatMessagePage, scope: AgentReadScope) {
    cacheWrites[scope]?.cancel()
    cacheWrites[scope] = Task {
      await cache.store(page, scope: scope)
      if !Task.isCancelled { cacheWrites.removeValue(forKey: scope) }
    }
  }

  subscript(_ scope: AgentReadScope) -> ChatReadState {
    get { chat[scope] ?? ChatReadState() }
    set { chat[scope] = newValue }
  }

  subscript(_ active: ActiveClient) -> [ClientAgent]? {
    get { workspace[WorkspaceKey(session: active.scope, workspaceID: active.workspace.id)] }
    set {
      workspace[WorkspaceKey(session: active.scope, workspaceID: active.workspace.id)] = newValue
    }
  }

  private func cancelInputTasks(_ scope: AgentReadScope) {
    guard let actions = activeInputs.removeValue(forKey: scope) else { return }
    for action in actions.values { action.task?.cancel() }
  }

  func clear(_ scope: AgentReadScope) {
    chat.removeValue(forKey: scope)
    outgoing.removeValue(forKey: scope)
    cancelInputTasks(scope)
    cacheWrites.removeValue(forKey: scope)?.cancel()
    Task {
      await cache.clear(scope)
      await attempts.clear(scope)
    }
  }

  func clear(_ session: SessionScope) {
    for key in cacheWrites.keys.filter({ $0.session == session }) {
      cacheWrites.removeValue(forKey: key)?.cancel()
    }
    for scope in activeInputs.keys.filter({ $0.session == session }) {
      cancelInputTasks(scope)
    }
    chat = chat.filter { $0.key.session != session }
    outgoing = outgoing.filter { $0.key.session != session }
    workspace = workspace.filter { $0.key.session != session }
    Task {
      await cache.clear(session)
      await attempts.clear(session)
    }
  }
}

actor EncryptedChatCache {
  private let maxPageBytes = 2 * 1024 * 1024
  private let maxCacheBytes = 64 * 1024 * 1024
  private let maxAge: TimeInterval = 7 * 24 * 60 * 60
  private let keyService = "com.chapchoo.ios.chat-cache.v1"

  func page(_ scope: AgentReadScope) -> ChatMessagePage? {
    do {
      let url = try file(scope)
      guard
        let modified = try url.resourceValues(forKeys: [.contentModificationDateKey])
          .contentModificationDate,
        Date().timeIntervalSince(modified) < maxAge
      else { return nil }
      let file = try Data(contentsOf: url)
      guard file.count <= maxPageBytes + 64 else { return nil }
      let key = try cacheKey()
      let box = try AES.GCM.SealedBox(combined: file)
      let bytes = try AES.GCM.open(box, using: key, authenticating: identifier(scope))
      let page = try JSONDecoder().decode(ChatMessagePage.self, from: bytes)
      guard page.conversationID != nil, page.messages.last?.order == page.head else { return nil }
      return page
    } catch {
      return nil
    }
  }

  func store(_ page: ChatMessagePage, scope: AgentReadScope) {
    guard !Task.isCancelled, page.conversationID != nil, page.messages.last?.order == page.head
    else { return }
    do {
      let url = try file(scope)
      let bytes = try JSONEncoder().encode(page)
      if bytes.count > maxPageBytes {
        clear(scope)
        return
      }
      let key = try cacheKey()
      let encrypted = try AES.GCM.seal(bytes, using: key, authenticating: identifier(scope))
      guard let file = encrypted.combined else { return }
      try FileManager.default.createDirectory(
        at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
      try file.write(to: url, options: [.atomic, .completeFileProtection])
      try trim()
    } catch {
      // The verified server page remains usable when disposable storage fails.
    }
  }

  func clear(_ scope: AgentReadScope) {
    if let url = try? file(scope) { discard(url) }
  }

  func clear(_ session: SessionScope) {
    if let url = try? sessionDirectory(session) { discard(url) }
  }

  private func discard(_ url: URL) {
    do { try FileManager.default.removeItem(at: url) } catch {
      // A missing or already purged disposable file has no effect on authorization.
    }
  }

  private var directory: URL {
    URL.cachesDirectory.appending(path: "ChapchooChat", directoryHint: .isDirectory)
  }

  private func sessionDirectory(_ session: SessionScope) throws -> URL {
    directory.appending(path: try filename(session), directoryHint: .isDirectory)
  }

  private func file(_ scope: AgentReadScope) throws -> URL {
    try sessionDirectory(scope.session).appending(path: filename(scope) + ".chat")
  }

  private func identifier(_ value: some Encodable) throws -> Data {
    let encoder = JSONEncoder()
    encoder.outputFormatting = .sortedKeys
    return Data(SHA256.hash(data: try encoder.encode(value)))
  }

  private func filename(_ value: some Encodable) throws -> String {
    try identifier(value).map { String(format: "%02x", $0) }.joined()
  }

  private func cacheKey() throws -> SymmetricKey {
    let query: [String: Any] = [
      kSecClass as String: kSecClassGenericPassword,
      kSecAttrService as String: keyService,
      kSecAttrAccount as String: "page-key",
      kSecAttrSynchronizable as String: false,
    ]
    var lookup = query
    lookup[kSecReturnData as String] = true
    var result: CFTypeRef?
    let saved = SecItemCopyMatching(lookup as CFDictionary, &result)
    if saved == errSecSuccess, let data = result as? Data, data.count == 32 {
      return SymmetricKey(data: data)
    }
    guard saved == errSecItemNotFound else { throw ClientFailure.keychain(saved) }
    let key = SymmetricKey(size: .bits256)
    var addition = query
    addition[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
    addition[kSecValueData as String] = key.withUnsafeBytes { Data($0) }
    let status = SecItemAdd(addition as CFDictionary, nil)
    guard status == errSecSuccess else { throw ClientFailure.keychain(status) }
    return key
  }

  private func trim() throws {
    let keys: Set<URLResourceKey> = [.contentModificationDateKey, .fileSizeKey]
    guard
      let files = FileManager.default.enumerator(
        at: directory, includingPropertiesForKeys: Array(keys), options: .skipsHiddenFiles
      )
    else { return }
    let pages: [(URL, Date, Int)] = try files.compactMap { value in
      guard let url = value as? URL, url.pathExtension == "chat" else { return nil }
      let properties = try url.resourceValues(forKeys: keys)
      guard let time = properties.contentModificationDate, let size = properties.fileSize else {
        return nil
      }
      return (url, time, size)
    }
    var size = pages.reduce(0) { $0 + $1.2 }
    for (url, time, fileSize) in pages.sorted(by: { $0.1 < $1.1 }) {
      if Date().timeIntervalSince(time) < maxAge && size <= maxCacheBytes { break }
      discard(url)
      size -= fileSize
    }
  }
}
