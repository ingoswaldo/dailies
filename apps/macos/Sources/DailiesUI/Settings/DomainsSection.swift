import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// Settings › Domains & HTTPS (prototype screen 12, EN-6): the session URL pattern and its
/// port, clean URLs as the system is now, and the certificate authority's trust. Read again
/// when the section appears and after each change; never by polling.
struct DomainsSection: View {
    let model: HostModel

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("Domains & HTTPS")
                .font(.system(size: 15, weight: .semibold))
                .accessibilityAddTraits(.isHeader)
            switch model.domains {
            case .loading:
                ProgressView()
                    .controlSize(.small)
                    .frame(maxWidth: .infinity)
            case .failed(let why):
                ProblemBox(text: why)
            case .loaded(let domains):
                SessionUrlsPart(model: model, settings: domains.settings, pattern: domains.cleanUrls.urlPattern)
                CleanUrlsPart(model: model, cleanUrls: domains.cleanUrls, proxyPort: domains.settings.proxyPort)
                CertificatePart(model: model, authority: domains.authority)
            }
            if let problem = model.domainsProblem {
                ProblemBox(text: problem)
            }
        }
        .padding(22)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
        // Runs when the section appears, and again once the host has started.
        .task(id: model.isStarting) { await model.loadDomains() }
    }
}

/// The session URL pattern as it is now, and the Port field, which saves on Return.
private struct SessionUrlsPart: View {
    let model: HostModel
    let settings: DailiesBindings.SettingsView
    let pattern: String
    @State private var port = ""
    @State private var problem: String?

    var body: some View {
        HStack(alignment: .top, spacing: 24) {
            VStack(alignment: .leading, spacing: 6) {
                Text("Session URLs")
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(Color(.textMuted))
                Text(pattern)
                    .font(.system(size: 13, design: .monospaced))
                    .textSelection(.enabled)
                Hint("Served on loopback with no admin rights. Chrome and Firefox open them with no setup.")
            }
            Spacer(minLength: 12)
            Field(label: "Port", problem: problem) {
                TextField("7443", text: $port)
                    .textFieldStyle(.field)
                    .font(.system(size: 13, design: .monospaced))
                    .onSubmit(save)
                    .disabled(model.isChangingDomains)
                Hint(portHint)
            }
            .frame(width: 240)
        }
        .task(id: settings.sessionUrlPort) { port = String(settings.sessionUrlPort) }
    }

    private var portHint: String {
        if settings.sessionUrlPort == settings.proxyPort {
            "Applies when Dailies next starts."
        } else {
            "Applies when Dailies next starts; port \(settings.proxyPort) until then."
        }
    }

    private func save() {
        guard let value = UInt16(port.trimmingCharacters(in: .whitespaces)) else {
            problem = "Enter a port from 1024 to 65535."
            return
        }
        guard value != settings.sessionUrlPort else { return }
        Task {
            do {
                try await model.setSessionUrlPort(value)
                problem = nil
            } catch {
                problem = message(of: error)
            }
        }
    }
}

/// Clean URLs · optional: what they do, and Set up or Turn off, with what the system is like
/// now when it isn't as they need.
private struct CleanUrlsPart: View {
    let model: HostModel
    let cleanUrls: CleanUrlsView
    let proxyPort: UInt16

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .center, spacing: 20) {
                VStack(alignment: .leading, spacing: 6) {
                    (Text("Clean URLs").fontWeight(.semibold)
                        + Text(cleanUrls.on ? " · on" : " · optional").foregroundStyle(Color(.textMuted)))
                        .font(.system(size: 13.5))
                    Text(explanation)
                        .font(.system(size: 12.5))
                        .foregroundStyle(Color(.textMuted))
                        .fixedSize(horizontal: false, vertical: true)
                        .textSelection(.enabled)
                }
                Spacer(minLength: 12)
                actions
            }
            if let problem = cleanUrls.problem {
                ProblemBox(text: problem)
            }
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color(.surfaceRaised), in: RoundedRectangle(cornerRadius: 10))
    }

    private var explanation: String {
        if cleanUrls.on {
            return "Dailies holds port 443 and macOS resolves *.localhost, so session URLs drop the port "
                + "and work in Safari, Node and server-side calls too, e.g. \(cleanUrls.exampleUrl). "
                + "Port 443 is Dailies' while clean URLs are on: turning them off frees it for Valet, "
                + "Herd or another web server. Running sessions pick up the new URL when they next start; "
                + "URLs with port \(proxyPort) keep working."
        }
        return "A one-time admin setup: Dailies serves on port 443 and makes macOS resolve *.localhost, "
            + "so URLs drop the port and work in Safari, Node and server-side calls too, e.g. "
            + "\(cleanUrls.exampleUrl). Running sessions pick up the new URL when they next start."
    }

    @ViewBuilder private var actions: some View {
        let busy = model.isChangingDomains
        VStack(alignment: .trailing, spacing: 8) {
            if !cleanUrls.on {
                Button("Set up clean URLs…") { Task { await model.setUpCleanUrls() } }
                    .buttonStyle(DailiesButtonStyle.primary)
            } else {
                if cleanUrls.problem != nil {
                    Button("Set up again…") { Task { await model.setUpCleanUrls() } }
                        .buttonStyle(DailiesButtonStyle.primary)
                }
                Button("Turn off clean URLs") { Task { await model.turnOffCleanUrls() } }
                    .buttonStyle(DailiesButtonStyle.secondary)
            }
        }
        .disabled(busy)
        .overlay(alignment: .leading) {
            if busy {
                ProgressView().controlSize(.small).offset(x: -28)
            }
        }
    }
}

/// Whether macOS trusts Dailies' certificate authority, and Reinstall certificate.
private struct CertificatePart: View {
    let model: HostModel
    let authority: CertificateAuthorityView

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: authority.trusted == true ? "checkmark" : "exclamationmark.triangle")
                .accessibilityHidden(true)
            Text(statement)
                .font(.system(size: 13))
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 12)
            Button(authority.trusted == true ? "Reinstall certificate" : "Install certificate") {
                Task { await model.reinstallCertificate() }
            }
            .buttonStyle(DailiesButtonStyle.secondary.height(32))
            .disabled(model.isChangingDomains)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .box(authority.trusted == true ? .success : .warning)
    }

    private var statement: String {
        switch authority.trusted {
        case .some(true): "Dailies' local certificate authority is trusted by macOS — browsers show a valid lock."
        case .some(false): "macOS doesn't trust Dailies' local certificate authority, so browsers warn on session URLs."
        case .none: "Trust Dailies' certificate authority (\(authority.certificate)) in your system to get a valid lock."
        }
    }
}

/// What the core or the system said went wrong, in an error box.
private struct ProblemBox: View {
    let text: String

    var body: some View {
        Text(text)
            .font(.system(size: 13))
            .textSelection(.enabled)
            .fixedSize(horizontal: false, vertical: true)
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .box(.error)
    }
}

#Preview("Domains & HTTPS, clean URLs off") {
    DomainsSection(model: PreviewData.model(domains: .loaded(PreviewData.domains(cleanUrlsOn: false))))
        .padding(24)
        .frame(width: 900)
}

#Preview("Domains & HTTPS, clean URLs on, agent off") {
    DomainsSection(model: PreviewData.model(domains: .loaded(PreviewData.domains(cleanUrlsOn: true))))
        .padding(24)
        .frame(width: 900)
}
