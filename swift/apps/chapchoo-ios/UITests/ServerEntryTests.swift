import XCTest

final class ServerEntryTests: XCTestCase {
  @MainActor
  func testPairingURLWorksWithoutCameraAndKeepsSheetMargins() {
    let app = XCUIApplication()
    app.launchArguments = ["-chapchoo.client.server-registry.v1", ""]
    app.launch()
    let pair = app.buttons["Pair a Mac"]
    XCTAssertTrue(pair.waitForExistence(timeout: 10))
    pair.tap()
    let instructions = app.staticTexts["pairing-instructions"]
    XCTAssertTrue(instructions.waitForExistence(timeout: 10))
    let field = app.descendants(matching: .any).matching(identifier: "pairing-url").firstMatch
    XCTAssertTrue(field.waitForExistence(timeout: 10))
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
    field.typeText("123456")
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
    app.launchArguments = ["-chapchoo.client.server-registry.v1", ""]
    app.launch()

    let address = app.textFields["server-address"]
    XCTAssertTrue(address.waitForExistence(timeout: 10))
    XCTAssertTrue(app.staticTexts["Add Server"].exists)
    XCTAssertFalse(app.staticTexts["http-warning"].exists)
    XCTAssertFalse(app.buttons["Verify Server"].isEnabled)

    address.tap()
    address.typeText("http://127.0.0.1:50051")
    XCTAssertTrue(app.staticTexts["http-warning"].waitForExistence(timeout: 10))
    XCTAssertTrue(app.buttons["Verify Server"].isEnabled)

    let attachment = XCTAttachment(screenshot: app.screenshot())
    attachment.name = "Chapchoo server entry"
    attachment.lifetime = .keepAlways
    add(attachment)
  }
}
