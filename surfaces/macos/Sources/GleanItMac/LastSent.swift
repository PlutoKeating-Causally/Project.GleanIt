import AppKit
import GleanItLocal
import SwiftUI

/// 上次送出去的样子。与控制台「设置」里的那一段一致。
/// 读不到后台程序时整块不出现。
struct LastSent: View {
    let palette: Palette
    /// 后台程序登记好了才去读。
    let ready: Bool

    @State private var view: SentView?
    @State private var open = false
    private let daemon = LocalDaemon()

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if let view {
                Rectangle().fill(palette.line).frame(height: 1)
                title("上次送出去的样子")
                note("他回想时要用你接上的编程工具和它的模型，你们说过的话照原样送过去。")
                lastSent(view.last)
            }
        }
        .task(id: ready) { await load() }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            Task { await load() }
        }
    }

    private func title(_ text: String) -> some View {
        Text(text)
            .font(.system(size: 15, weight: .medium))
            .foregroundStyle(palette.ink)
            .accessibilityAddTraits(.isHeader)
    }

    private func note(_ text: String) -> some View {
        Text(text)
            .font(.system(size: 12))
            .foregroundStyle(palette.support)
            .fixedSize(horizontal: false, vertical: true)
    }

    private func quiet(_ title: String, _ action: @escaping () -> Void) -> some View {
        Button(title, action: action)
            .buttonStyle(.plain)
            .underline()
            .foregroundStyle(palette.support)
    }

    @ViewBuilder
    private func lastSent(_ last: Sent?) -> some View {
        if let last {
            quiet(open ? "收起" : "看原文（\(ago(last.atMs))）") { open.toggle() }
                .accessibilityIdentifier("sent-open")
            if open {
                Text(last.text)
                    .foregroundStyle(palette.ink)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("sent-text")
            }
        } else {
            note("还没有送出去过。")
        }
    }

    private func load() async {
        guard ready else { return }
        view = try? await daemon.sent()
    }
}
