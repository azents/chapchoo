import AVFAudio
import Foundation
@preconcurrency import WebRTC

@MainActor
protocol VoiceMedia: AnyObject {
  var interrupted: Bool { get }
  func connect(exchange: (String) async throws -> String) async throws
  func setMuted(_ value: Bool)
  func close()
}

@MainActor
final class VoiceCallMedia: VoiceMedia {
  private static let factory: RTCPeerConnectionFactory = {
    RTCInitializeSSL()
    return RTCPeerConnectionFactory()
  }()

  private let peer: RTCPeerConnection
  private let microphone: RTCAudioTrack
  private let sender: RTCRtpSender
  private let events: RTCDataChannel

  init() throws {
    let factory = Self.factory
    let config = RTCConfiguration()
    config.sdpSemantics = .unifiedPlan
    let constraints = RTCMediaConstraints(mandatoryConstraints: nil, optionalConstraints: nil)
    guard let peer = factory.peerConnection(with: config, constraints: constraints, delegate: nil)
    else { throw VoiceCallFailure.connection }
    let microphone = factory.audioTrack(withTrackId: "microphone")
    guard let sender = peer.add(microphone, streamIds: ["voice"]),
      let events = peer.dataChannel(
        forLabel: "oai-events", configuration: RTCDataChannelConfiguration())
    else {
      peer.close()
      throw VoiceCallFailure.connection
    }
    self.peer = peer
    self.microphone = microphone
    self.sender = sender
    self.events = events
  }

  var interrupted: Bool {
    switch peer.connectionState {
    case .closed, .failed, .disconnected: true
    default: false
    }
  }

  func connect(exchange: (String) async throws -> String) async throws {
    let deadline = ContinuousClock.now.advanced(by: .seconds(30))
    let constraints = RTCMediaConstraints(mandatoryConstraints: nil, optionalConstraints: nil)
    let offer = try await peer.offer(for: constraints)
    try Task.checkCancellation()
    try await peer.setLocalDescription(offer)
    try await wait(until: deadline) { peer.iceGatheringState == .complete }
    guard let sdp = peer.localDescription?.sdp else { throw VoiceCallFailure.connection }
    let answer = try await exchange(sdp)
    try Task.checkCancellation()
    try await peer.setRemoteDescription(RTCSessionDescription(type: .answer, sdp: answer))
    guard
      peer.transceivers.contains(where: { transceiver in
        var direction = RTCRtpTransceiverDirection.inactive
        return transceiver.sender.isEqual(sender)
          && transceiver.currentDirection(&direction) && direction == .sendRecv
      })
    else { throw VoiceCallFailure.connection }
    try await wait(until: deadline) { peer.connectionState == .connected }
  }

  func setMuted(_ value: Bool) {
    microphone.isEnabled = !value
    sender.track = value ? nil : microphone
  }

  func close() {
    setMuted(true)
    events.close()
    peer.close()
  }

  private func wait(
    until deadline: ContinuousClock.Instant,
    for condition: () -> Bool
  ) async throws {
    while !condition() {
      guard !interrupted, ContinuousClock.now < deadline else { throw VoiceCallFailure.connection }
      try await Task.sleep(for: .milliseconds(100))
    }
    try Task.checkCancellation()
  }
}
