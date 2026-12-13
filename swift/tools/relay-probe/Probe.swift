import CryptoKit
import Darwin
import Foundation
import Network

/// Disposable Apple endpoint for the Rust cross-platform proof.
@main
enum Probe {
  static func main() throws {
    guard CommandLine.arguments.count == 3,
      let port = NWEndpoint.Port(CommandLine.arguments[1]),
      let pin = Data(base64Encoded: CommandLine.arguments[2])
    else { throw RelayBinding.Failure.invalidPin }
    let queue = DispatchQueue(label: "relay.binding.probe")
    let options = try RelayBinding.tlsOptions(pin: pin, queue: queue)
    let connection = NWConnection(
      host: .ipv4(.loopback), port: port, using: NWParameters(tls: options))
    connection.stateUpdateHandler = { state in
      switch state {
      case .ready:
        DispatchQueue.global().async { prove(connection) }
      case .waiting, .failed, .cancelled:
        exit(6)
      default:
        break
      }
    }
    queue.asyncAfter(deadline: .now() + 15) { exit(7) }
    connection.start(queue: queue)
    dispatchMain()
  }

  // Wait for the server's fixed-size challenge off the connection queue.
  // HTTP/2 forwarding starts only once the complete proof has been written.
  private static func prove(_ connection: NWConnection) {
    do {
      var challenge = Data()
      while challenge.count < 32 {
        guard let part = try FileHandle.standardInput.read(upToCount: 32 - challenge.count),
          !part.isEmpty
        else { exit(8) }
        challenge.append(part)
      }
      let binding = try RelayBinding(inner: connection)
      let key = P256.Signing.PrivateKey()
      let signature = try binding.proof(
        key: key, registration: Data(repeating: 26, count: 32), challenge: challenge)
      try FileHandle.standardOutput.write(contentsOf: key.publicKey.x963Representation + signature)
      receive(connection)
      send(connection)
    } catch is RelayBinding.Failure {
      exit(5)
    } catch is CryptoKitError {
      exit(9)
    } catch {
      exit(10)
    }
  }

  // The generated tonic client owns the HTTP/2 codec. Its anonymous pipes
  // carry the byte stream over this same pinned Network.framework connection.
  private static func send(_ connection: NWConnection) {
    DispatchQueue.global().async {
      // A pipe read must forward short HTTP/2 frames immediately. Foundation's
      // read(upToCount:) can wait for the requested byte count or EOF.
      var bytes = [UInt8](repeating: 0, count: 16384)
      let count = Darwin.read(STDIN_FILENO, &bytes, bytes.count)
      if count == 0 { exit(0) }
      if count < 0 {
        if errno == EINTR { return send(connection) }
        exit(2)
      }
      connection.send(
        content: Data(bytes.prefix(count)),
        completion: .contentProcessed { error in
          guard error == nil else { exit(3) }
          send(connection)
        })
    }
  }

  private static func receive(_ connection: NWConnection) {
    connection.receive(minimumIncompleteLength: 1, maximumLength: 16384) { data, _, done, error in
      guard let data, !data.isEmpty, error == nil else { exit(4) }
      do {
        try FileHandle.standardOutput.write(contentsOf: data)
        if !done { receive(connection) }
      } catch {
        exit(4)
      }
    }
  }
}
