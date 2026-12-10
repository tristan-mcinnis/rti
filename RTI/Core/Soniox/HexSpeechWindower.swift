import Foundation

/// One stretch of speech cut from a leg's 16 kHz mono PCM, ready to send to
/// Hex's local `POST /transcriptions`. `startSample` counts from the leg's
/// stream start (its `.live`), so `startMs` lines up with provider time.
public struct HexSpeechWindow: Equatable, Sendable {
    public let id: Int
    public let startSample: Int
    public let samples: [Int16]
    public let sampleRate: Int

    public init(id: Int, startSample: Int, samples: [Int16], sampleRate: Int) {
        self.id = id
        self.startSample = startSample
        self.samples = samples
        self.sampleRate = sampleRate
    }

    public var startMs: Int { startSample * 1000 / sampleRate }
    public var endMs: Int { (startSample + samples.count) * 1000 / sampleRate }
    public var durationMs: Int { samples.count * 1000 / sampleRate }
}

/// Cuts a live PCM feed into speech windows at pauses, so a clip
/// transcription model (Cohere Transcribe 2, Parakeet, Whisper ...) can serve
/// a live transcript. A window closes after `endSilenceMs` of quiet or at
/// `maxWindowMs`. Clicks shorter than `minSpeechMs` of voiced audio are
/// dropped. `preRollMs` of the quiet before speech is kept so the first
/// syllable is not clipped. Pure value type: no clock, no I/O.
public struct HexSpeechWindower: Sendable {
    public let sampleRate: Int
    public let frameSamples: Int
    public let endSilenceMs: Int
    public let maxWindowMs: Int
    public let minSpeechMs: Int
    public let preRollMs: Int
    /// Peak level (of 32,767) a 20 ms frame needs to count as voiced. Same
    /// floor as `SonioxClient.audibleFloor`: room tone stays under it.
    public let voicedFloor: Int16

    public private(set) var totalSamples = 0
    private var carry: [Int16] = []
    private var preRoll: [Int16] = []
    private var current: [Int16] = []
    private var currentStart = 0
    private var inSpeech = false
    private var trailingSilentFrames = 0
    private var voicedFrames = 0
    private var nextID = 0

    public init(sampleRate: Int = 16_000, frameMs: Int = 20, endSilenceMs: Int = 600,
                maxWindowMs: Int = 12_000, minSpeechMs: Int = 200, preRollMs: Int = 240,
                voicedFloor: Int16 = 1_000) {
        self.sampleRate = sampleRate
        self.frameSamples = max(1, sampleRate * frameMs / 1000)
        self.endSilenceMs = endSilenceMs
        self.maxWindowMs = maxWindowMs
        self.minSpeechMs = minSpeechMs
        self.preRollMs = preRollMs
        self.voicedFloor = voicedFloor
    }

    private var frameMs: Int { frameSamples * 1000 / sampleRate }
    private var preRollSamples: Int { sampleRate * preRollMs / 1000 }
    private var maxWindowSamples: Int { sampleRate * maxWindowMs / 1000 }

    /// Feed samples; returns every window that closed.
    public mutating func append(_ samples: [Int16]) -> [HexSpeechWindow] {
        carry.append(contentsOf: samples)
        var closed: [HexSpeechWindow] = []
        var offset = 0
        while carry.count - offset >= frameSamples {
            let frame = carry[offset ..< offset + frameSamples]
            offset += frameSamples
            if let window = process(frame) { closed.append(window) }
        }
        carry.removeFirst(offset)
        return closed
    }

    /// The window still open, if it already holds enough speech to be worth
    /// a provisional transcription. Does not close it.
    public func openWindow(minimumMs: Int = 700) -> HexSpeechWindow? {
        guard inSpeech, voicedFrames * frameMs >= minSpeechMs,
              current.count * 1000 / sampleRate >= minimumMs else { return nil }
        return HexSpeechWindow(id: nextID, startSample: currentStart, samples: current, sampleRate: sampleRate)
    }

    /// End of audio: close the open window, if it holds speech.
    public mutating func flush() -> HexSpeechWindow? {
        if !carry.isEmpty, inSpeech { current.append(contentsOf: carry) }
        totalSamples += carry.count
        carry.removeAll()
        return close()
    }

    private mutating func process(_ frame: ArraySlice<Int16>) -> HexSpeechWindow? {
        defer { totalSamples += frame.count }
        let voiced = frame.contains { $0 >= voicedFloor || $0 <= -voicedFloor }
        guard inSpeech else {
            if voiced {
                inSpeech = true
                currentStart = totalSamples - preRoll.count
                current = preRoll
                current.append(contentsOf: frame)
                preRoll.removeAll()
                trailingSilentFrames = 0
                voicedFrames = 1
            } else {
                preRoll.append(contentsOf: frame)
                if preRoll.count > preRollSamples { preRoll.removeFirst(preRoll.count - preRollSamples) }
            }
            return nil
        }
        current.append(contentsOf: frame)
        if voiced {
            voicedFrames += 1
            trailingSilentFrames = 0
        } else {
            trailingSilentFrames += 1
        }
        if trailingSilentFrames * frameMs >= endSilenceMs || current.count >= maxWindowSamples {
            return close()
        }
        return nil
    }

    private mutating func close() -> HexSpeechWindow? {
        defer {
            inSpeech = false
            current = []
            trailingSilentFrames = 0
            voicedFrames = 0
        }
        guard inSpeech, voicedFrames * frameMs >= minSpeechMs else { return nil }
        let window = HexSpeechWindow(id: nextID, startSample: currentStart, samples: current, sampleRate: sampleRate)
        nextID += 1
        return window
    }
}

/// Helpers for turning a Hex clip transcript into provider tokens.
public enum HexTranscriptTokens {
    /// Splits `text` into word tokens and spreads `startMs ..< endMs` across
    /// them by character count. Hex's `/transcriptions` returns no word times
    /// by default, so these are estimates, good enough for ordering, turn
    /// breaks and the reader's clock. Text without spaces (Chinese, Japanese)
    /// stays one token. Every token after the first carries a leading space,
    /// matching how provider tokens are joined (`tokens.map(\.text).joined()`).
    public static func timed(_ text: String, startMs: Int, endMs: Int) -> [(text: String, startMs: Int, endMs: Int)] {
        let words = text.split(whereSeparator: \.isWhitespace).map(String.init)
        guard !words.isEmpty else { return [] }
        let span = max(0, endMs - startMs)
        let total = max(1, words.reduce(0) { $0 + $1.count })
        var out: [(text: String, startMs: Int, endMs: Int)] = []
        var consumed = 0
        for (index, word) in words.enumerated() {
            let start = startMs + span * consumed / total
            consumed += word.count
            let end = index == words.count - 1 ? endMs : startMs + span * consumed / total
            out.append((index == 0 ? word : " " + word, start, max(start, end)))
        }
        return out
    }

    /// The provider words for one transcribed window. Finals end with an
    /// `<end>` boundary so the next window starts a new utterance; an empty
    /// final still sends the boundary, which clears the leg's interim text.
    public static func words(_ text: String, window: HexSpeechWindow, isFinal: Bool) -> [SonioxWord] {
        var words = timed(text, startMs: window.startMs, endMs: window.endMs).map {
            SonioxWord(text: $0.text, providerStartMs: $0.startMs, providerEndMs: $0.endMs, providerSpeaker: nil,
                       providerConfidence: nil, providerIsFinal: isFinal, providerTranslationStatus: nil,
                       language: nil, sourceLanguage: nil)
        }
        if isFinal {
            words.append(SonioxWord(text: "<end>", providerStartMs: window.endMs, providerEndMs: window.endMs,
                                    providerSpeaker: nil, providerConfidence: nil, providerIsFinal: true,
                                    providerTranslationStatus: nil, language: nil, sourceLanguage: nil))
        }
        return words
    }
}

/// 16-bit PCM mono WAV, the body `POST /transcriptions` takes.
public enum HexWAV {
    public static func encode(_ samples: [Int16], sampleRate: Int) -> Data {
        let dataBytes = samples.count * 2
        var data = Data(capacity: 44 + dataBytes)
        func u32(_ value: Int) { var v = UInt32(value).littleEndian; withUnsafeBytes(of: &v) { data.append(contentsOf: $0) } }
        func u16(_ value: Int) { var v = UInt16(value).littleEndian; withUnsafeBytes(of: &v) { data.append(contentsOf: $0) } }
        data.append(contentsOf: Array("RIFF".utf8)); u32(36 + dataBytes)
        data.append(contentsOf: Array("WAVE".utf8))
        data.append(contentsOf: Array("fmt ".utf8)); u32(16); u16(1); u16(1)
        u32(sampleRate); u32(sampleRate * 2); u16(2); u16(16)
        data.append(contentsOf: Array("data".utf8)); u32(dataBytes)
        samples.withUnsafeBufferPointer { buffer in
            for sample in buffer { var v = sample.littleEndian; withUnsafeBytes(of: &v) { data.append(contentsOf: $0) } }
        }
        return data
    }

    /// Little-endian 16-bit samples from a capture buffer's bytes. A trailing
    /// odd byte is ignored.
    public static func samples(from data: Data) -> [Int16] {
        data.withUnsafeBytes { raw in
            stride(from: 0, to: raw.count - 1, by: 2).map {
                Int16(bitPattern: UInt16(raw[$0]) | UInt16(raw[$0 + 1]) << 8)
            }
        }
    }
}
