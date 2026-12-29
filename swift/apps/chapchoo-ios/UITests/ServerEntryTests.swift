import XCTest

final class ServerEntryTests: XCTestCase {
  @MainActor
  func testPairingURLWorksWithoutCameraAndKeepsSheetMargins() {
    let app = XCUIApplication()
    app.launchArguments = [
      "-chapchoo.client.server-registry.v1", "", "-AppleLanguages", "(en)", "-AppleLocale", "en_US",
    ]
    app.launch()
    let pair = app.buttons["Pair a Mac"]
    XCTAssertTrue(pair.waitForExistence(timeout: 10))
    pair.tap()
    let instructions = app.staticTexts["pairing-instructions"]
    XCTAssertTrue(instructions.waitForExistence(timeout: 10))
    let field = app.descendants(matching: .any).matching(identifier: "pairing-url").firstMatch
    guard field.wait(for: \.isHittable, toEqual: true, timeout: 10) else {
      XCTFail("The pairing field did not become interactive.")
      return
    }
    let bounds = app.windows.firstMatch.frame
    for item in [instructions, field] {
      XCTAssertGreaterThanOrEqual(item.frame.minX - bounds.minX, 15.5)
      XCTAssertGreaterThanOrEqual(bounds.maxX - item.frame.maxX, 15.5)
    }
    let attachment = XCTAttachment(screenshot: app.screenshot())
    attachment.name = "Pair a Mac"
    attachment.lifetime = .keepAlways
    add(attachment)
    let submit = app.buttons["Continue"]
    XCTAssertFalse(submit.isEnabled)
    field.tap()
    guard app.keyboards.firstMatch.waitForExistence(timeout: 5) else {
      XCTFail("The pairing field did not open the keyboard.")
      return
    }
    field.typeText("123456")
    XCTAssertTrue(app.keyboards.firstMatch.exists)
    instructions.tap()
    XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 5))
    XCTAssertTrue(submit.isEnabled)
    field.tap()
    XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
    submit.tap()
    let retry = app.buttons["Try Again"]
    XCTAssertTrue(retry.waitForExistence(timeout: 5))
    retry.tap()
    XCTAssertTrue(field.waitForExistence(timeout: 5))
    XCTAssertFalse(submit.isEnabled)
  }

  @MainActor
  func testFreshLaunchShowsServerFieldAndHTTPWarning() {
    let app = XCUIApplication()
    app.launchArguments = [
      "-chapchoo.client.server-registry.v1", "", "-AppleLanguages", "(en)", "-AppleLocale", "en_US",
    ]
    app.launch()

    let address = app.textFields["server-address"]
    guard address.wait(for: \.isHittable, toEqual: true, timeout: 10) else {
      XCTFail("A fresh launch must show an interactive server address field.")
      return
    }
    XCTAssertTrue(app.staticTexts["Add Server"].exists)
    XCTAssertFalse(app.staticTexts["http-warning"].exists)
    XCTAssertFalse(app.buttons["Verify Server"].isEnabled)

    // The label and control share a leading edge. Tap within the 12 pt field inset.
    let label = app.staticTexts["Server address"]
    guard label.exists else {
      XCTFail("The server address field must have a visible label.")
      return
    }
    let tapX = label.frame.minX + 6
    let fieldEdge = address.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.5))
    fieldEdge.withOffset(CGVector(dx: tapX - address.frame.minX, dy: 0)).tap()
    guard app.keyboards.firstMatch.waitForExistence(timeout: 10) else {
      XCTFail("A tap inside the server address control must open the keyboard.")
      return
    }
    let serverURL = "http://127.0.0.1:50051"
    address.typeText(serverURL)
    // The first accessibility snapshot can still contain a prefix of the typed URL.
    let typedAddress = app.textFields.matching(identifier: "server-address")
      .matching(NSPredicate(format: "value == %@", serverURL)).firstMatch
    XCTAssertTrue(typedAddress.waitForExistence(timeout: 10))
    XCTAssertTrue(app.staticTexts["http-warning"].waitForExistence(timeout: 10))
    XCTAssertTrue(app.buttons["Verify Server"].isEnabled)
    address.tap()
    XCTAssertTrue(app.keyboards.firstMatch.exists)
    app.staticTexts["Add Server"].tap()
    XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 5))
    XCTAssertEqual(address.value as? String, serverURL)

    let attachment = XCTAttachment(screenshot: app.screenshot())
    attachment.name = "Chapchoo server entry"
    attachment.lifetime = .keepAlways
    add(attachment)
  }
}
