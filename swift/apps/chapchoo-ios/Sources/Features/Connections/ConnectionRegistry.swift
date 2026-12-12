import CryptoKit
import Foundation
import Security

struct SavedServer: Codable, Hashable, Identifiable, Sendable {
  let destination: VerifiedServer
  var name: String
  var accounts: [ConnectedAccount]
  var selectedAccountID: String?

  var id: URL { destination.address }
  var isMac: Bool { destination.mac != nil }
  var displayAddress: String {
    isMac ? String(localized: "Paired Mac") : id.absoluteString
  }
}

struct SessionScope: Codable, Hashable, Sendable {
  let destination: VerifiedServer
  let accountID: String
}

struct SavedSelection: Codable, Sendable {
  let scope: SessionScope
  var workspaceID: String?
  var conversationAgentID: String?
}

struct ConnectionRegistry: Codable, Sendable {
  var servers: [SavedServer] = []
  var selection: SavedSelection?

  mutating func update(_ server: SavedServer) {
    if let index = servers.firstIndex(where: { $0.id == server.id }) {
      servers[index] = server
    } else {
      servers.append(server)
    }
  }
}

struct RegistryStorage {
  private let defaults: UserDefaults
  private let key = "chapchoo.client.server-registry.v1"

  init(defaults: UserDefaults = .standard) { self.defaults = defaults }

  func read() throws -> ConnectionRegistry {
    guard let data = defaults.data(forKey: key) else { return ConnectionRegistry() }
    return try JSONDecoder().decode(ConnectionRegistry.self, from: data)
  }

  func write(_ registry: ConnectionRegistry) throws {
    defaults.set(try JSONEncoder().encode(registry), forKey: key)
  }
}

struct SessionKeychain: Sendable {
  private let service = "com.chapchoo.ios.client.session.v1"

  private func query(_ scope: SessionScope) throws -> [String: Any] {
    let encoder = JSONEncoder()
    encoder.outputFormatting = .sortedKeys
    let digest = SHA256.hash(data: try encoder.encode(scope))
    let account = Data(digest).base64EncodedString()
    return [
      kSecClass as String: kSecClassGenericPassword,
      kSecAttrService as String: service,
      kSecAttrAccount as String: account,
      kSecAttrSynchronizable as String: false,
    ]
  }

  func load(_ scope: SessionScope) throws -> SessionCredential? {
    var request = try query(scope)
    request[kSecReturnData as String] = true
    request[kSecMatchLimit as String] = kSecMatchLimitOne
    var output: CFTypeRef?
    let status = SecItemCopyMatching(request as CFDictionary, &output)
    if status == errSecItemNotFound { return nil }
    guard status == errSecSuccess, let data = output as? Data else {
      throw ClientFailure.keychain(status)
    }
    return try JSONDecoder().decode(SessionCredential.self, from: data)
  }

  func save(_ credential: SessionCredential, to scope: SessionScope) throws {
    var request = try query(scope)
    let data = try JSONEncoder().encode(credential)
    let attributes: [String: Any] = [kSecValueData as String: data]
    let updated = SecItemUpdate(request as CFDictionary, attributes as CFDictionary)
    if updated == errSecSuccess { return }
    guard updated == errSecItemNotFound else { throw ClientFailure.keychain(updated) }
    request[kSecValueData as String] = data
    request[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
    let added = SecItemAdd(request as CFDictionary, nil)
    if added == errSecDuplicateItem {
      let retried = SecItemUpdate(try query(scope) as CFDictionary, attributes as CFDictionary)
      guard retried == errSecSuccess else { throw ClientFailure.keychain(retried) }
    } else if added != errSecSuccess {
      throw ClientFailure.keychain(added)
    }
  }

  func remove(_ scope: SessionScope) throws {
    let status = SecItemDelete(try query(scope) as CFDictionary)
    guard status == errSecSuccess || status == errSecItemNotFound else {
      throw ClientFailure.keychain(status)
    }
  }
}
