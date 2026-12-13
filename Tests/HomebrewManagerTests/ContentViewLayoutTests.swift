import AppKit
import SwiftUI
import XCTest
@testable import HomebrewManager

final class ContentViewLayoutTests: XCTestCase {
    @MainActor
    func testSplitViewFitsWindowWithAndWithoutHomebrew() throws {
        _ = NSApplication.shared

        for homebrewAvailable in [false, true] {
            let model = BrewManager()
            if homebrewAvailable {
                model.brewPath = "/opt/homebrew/bin/brew"
                model.services = [
                    ManagedService(id: "redis", name: "redis", status: "started", running: true,
                                   registered: true, pid: 123, user: nil)
                ]
            }
            let window = NSWindow(
                contentRect: NSRect(x: -2000, y: -2000, width: 900, height: 650),
                styleMask: [.titled, .closable, .resizable],
                backing: .buffered,
                defer: false
            )
            let hostingView = NSHostingView(rootView: ContentView(model: model))
            window.contentView = hostingView
            window.orderFrontRegardless()
            defer { window.orderOut(nil) }

            RunLoop.current.run(until: Date().addingTimeInterval(0.5))
            hostingView.layoutSubtreeIfNeeded()
            let splitView = try XCTUnwrap(findSplitView(in: hostingView))
            let splitFrame = splitView.convert(splitView.bounds, to: hostingView)
            XCTAssertEqual(splitFrame.height, hostingView.bounds.height, accuracy: 2)
            XCTAssertEqual(splitFrame.minY, hostingView.bounds.minY, accuracy: 2)
        }
    }

    private func findSplitView(in view: NSView) -> NSSplitView? {
        if let splitView = view as? NSSplitView { return splitView }
        return view.subviews.lazy.compactMap { self.findSplitView(in: $0) }.first
    }
}
