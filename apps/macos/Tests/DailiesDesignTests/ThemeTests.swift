import Foundation
import XCTest

@testable import DailiesDesign

/// `Theme.swift` mirrors `design/color.tokens.json` by hand until a generator exists
/// (ADR-0011); these tests catch the two drifting apart.
final class ThemeTests: XCTestCase {
    func testThemeHasEveryTokenOfTheTokensFileAndNoOther() throws {
        let file = try TokensFile.load()

        let inTheme = Set(ColorToken.allCases.map(\.rawValue))
        let inFile = Set(file.names)

        XCTAssertEqual(
            inFile.subtracting(inTheme).sorted(), [], "tokens in color.tokens.json missing from Theme.swift")
        XCTAssertEqual(
            inTheme.subtracting(inFile).sorted(), [], "tokens in Theme.swift not in color.tokens.json")
    }

    func testEveryTokenHasTheTokensFilesDarkAndLightValues() throws {
        let file = try TokensFile.load()

        for token in ColorToken.allCases where file.names.contains(token.rawValue) {
            XCTAssertEqual(token.dark, try file.value(of: token.rawValue, mode: .dark), "\(token.rawValue), dark")
            XCTAssertEqual(token.light, try file.value(of: token.rawValue, mode: .light), "\(token.rawValue), light")
        }
    }
}

/// `design/color.tokens.json`, read independently of `Theme.swift`.
private struct TokensFile {
    enum Mode { case dark, light }

    struct Problem: Error, CustomStringConvertible {
        let description: String
    }

    /// Each token by its dotted name (`surface.panel-alt`).
    private let tokens: [String: [String: Any]]

    var names: [String] { Array(tokens.keys) }

    static func load() throws -> TokensFile {
        // Tests/DailiesDesignTests/ThemeTests.swift, in apps/macos, in the repository.
        var root = URL(fileURLWithPath: #filePath)
        for _ in 0..<5 { root.deleteLastPathComponent() }
        let data = try Data(contentsOf: root.appendingPathComponent("design/color.tokens.json"))
        guard let json = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw Problem(description: "color.tokens.json isn't an object")
        }
        var tokens: [String: [String: Any]] = [:]
        collect(json, path: [], into: &tokens)
        return TokensFile(tokens: tokens)
    }

    /// A group's members are its keys not starting with `$`; a token is a member with `$value`.
    private static func collect(_ group: [String: Any], path: [String], into tokens: inout [String: [String: Any]]) {
        for (key, member) in group where !key.hasPrefix("$") {
            guard let member = member as? [String: Any] else { continue }
            if member["$value"] != nil {
                tokens[(path + [key]).joined(separator: ".")] = member
            } else {
                collect(member, path: path + [key], into: &tokens)
            }
        }
    }

    /// The token's colour in `mode`, following `{group.token}` aliases.
    func value(of name: String, mode: Mode) throws -> Swatch {
        guard let token = tokens[name] else { throw Problem(description: "no token \(name)") }
        let raw: Any?
        switch mode {
        case .dark:
            raw = token["$value"]
        case .light:
            let extensions = token["$extensions"] as? [String: Any]
            let modes = extensions?["dailies.modes"] as? [String: Any]
            raw = modes?["light"]
        }
        if let alias = raw as? String, alias.hasPrefix("{"), alias.hasSuffix("}") {
            return try value(of: String(alias.dropFirst().dropLast()), mode: mode)
        }
        guard let colour = raw as? [String: Any], let components = colour["components"] as? [Double],
              components.count == 3
        else { throw Problem(description: "\(name) has no \(mode) colour") }
        let alpha = colour["alpha"] as? Double ?? 1
        if let hex = colour["hex"] as? String, let rgb = UInt32(hex.dropFirst(), radix: 16) {
            return Swatch(rgb, alpha: alpha)
        }
        let rgb = components.reduce(UInt32(0)) { $0 << 8 | UInt32(($1 * 255).rounded()) }
        return Swatch(rgb, alpha: alpha)
    }
}
