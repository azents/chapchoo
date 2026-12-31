import Foundation
import Security

struct PendingNotificationReply: Codable, Identifiable, Sendable {
  enum State: String, Codable, Sendable { case prepared, attempted }

  static let didChange = Notification.Name("ChapchooPendingNotificationRepliesChanged")

  let id: String
  let scope: SessionScope
  let agentID: String
  let conversationID: String
  let text: String
  var state: State
  var snapshotID: String?
  var expiresAt: Date?
  var parent: InputAttemptKey?
  var removalRequested: Bool?

  var draft: PreparedInput {
    PreparedInput(
      requestID: id, conversationID: conversationID, text: text, uploads: [],
      snapshotID: snapshotID, parent: parent,
      expiresAt: expiresAt ?? Date().addingTimeInterval(30))
  }

  static func save(
    _ text: String, scope: SessionScope, notification: VerifiedNotification
  ) throws -> Self {
    let reply = Self(
      id: UUID().uuidString, scope: scope, agentID: notification.agentId,
      conversationID: notification.conversationId, text: text, state: .prepared)
    try reply.store()
    return reply
  }

  private static var baseQuery: [String: Any] {
    [
      kSecClass as String: kSecClassGenericPassword,
      kSecAttrService as String: "com.chapchoo.notification-reply.v1",
      kSecAttrSynchronizable as String: false,
    ]
  }

  private var query: [String: Any] {
    Self.baseQuery.merging([kSecAttrAccount as String: id]) { _, current in current }
  }

  static func saved(in scope: SessionScope) throws -> [Self] {
    var query = baseQuery
    query[kSecReturnData as String] = true
    query[kSecMatchLimit as String] = kSecMatchLimitAll
    var result: CFTypeRef?
    let status = SecItemCopyMatching(query as CFDictionary, &result)
    if status == errSecItemNotFound { return [] }
    guard status == errSecSuccess, let records = result as? [Data] else {
      throw ClientFailure.keychain(status)
    }
    return records.compactMap { try? JSONDecoder().decode(Self.self, from: $0) }
      .filter { $0.scope == scope }
  }

  static func remove(in scope: SessionScope) throws {
    for reply in try saved(in: scope) { try reply.remove() }
  }

  @MainActor
  func claimForDelivery(snapshotID: String? = nil) throws -> Self? {
    guard var current = try Self.saved(in: scope).first(where: { $0.id == id }),
      current.state == .prepared, current.removalRequested != true
    else { return nil }
    current.state = .attempted
    current.snapshotID = snapshotID
    current.expiresAt = Date().addingTimeInterval(30)
    try current.store()
    return current
  }

  func store() throws {
    let encoded = try JSONEncoder().encode(self)
    let attrs = [kSecValueData as String: encoded]
    let status = SecItemUpdate(query as CFDictionary, attrs as CFDictionary)
    if status == errSecSuccess {
      NotificationCenter.default.post(name: Self.didChange, object: nil)
      return
    }
    guard status == errSecItemNotFound else { throw ClientFailure.keychain(status) }
    let item = query.merging(attrs) { _, current in current }
      .merging([
        kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
      ]) { _, current in current }
    let added = SecItemAdd(item as CFDictionary, nil)
    guard added == errSecSuccess else { throw ClientFailure.keychain(added) }
    NotificationCenter.default.post(name: Self.didChange, object: nil)
  }

  func remove() throws {
    let status = SecItemDelete(query as CFDictionary)
    guard status == errSecSuccess || status == errSecItemNotFound else {
      throw ClientFailure.keychain(status)
    }
    if status == errSecSuccess {
      NotificationCenter.default.post(name: Self.didChange, object: nil)
    }
  }
}
