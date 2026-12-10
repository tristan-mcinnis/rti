import Foundation
import RTICore

/// Settings for the Hex live-transcription provider. Hex
/// (https://github.com/anomalyco/hex) runs as its own Mac app; RTI only
/// talks to its authenticated local API on 127.0.0.1. Nothing leaves the Mac.
enum HexSettings {
    static let modelKey = "rti.stt.hex.model"
    static let languageKey = "rti.stt.hex.language"
    /// Cohere Transcribe 2 Nano: multilingual with auto-detect, fast enough
    /// for pause-cut windows. Any installed Hex model id works
    /// (`hex model list`), e.g. `cohere_transcribe_2`, `parakeet_v3`.
    static let defaultModel = "cohere_transcribe_2_nano"
    static let defaultLanguage = "auto"

    static var model: String {
        let stored = UserDefaults.standard.string(forKey: modelKey)?.trimmingCharacters(in: .whitespaces) ?? ""
        return stored.isEmpty ? defaultModel : stored
    }

    static var language: String {
        let stored = UserDefaults.standard.string(forKey: languageKey)?.trimmingCharacters(in: .whitespaces) ?? ""
        return stored.isEmpty ? defaultLanguage : stored
    }

    /// Hex's owner-only discovery file: `~/Library/Application Support/hex/local-api.json`.
    static var discoveryFile: URL? {
        AppSupportPaths.applicationSupportBase()?
            .appendingPathComponent("hex", isDirectory: true)
            .appendingPathComponent("local-api.json")
    }

    static var isAvailable: Bool {
        guard let file = discoveryFile else { return false }
        return FileManager.default.fileExists(atPath: file.path)
    }
}

/// Endpoint and bearer token read from Hex's discovery file.
struct HexEndpoint: Decodable, Sendable {
    let port: Int
    let token: String

    var baseURL: URL { URL(string: "http://127.0.0.1:\(port)")! }

    static func read() throws -> HexEndpoint {
        guard let file = HexSettings.discoveryFile, let data = try? Data(contentsOf: file) else {
            throw HexClientError.notRunning
        }
        return try JSONDecoder().decode(HexEndpoint.self, from: data)
    }
}

enum HexClientError: Error, Equatable {
    case notRunning
    case unauthorized
    case busy
    case modelNotReady
    case http(Int, String)
    case network(String)

    var failure: SonioxFailure {
        switch self {
        case .notRunning: return .transient(reason: "Hex is not running. Open Hex, then start the session again.")
        case .unauthorized: return .transient(reason: "Hex refused RTI's token. Restart Hex.")
        case .busy: return .transient(reason: "Hex is busy.")
        case .modelNotReady:
            return .clientBug("Hex model \(HexSettings.model) is not installed. Run `hex model install \(HexSettings.model)` or pick it in Hex's model picker.")
        case let .http(code, body): return .unknown(code: code, body: body)
        case let .network(reason): return .transient(reason: "Hex: \(reason)")
        }
    }
}

/// Thin client for the two Hex routes RTI uses.
enum HexLocalAPI {
    static let session: URLSession = {
        let config = URLSessionConfiguration.ephemeral
        config.timeoutIntervalForRequest = 30
        config.connectionProxyDictionary = [:]
        return URLSession(configuration: config)
    }()

    /// `GET /capabilities`: proves Hex is up and the token is good.
    static func probe() async throws {
        let endpoint = try HexEndpoint.read()
        var request = URLRequest(url: endpoint.baseURL.appendingPathComponent("capabilities"))
        request.setValue("Bearer \(endpoint.token)", forHTTPHeaderField: "Authorization")
        request.timeoutInterval = 3
        let (_, status) = try await send(request)
        if status == 401 { throw HexClientError.unauthorized }
        guard (200 ..< 300).contains(status) else { throw HexClientError.http(status, "capabilities") }
    }

    /// `POST /transcriptions?model=&language=` with a WAV body. Hex admits one
    /// clip at a time and answers `429 queue-full` otherwise; RTI's two legs
    /// and Hex's own dictation share that slot.
    static func transcribe(_ wav: Data, model: String, language: String) async throws -> String {
        let endpoint = try HexEndpoint.read()
        var components = URLComponents(url: endpoint.baseURL.appendingPathComponent("transcriptions"),
                                       resolvingAgainstBaseURL: false)!
        components.queryItems = [URLQueryItem(name: "model", value: model),
                                 URLQueryItem(name: "language", value: language)]
        var request = URLRequest(url: components.url!)
        request.httpMethod = "POST"
        request.setValue("Bearer \(endpoint.token)", forHTTPHeaderField: "Authorization")
        request.setValue("audio/wav", forHTTPHeaderField: "Content-Type")
        request.setValue(String(wav.count), forHTTPHeaderField: "Content-Length")
        request.httpBody = wav
        let (body, status) = try await send(request)
        switch status {
        case 200:
            struct Reply: Decodable { let transcript: String }
            return try JSONDecoder().decode(Reply.self, from: body).transcript
        case 401: throw HexClientError.unauthorized
        case 429: throw HexClientError.busy
        case 409 where String(decoding: body, as: UTF8.self).contains("model-not-ready"):
            throw HexClientError.modelNotReady
        default:
            throw HexClientError.http(status, String(decoding: body.prefix(200), as: UTF8.self))
        }
    }

    private static func send(_ request: URLRequest) async throws -> (Data, Int) {
        do {
            let (data, response) = try await session.data(for: request)
            return (data, (response as? HTTPURLResponse)?.statusCode ?? 0)
        } catch let error as URLError where error.code == .cannotConnectToHost {
            throw HexClientError.notRunning
        } catch let error as HexClientError {
            throw error
        } catch {
            throw HexClientError.network(error.localizedDescription)
        }
    }
}

/// Live speech-to-text through Hex's local API. One client per leg, like
/// `SonioxClient`. Hex's `/streams` serves one live stream at a time, which
/// cannot carry RTI's two legs, so each leg is cut into speech windows at
/// pauses (`HexSpeechWindower`) and every window goes to `POST
/// /transcriptions`. Words for a window arrive final when it closes (about
/// 0.6 s after the speaker pauses); while a window is open, a provisional
/// pass about once a second fills the interim line when Hex is idle.
final class HexClient: STTClient, @unchecked Sendable {
    var onWords: (([SonioxWord]) -> Void)?
    var onError: ((SonioxFailure, _ didOpen: Bool) -> Void)?
    var onStatus: ((TranscriptionHealth) -> Void)?

    private let model: String
    private let language: String
    /// A short id that tells the two legs apart in the log.
    private let leg: String
    private let lock = NSLock()
    /// Audio is windowed here, off the capture thread and off main.
    private let work = DispatchQueue(label: "rti.hex.window", qos: .userInitiated)

    // Protected by `lock`.
    private var generation: UInt64 = 0
    private var live = false
    private var didOpen = false
    private var intentional = false
    private var interimInFlight = false
    private var deliveredFinalID = -1
    private var lastInterimAt = Date.distantPast
    private var consecutiveFailures = 0
    private var reportedModelError = false
    /// Finals for this leg go to Hex one after another so they land in order.
    private var finalChain: Task<Void, Never>?

    // Touched only on `work`.
    private var windower = HexSpeechWindower()

    static let maxConnectAttempts = 5
    static let interimInterval: TimeInterval = 1.0

    init(model: String = HexSettings.model, language: String = HexSettings.language) {
        self.model = model
        self.language = language
        leg = String(UInt(bitPattern: UUID().hashValue) % 10_000)
    }

    func connect() {
        let gen: UInt64 = lock.withLock {
            intentional = false
            generation &+= 1
            live = false
            return generation
        }
        emitStatus(.connecting, generation: gen)
        openStream(generation: gen, attempt: 0)
    }

    func disconnect() {
        lock.withLock {
            intentional = true
            generation &+= 1
            live = false
            finalChain = nil
        }
    }

    func sendAudio(_ data: Data) {
        guard let gen = lock.withLock({ live ? generation : nil }) else { return }
        let samples = HexWAV.samples(from: data)
        work.async { [weak self] in
            guard let self else { return }
            let closed = windower.append(samples)
            for window in closed { submitFinal(window, generation: gen) }
            if closed.isEmpty, let open = windower.openWindow() { maybeSubmitInterim(open, generation: gen) }
        }
    }

    func finalize() {
        guard let gen = lock.withLock({ live ? generation : nil }) else { return }
        work.async { [weak self] in
            guard let self, let window = windower.flush() else { return }
            submitFinal(window, generation: gen)
        }
    }

    // MARK: - Stream lifecycle

    /// `.live` re-bases the leg's transcript to now, so the windower restarts
    /// at sample 0 with it, as Soniox's stream time does.
    private func openStream(generation gen: UInt64, attempt: Int) {
        Task { [weak self] in
            do {
                try await HexLocalAPI.probe()
                guard let self else { return }
                let opened: Bool = lock.withLock {
                    guard generation == gen, !intentional else { return false }
                    live = true
                    didOpen = true
                    consecutiveFailures = 0
                    return true
                }
                guard opened else { return }
                work.sync { windower = HexSpeechWindower() }
                RTILog.log("hex \(leg) leg live (model \(model), language \(language))", category: .soniox)
                emitStatus(.live, generation: gen)
            } catch {
                guard let self else { return }
                let hexError = error as? HexClientError ?? .network(error.localizedDescription)
                RTILog.log("hex \(leg) connect attempt \(attempt + 1) failed: \(hexError)", category: .soniox)
                guard owns(gen) else { return }
                if attempt + 1 >= Self.maxConnectAttempts {
                    emitStatus(.failed, generation: gen)
                    emitError(hexError.failure, generation: gen)
                    return
                }
                emitStatus(.reconnecting, generation: gen)
                try? await Task.sleep(nanoseconds: UInt64(min(8, 1 << attempt)) * 1_000_000_000)
                guard owns(gen) else { return }
                openStream(generation: gen, attempt: attempt + 1)
            }
        }
    }

    /// Hex quit or restarted mid-session: drop to `.reconnecting` and probe
    /// again. The next `.live` re-bases the leg.
    private func streamLost(_ error: HexClientError, generation gen: UInt64) {
        let reopen: Bool = lock.withLock {
            guard generation == gen, live, !intentional else { return false }
            live = false
            generation &+= 1
            return true
        }
        guard reopen else { return }
        let next = lock.withLock { generation }
        RTILog.log("hex \(leg) leg lost: \(error); reconnecting", category: .soniox)
        emitStatus(.reconnecting, generation: next)
        openStream(generation: next, attempt: 0)
    }

    // MARK: - Windows

    private func submitFinal(_ window: HexSpeechWindow, generation gen: UInt64) {
        let wav = HexWAV.encode(window.samples, sampleRate: window.sampleRate)
        let (model, language) = (model, language)
        lock.lock()
        let previous = finalChain
        let task = Task { [weak self] in
            await previous?.value
            guard let self, owns(gen) else { return }
            var attempt = 0
            while true {
                do {
                    let text = try await HexLocalAPI.transcribe(wav, model: model, language: language)
                    deliver(text, window: window, isFinal: true, generation: gen)
                    lock.withLock { consecutiveFailures = 0 }
                    return
                } catch HexClientError.busy where attempt < 100 {
                    // Another leg, a provisional pass, or Hex's own dictation
                    // holds the slot. Clip inference takes tens of ms.
                    attempt += 1
                    try? await Task.sleep(nanoseconds: 50_000_000)
                    guard owns(gen) else { return }
                } catch {
                    handleFailure(error, window: window, generation: gen)
                    return
                }
            }
        }
        finalChain = task
        lock.unlock()
    }

    private func maybeSubmitInterim(_ window: HexSpeechWindow, generation gen: UInt64) {
        let now = Date()
        let go: Bool = lock.withLock {
            guard !interimInFlight, finalChain == nil || deliveredFinalID >= window.id - 1,
                  now.timeIntervalSince(lastInterimAt) >= Self.interimInterval else { return false }
            interimInFlight = true
            lastInterimAt = now
            return true
        }
        guard go else { return }
        let wav = HexWAV.encode(window.samples, sampleRate: window.sampleRate)
        let (model, language) = (model, language)
        Task { [weak self] in
            // Provisional only: on any error (busy included) skip this pass.
            let text = try? await HexLocalAPI.transcribe(wav, model: model, language: language)
            guard let self else { return }
            lock.withLock { interimInFlight = false }
            if let text { deliver(text, window: window, isFinal: false, generation: gen) }
        }
    }

    private func deliver(_ text: String, window: HexSpeechWindow, isFinal: Bool, generation gen: UInt64) {
        let stale: Bool = lock.withLock {
            guard generation == gen else { return true }
            if isFinal { deliveredFinalID = max(deliveredFinalID, window.id); return false }
            return window.id <= deliveredFinalID
        }
        guard !stale else { return }
        let words = HexTranscriptTokens.words(text, window: window, isFinal: isFinal)
        guard !words.isEmpty else { return }
        DispatchQueue.main.async { [weak self] in
            guard let self, owns(gen) else { return }
            onWords?(words)
        }
    }

    private func handleFailure(_ error: Error, window: HexSpeechWindow, generation gen: UInt64) {
        let hexError = error as? HexClientError ?? .network(error.localizedDescription)
        RTILog.log("hex \(leg) window \(window.id) (\(window.durationMs) ms) failed: \(hexError)", category: .soniox)
        switch hexError {
        case .modelNotReady:
            let first: Bool = lock.withLock {
                defer { reportedModelError = true }
                return !reportedModelError
            }
            if first {
                emitStatus(.failed, generation: gen)
                emitError(hexError.failure, generation: gen)
            }
        case .notRunning, .unauthorized:
            streamLost(hexError, generation: gen)
        default:
            let failures: Int = lock.withLock { consecutiveFailures += 1; return consecutiveFailures }
            if failures >= 3 { streamLost(hexError, generation: gen) }
        }
    }

    // MARK: - Delivery

    private func owns(_ gen: UInt64) -> Bool { lock.withLock { generation == gen && !intentional } }

    private func emitStatus(_ health: TranscriptionHealth, generation gen: UInt64) {
        DispatchQueue.main.async { [weak self] in
            guard let self, owns(gen) else { return }
            onStatus?(health)
        }
    }

    private func emitError(_ failure: SonioxFailure, generation gen: UInt64) {
        let opened = lock.withLock { didOpen }
        DispatchQueue.main.async { [weak self] in
            guard let self, owns(gen) else { return }
            onError?(failure, opened)
        }
    }
}
