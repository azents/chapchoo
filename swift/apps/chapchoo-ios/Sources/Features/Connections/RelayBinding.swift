import CryptoKit
import Foundation
import Network
import Security

/// Only the inner connection may supply the TLS exporter. Its peer is the
/// installation identified by the QR, independent of the outer relay's CA.
struct RelayBinding {
  enum Failure: Error {
    case invalidPin
    case incompleteHandshake
    case invalidChallenge
  }

  private let exporter: Data

  static func tlsOptions(pin: Data, queue: DispatchQueue) throws -> NWProtocolTLS.Options {
    guard pin.count == 32 else { throw Failure.invalidPin }
    let options = NWProtocolTLS.Options()
    let security = options.securityProtocolOptions
    sec_protocol_options_set_min_tls_protocol_version(security, .TLSv13)
    sec_protocol_options_set_max_tls_protocol_version(security, .TLSv13)
    sec_protocol_options_add_tls_application_protocol(security, "h2")
    sec_protocol_options_set_verify_block(
      security,
      { _, trust, complete in
        let peer = sec_trust_copy_ref(trust).takeRetainedValue()
        guard let leaf = (SecTrustCopyCertificateChain(peer) as? [SecCertificate])?.first,
          let key = SecCertificateCopyKey(leaf),
          let bytes = SecKeyCopyExternalRepresentation(key, nil) as Data?,
          bytes.count == 65, bytes.first == 4
        else {
          complete(false)
          return
        }
        complete(Data(SHA256.hash(data: bytes)) == pin)
      }, queue)
    return options
  }

  init(inner: NWConnection) throws {
    let label = "EXPORTER-Channel-Binding"
    guard let tls = inner.metadata(definition: NWProtocolTLS.definition) as? NWProtocolTLS.Metadata,
      sec_protocol_metadata_get_negotiated_tls_protocol_version(tls.securityProtocolMetadata)
        == .TLSv13,
      Self.isHTTP2(tls.securityProtocolMetadata),
      let secret = sec_protocol_metadata_create_secret(
        tls.securityProtocolMetadata, label.utf8.count, label, 32)
    else { throw Failure.incompleteHandshake }
    exporter = Data(secret as DispatchData)
    guard exporter.count == 32 else { throw Failure.incompleteHandshake }
  }

  private static func isHTTP2(_ metadata: sec_protocol_metadata_t) -> Bool {
    if #available(macOS 15.5, iOS 18.5, *) {
      guard let name = sec_protocol_metadata_copy_negotiated_protocol(metadata) else {
        return false
      }
      defer { free(UnsafeMutablePointer(mutating: name)) }
      return String(cString: name) == "h2"
    }
    guard let name = sec_protocol_metadata_get_negotiated_protocol(metadata) else { return false }
    return String(cString: name) == "h2"
  }

  func proof(key: P256.Signing.PrivateKey, registration: Data, challenge: Data) throws -> Data {
    guard registration.count == 32, challenge.count == 32 else { throw Failure.invalidChallenge }
    var input = Data("chapchoo.relay.device.v1\0".utf8)
    input.append(exporter)
    input.append(registration)
    input.append(challenge)
    return try key.signature(for: input).rawRepresentation
  }
}
