import CryptoKit
import Foundation
import Security

struct ProtectedNotification: Codable, Sendable {
  let version: UInt8
  let keyID: String
  let encapsulation: String
  let ciphertext: String

  private enum CodingKeys: String, CodingKey {
    case version, encapsulation, ciphertext
    case keyID = "key_id"
  }

  init?(userInfo: [AnyHashable: Any]) {
    guard let envelope = userInfo["envelope"] as? [String: Any],
      JSONSerialization.isValidJSONObject(envelope),
      let data = try? JSONSerialization.data(withJSONObject: envelope), data.count <= 4096,
      let decoded = try? JSONDecoder().decode(Self.self, from: data)
    else { return nil }
    self = decoded
  }

  func open(_ keys: PushRecipientKeys) throws -> VerifiedNotification {
    guard version == 1, keyID == keys.keyID,
      let encapsulated = Data(base64URL: encapsulation), encapsulated.count == 65,
      let sealed = Data(base64URL: ciphertext), (16...3072).contains(sealed.count)
    else { throw NotificationProtectionError.invalidEnvelope }
    let recipient = try P256.KeyAgreement.PrivateKey(rawRepresentation: keys.privateKey)
    let sender = try P256.KeyAgreement.PublicKey(x963Representation: keys.senderKey)
    var decryptor = try HPKE.Recipient(
      privateKey: recipient, ciphersuite: .P256_SHA256_AES_GCM_256,
      info: Data("chapchoo/push-envelope/v1".utf8), encapsulatedKey: encapsulated,
      authenticatedBy: sender)
    let decoder = JSONDecoder()
    decoder.keyDecodingStrategy = .convertFromSnakeCase
    let message = try decoder.decode(VerifiedNotification.self, from: decryptor.open(sealed))
    guard message.registrationId == keys.registrationID, message.generation == keys.generation,
      !message.agentId.isEmpty, !message.conversationId.isEmpty,
      !message.sourceId.isEmpty
        && !message.teamId.isEmpty
    else { throw NotificationProtectionError.invalidEnvelope }
    return message
  }
}

struct VerifiedNotification: Decodable, Sendable {
  enum Kind: String, Decodable, Sendable { case message, permission }

  let agentId: String
  let conversationId: String
  let teamId: String
  let receiptOrder: Int64?
  let registrationId: String
  let generation: Int64
  let kind: Kind
  let sourceId: String
  let expiresAt: Int64
  let title: String
  let preview: String?

  var stillDeliverable: Bool {
    Date().timeIntervalSince1970 * 1000 < Double(expiresAt)
  }
}

struct PushRecipientKeys: Codable, Sendable {
  let keyID: String
  let privateKey: Data
  let senderKey: Data
  let registrationID: String
  let generation: Int64
  var actionsOnly: Bool? = nil

  var allowsPreview: Bool { actionsOnly != true }

  static func identifier(for key: P256.KeyAgreement.PublicKey) -> String {
    let bytes = Data("recipient".utf8) + key.x963Representation
    return Data(SHA256.hash(data: bytes)).base64URL
  }
}

enum NotificationProtectionError: Error {
  case invalidEnvelope
  case keychain(OSStatus)
  case invalidBuild
}

enum PushKeychain {
  private static let service = "com.chapchoo.notification-recipient.v1"

  static func load(_ id: String) throws -> PushRecipientKeys? {
    var request = try query(id)
    request[kSecReturnData as String] = true
    request[kSecMatchLimit as String] = kSecMatchLimitOne
    var result: CFTypeRef?
    let status = SecItemCopyMatching(request as CFDictionary, &result)
    if status == errSecItemNotFound { return nil }
    guard status == errSecSuccess, let data = result as? Data else {
      throw NotificationProtectionError.keychain(status)
    }
    return try JSONDecoder().decode(PushRecipientKeys.self, from: data)
  }

  static func save(_ keys: PushRecipientKeys) throws {
    var request = try query(keys.keyID)
    let data = try JSONEncoder().encode(keys)
    let attributes = [kSecValueData as String: data]
    let updated = SecItemUpdate(request as CFDictionary, attributes as CFDictionary)
    if updated == errSecSuccess { return }
    guard updated == errSecItemNotFound else {
      throw NotificationProtectionError.keychain(updated)
    }
    request[kSecValueData as String] = data
    request[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
    let saved = SecItemAdd(request as CFDictionary, nil)
    guard saved == errSecSuccess else {
      throw NotificationProtectionError.keychain(saved)
    }
  }

  static func retirePreview(_ id: String) throws {
    guard var keys = try load(id) else { return }
    keys.actionsOnly = true
    try save(keys)
  }

  static func remove(_ id: String) throws {
    let status = SecItemDelete(try query(id) as CFDictionary)
    guard status == errSecSuccess || status == errSecItemNotFound else {
      throw NotificationProtectionError.keychain(status)
    }
  }

  private static func query(_ id: String) throws -> [String: Any] {
    guard id.utf8.count == 43, Data(base64URL: id)?.count == 32,
      let group = Bundle.main.object(forInfoDictionaryKey: "ChapchooPushKeychainGroup") as? String,
      !group.isEmpty, !group.contains("$")
    else { throw NotificationProtectionError.invalidBuild }
    return [
      kSecClass as String: kSecClassGenericPassword,
      kSecAttrService as String: service,
      kSecAttrAccount as String: id,
      kSecAttrAccessGroup as String: group,
      kSecAttrSynchronizable as String: false,
    ]
  }
}

extension Data {
  fileprivate init?(base64URL value: String) {
    guard
      value.utf8.allSatisfy({
        (48...57).contains($0) || (65...90).contains($0) || (97...122).contains($0)
          || $0 == 45 || $0 == 95
      })
    else { return nil }
    let normalized = value.replacingOccurrences(of: "-", with: "+")
      .replacingOccurrences(of: "_", with: "/")
    let padding = (4 - normalized.utf8.count % 4) % 4
    self.init(base64Encoded: normalized + String(repeating: "=", count: padding))
  }

  fileprivate var base64URL: String {
    base64EncodedString().replacingOccurrences(of: "+", with: "-")
      .replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: "=", with: "")
  }
}
