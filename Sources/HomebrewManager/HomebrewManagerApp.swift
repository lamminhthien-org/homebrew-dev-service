import SwiftUI

@main
struct HomebrewManagerApp: App {
    @StateObject private var model = BrewManager()

    var body: some Scene {
        WindowGroup("Homebrew Dev Service Manager") {
            ContentView(model: model)
                .frame(minWidth: 850, minHeight: 560)
                .task { model.refresh() }
        }
    }
}
