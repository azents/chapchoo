import XCTest

final class ServerEntryTests: XCTestCase {
  @MainActor
  func testFreshLaunchShowsServerFieldAndHTTPWarning() {
    let app = XCUIApplication()
    app.launchArguments = ["-chapchoo.client.server-registry.v1", ""]
    app.launch()

    let address = app.textFields["server-address"]
    XCTAssertTrue(address.waitForExistence(timeout: 10))
    XCTAssertTrue(app.navigationBars["Add Server"].exists)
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
