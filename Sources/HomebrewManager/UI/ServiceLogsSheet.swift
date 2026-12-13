import SwiftUI

struct ServiceLogsSheet: View {
    let logs: ServiceLogs?
    let isBusy: Bool
    let onRefresh: () -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(logs.map { "\($0.title) logs" } ?? "Service logs")
                    .font(.title2.weight(.semibold))
                Spacer()
                Button("Refresh", action: onRefresh)
                    .disabled(isBusy)
                Button("Done") { dismiss() }
                    .keyboardShortcut(.defaultAction)
            }
            Text("Logs may contain sensitive information. Paths are reported by Homebrew and may not reflect custom or active configuration.")
                .font(.caption)
                .foregroundStyle(.secondary)
            if let logs {
                if logs.entries.isEmpty {
                    Text("Homebrew did not report log paths for this service. It may log elsewhere or use the system log.")
                        .foregroundStyle(.secondary)
                } else {
                    ScrollView([.vertical, .horizontal]) {
                        VStack(alignment: .leading, spacing: 16) {
                            ForEach(Array(logs.entries.enumerated()), id: \.offset) { _, entry in
                                VStack(alignment: .leading, spacing: 6) {
                                    Text(entry.label).font(.headline)
                                    Text(entry.path).font(.caption.monospaced()).textSelection(.enabled)
                                    if entry.truncated {
                                        Text("Showing the last 128 KiB.").font(.caption).foregroundStyle(.secondary)
                                    }
                                    Text(entry.text)
                                        .font(.system(size: 12, design: .monospaced))
                                        .textSelection(.enabled)
                                }
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
            } else {
                ProgressView("Loading logs…")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            Spacer(minLength: 0)
        }
        .padding(22)
        .frame(minWidth: 600, minHeight: 400)
    }
}
