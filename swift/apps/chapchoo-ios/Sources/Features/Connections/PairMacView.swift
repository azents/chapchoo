import AVFoundation
import SwiftUI
import VisionKit

struct PairMacView: View {
  let model: ClientModel
  @Environment(\.dismiss) private var dismiss
  @Environment(\.openURL) private var openURL
  @State private var permission = AVCaptureDevice.authorizationStatus(for: .video)
  @State private var attemptID = UUID()
  @State private var pending: PendingMac?
  @State private var code: String?
  @State private var comparison: PairingComparison?
  @State private var failure: String?

  var body: some View {
    NavigationStack {
      ScrollView {
        VStack(alignment: .leading, spacing: 20) {
          if let failure {
            ChapchooNotice(message: failure)
            if pending != nil {
              Button("Check Connection") {
                self.failure = nil
                attemptID = UUID()
              }.buttonStyle(ChapchooActionStyle())
            }
            Button("Scan Again") {
              pending = nil
              code = nil
              comparison = nil
              self.failure = nil
            }
            .buttonStyle(ChapchooActionStyle())
          } else if pending != nil {
            ProgressView("Connecting to your Mac…")
          } else if let comparison {
            Text(comparison.name).font(.title2.bold())
            Text("Check that these digits match on your Mac, then choose Allow there.")
            Text(verbatim: comparison.digits).font(.largeTitle.monospacedDigit().bold())
              .frame(maxWidth: .infinity).padding(.vertical)
              .chapchooCard(fill: ChapchooTheme.surface, border: ChapchooTheme.border, radius: 18)
            Text(
              "This iPhone can access all current and future Agents on this Mac, including history, attachments, sending messages and making work decisions."
            )
            .foregroundStyle(ChapchooTheme.quiet)
            ProgressView("Waiting for your Mac…")
          } else if code != nil {
            ProgressView("Connecting to your Mac…")
          } else {
            Text("On your Mac, open Settings → Paired devices → Pair device. Scan the code here.")
            if permission == .denied || permission == .restricted {
              Button("Open Settings") {
                if let url = URL(string: UIApplication.openSettingsURLString) { openURL(url) }
              }.buttonStyle(ChapchooActionStyle())
            } else if permission == .authorized {
              if DataScannerViewController.isSupported && DataScannerViewController.isAvailable {
                MacCodeScanner { value in
                  if code == nil {
                    code = value
                    attemptID = UUID()
                  }
                } failed: {
                  failure = String(localized: "The camera is unavailable.")
                }
                .aspectRatio(1, contentMode: .fit)
                .clipShape(.rect(cornerRadius: 18))
              } else {
                ChapchooNotice(
                  message: String(localized: "QR scanning is unavailable on this device."))
              }
            }
          }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .chapchooSheetBody()
      }
      .chapchooCanvas()
      .navigationTitle("Pair a Mac")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
      .task {
        if permission == .notDetermined {
          _ = await AVCaptureDevice.requestAccess(for: .video)
          permission = AVCaptureDevice.authorizationStatus(for: .video)
        }
      }
      .onReceive(
        NotificationCenter.default.publisher(for: UIApplication.didBecomeActiveNotification)
      ) { _ in
        permission = AVCaptureDevice.authorizationStatus(for: .video)
      }
      .task(id: attemptID) {
        guard let code else { return }
        do {
          try await model.pairMac(
            code: code, phone: UIDevice.current.name, retry: pending,
            pending: { value in
              await MainActor.run { pending = value }
            }
          ) { match in
            await MainActor.run { comparison = match }
          }
          dismiss()
        } catch {
          if !Task.isCancelled { failure = ClientModel.message(error) }
        }
      }
    }
  }
}

private struct MacCodeScanner: UIViewControllerRepresentable {
  let scanned: (String) -> Void
  let failed: () -> Void

  func makeCoordinator() -> Coordinator { Coordinator(scanned: scanned) }

  func makeUIViewController(context: Context) -> DataScannerViewController {
    let scanner = DataScannerViewController(
      recognizedDataTypes: [.barcode(symbologies: [.qr])],
      recognizesMultipleItems: false, isHighlightingEnabled: true)
    scanner.delegate = context.coordinator
    return scanner
  }

  func updateUIViewController(_ scanner: DataScannerViewController, context: Context) {
    guard !scanner.isScanning else { return }
    Task { @MainActor in
      do { try scanner.startScanning() } catch { failed() }
    }
  }

  static func dismantleUIViewController(
    _ scanner: DataScannerViewController, coordinator: Coordinator
  ) {
    scanner.stopScanning()
    scanner.delegate = nil
  }

  @MainActor
  final class Coordinator: NSObject, DataScannerViewControllerDelegate {
    private let scanned: (String) -> Void
    init(scanned: @escaping (String) -> Void) { self.scanned = scanned }
    func dataScanner(
      _ dataScanner: DataScannerViewController, didAdd addedItems: [RecognizedItem],
      allItems: [RecognizedItem]
    ) {
      for case .barcode(let barcode) in addedItems {
        if let code = barcode.payloadStringValue {
          dataScanner.stopScanning()
          scanned(code)
          return
        }
      }
    }
  }
}
