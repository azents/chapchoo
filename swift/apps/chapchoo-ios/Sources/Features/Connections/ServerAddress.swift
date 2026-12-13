import Foundation

enum ClientFailure: LocalizedError {
  case invalidAddress
  case unavailable
  case incompatible
  case localPeerRequired
  case serverChanged
  case invalidResponse
  case sessionExpired
  case invalidCredentials
  case keychain(OSStatus)

  var errorDescription: String? {
    switch self {
    case .invalidAddress: String(localized: "Enter a valid Chapchoo server address.")
    case .unavailable:
      String(localized: "The server could not be reached. Check the connection and try again.")
    case .incompatible:
      String(localized: "This address does not offer a compatible Chapchoo Client.")
    case .localPeerRequired:
      String(localized: "HTTP requires a reachable server on the local network.")
    case .serverChanged: String(localized: "The server at this address has changed.")
    case .invalidResponse: String(localized: "The server returned an unexpected response.")
    case .sessionExpired: String(localized: "Sign in again to continue.")
    case .invalidCredentials: String(localized: "Check your email address and password.")
    case .keychain: String(localized: "Chapchoo could not access the saved session.")
    }
  }
}

struct ServerAddress: Hashable, Sendable {
  let url: URL
  let host: String
  let port: Int
  let isLocalHTTP: Bool

  init(_ input: String, originOnly: Bool = false) throws {
    let value = input.trimmingCharacters(in: .whitespacesAndNewlines)
    guard value.utf8.count <= 2048, value.contains("://"),
      !value.unicodeScalars.contains(where: CharacterSet.controlCharacters.contains),
      !value.contains("\\"), !value.contains("?"), !value.contains("#"),
      var parts = URLComponents(string: value), let scheme = parts.scheme?.lowercased(),
      scheme == "https" || scheme == "http",
      let initialHost = parts.host?.lowercased(), !initialHost.isEmpty,
      parts.user == nil, parts.password == nil,
      !parts.percentEncodedPath.contains("//"), !parts.percentEncodedPath.contains("%"),
      !parts.percentEncodedPath.contains(";"),
      !parts.percentEncodedPath.split(separator: "/").contains(where: { $0 == "." || $0 == ".." })
    else { throw ClientFailure.invalidAddress }

    let defaultPort = scheme == "https" ? 443 : 80
    let resolvedPort = parts.port ?? defaultPort
    guard (1...65_535).contains(resolvedPort) else { throw ClientFailure.invalidAddress }
    if originOnly || scheme == "http" {
      guard parts.path.isEmpty || parts.path == "/" else { throw ClientFailure.invalidAddress }
    }
    parts.scheme = scheme
    parts.host = initialHost
    if resolvedPort == defaultPort { parts.port = nil }
    if parts.path.hasSuffix("/") { parts.path.removeLast() }
    guard let url = parts.url else { throw ClientFailure.invalidAddress }
    self.url = url
    self.host = initialHost.trimmingCharacters(in: CharacterSet(charactersIn: "[]"))
    self.port = resolvedPort
    self.isLocalHTTP = scheme == "http"
  }

  var authority: String {
    let name = host.contains(":") ? "[\(host)]" : host
    return url.port.map { "\(name):\($0)" } ?? name
  }

  var discoveryURL: URL {
    url.appending(path: "api/client/connection")
  }
}

struct VerifiedServer: Codable, Hashable, Sendable {
  let address: URL
  let clientOrigin: URL
  let fingerprint: Data?
  var mac: MacRegistration? = nil
}

private struct ConnectionDescriptor: Decodable {
  let clientAPIURL: String

  private struct Key: CodingKey {
    let stringValue: String
    let intValue: Int? = nil
    init(stringValue: String) { self.stringValue = stringValue }
    init?(intValue: Int) { return nil }
  }

  init(from decoder: any Decoder) throws {
    let container = try decoder.container(keyedBy: Key.self)
    let allowed: Set<String> = ["product", "version", "clientApiUrl", "controlApiUrl"]
    guard container.allKeys.allSatisfy({ allowed.contains($0.stringValue) }),
      try container.decode(String.self, forKey: Key(stringValue: "product")) == "chapchoo",
      try container.decode(Int.self, forKey: Key(stringValue: "version")) == 1
    else { throw ClientFailure.incompatible }
    _ = try container.decodeIfPresent(String.self, forKey: Key(stringValue: "controlApiUrl"))
    clientAPIURL = try container.decode(String.self, forKey: Key(stringValue: "clientApiUrl"))
  }
}

private final class RefuseRedirects: NSObject, URLSessionTaskDelegate {
  func urlSession(
    _: URLSession, task _: URLSessionTask, willPerformHTTPRedirection _: HTTPURLResponse,
    newRequest _: URLRequest, completionHandler: @escaping @Sendable (URLRequest?) -> Void
  ) {
    completionHandler(nil)
  }
}

struct ServerDiscovery: Sendable {
  func origin(for server: ServerAddress) async throws -> ServerAddress {
    if server.isLocalHTTP { return server }
    let config = URLSessionConfiguration.ephemeral
    config.timeoutIntervalForRequest = 5
    config.timeoutIntervalForResource = 5
    config.httpShouldSetCookies = false
    config.requestCachePolicy = .reloadIgnoringLocalCacheData
    let session = URLSession(configuration: config, delegate: RefuseRedirects(), delegateQueue: nil)
    defer { session.finishTasksAndInvalidate() }
    let (bytes, response) = try await session.bytes(from: server.discoveryURL)
    guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode),
      http.mimeType?.lowercased() == "application/json"
    else { throw ClientFailure.incompatible }
    var body = Data()
    for try await byte in bytes {
      guard body.count < 4096 else { throw ClientFailure.incompatible }
      body.append(byte)
    }
    return try Self.validatedHTTPSOrigin(descriptorBody: body)
  }

  static func validatedHTTPSOrigin(descriptorBody: Data) throws -> ServerAddress {
    let descriptor = try JSONDecoder().decode(ConnectionDescriptor.self, from: descriptorBody)
    let api = try ServerAddress(descriptor.clientAPIURL, originOnly: true)
    guard !api.isLocalHTTP else { throw ClientFailure.incompatible }
    return api
  }
}
