import Foundation

/// Runs the `rti` engine binary. All meeting state lives in the engine's
/// files; the app only asks it questions.
enum Engine {
    enum Failure: LocalizedError {
        case missing
        case failed(String)

        var errorDescription: String? {
            switch self {
            case .missing: "The rti engine was not found. Put it in ~/.local/bin or next to the app."
            case let .failed(message): message.trimmingCharacters(in: .whitespacesAndNewlines)
            }
        }
    }

    struct Answer: Decodable {
        let answer: String
        let kind: String
        let project: String?
        let sources: [String]
        let ms: Double
    }

    /// `RTI_ROOT`, else ~/RTI: the same default as the engine and Windows.
    static var root: String {
        if let env = ProcessInfo.processInfo.environment["RTI_ROOT"], !env.isEmpty {
            return env
        }
        return NSHomeDirectory() + "/RTI"
    }

    /// The one log file, shared with the engine (which logs every command).
    static let logFile = NSHomeDirectory() + "/Library/Logs/RTI/rti.log"

    static func log(_ line: String) {
        let stamp = ISO8601DateFormatter().string(from: Date())
        let data = Data("\(stamp) \(line.replacingOccurrences(of: "\n", with: " | "))\n".utf8)
        let url = URL(fileURLWithPath: logFile)
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        if let handle = try? FileHandle(forWritingTo: url) {
            handle.seekToEndOfFile()
            handle.write(data)
            try? handle.close()
        } else {
            try? data.write(to: url)
        }
    }

    static func binary() -> String? {
        var candidates: [String] = []
        if let env = ProcessInfo.processInfo.environment["RTI_BIN"] {
            candidates.append(env)
        }
        if let resources = Bundle.main.resourcePath {
            candidates.append(resources + "/rti")
        }
        let executableDir = (CommandLine.arguments[0] as NSString).deletingLastPathComponent
        candidates.append((executableDir as NSString).appendingPathComponent("rti"))
        candidates += [NSHomeDirectory() + "/.local/bin/rti", "/opt/homebrew/bin/rti", "/usr/local/bin/rti"]
        return candidates.first { FileManager.default.isExecutableFile(atPath: $0) }
    }

    /// Runs `rti --root <root> <args>` off the main thread and calls back on it.
    static func run(_ args: [String], completion: @escaping @MainActor (Result<Data, Error>) -> Void) {
        DispatchQueue.global(qos: .userInitiated).async {
            let result = runSync(args)
            Task { @MainActor in completion(result) }
        }
    }

    static func runSync(_ args: [String]) -> Result<Data, Error> {
        guard let bin = binary() else { return .failure(Failure.missing) }
        let process = Process()
        process.executableURL = URL(fileURLWithPath: bin)
        process.arguments = ["--root", root] + args
        let out = Pipe()
        let err = Pipe()
        process.standardOutput = out
        process.standardError = err
        do {
            try process.run()
        } catch {
            return .failure(error)
        }
        // Read both pipes at once so neither can fill and block the engine.
        var errData = Data()
        let group = DispatchGroup()
        group.enter()
        DispatchQueue.global().async {
            errData = err.fileHandleForReading.readDataToEndOfFile()
            group.leave()
        }
        let data = out.fileHandleForReading.readDataToEndOfFile()
        group.wait()
        process.waitUntilExit()
        if process.terminationStatus == 0 {
            return .success(data)
        }
        return .failure(Failure.failed(String(decoding: errData, as: UTF8.self)))
    }

    static func ask(_ question: String, llm: Bool, completion: @escaping @MainActor (Result<Answer, Error>) -> Void) {
        let args = ["ask", "--json"] + (llm ? ["--llm"] : []) + [question]
        run(args) { result in
            completion(result.flatMap { data in
                Result { try JSONDecoder().decode(Answer.self, from: data) }
            })
        }
    }

    static func text(_ args: [String], completion: @escaping @MainActor (String) -> Void) {
        run(args) { result in
            switch result {
            case let .success(data): completion(String(decoding: data, as: UTF8.self))
            case let .failure(error): completion(error.localizedDescription)
            }
        }
    }
}
