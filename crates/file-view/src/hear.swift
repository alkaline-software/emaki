// What is said, written down as it is said, and in another language: the system's own transcriber and translator, both on this Mac alone. They have an interface in Swift and no other, so this is all of the Swift there is, behind five functions of C (`hear.rs` has the other side). Nothing here is sent anywhere, and nothing is fetched: a language the Mac has not is one that cannot be asked for.

import AVFoundation
import Foundation
import NaturalLanguage
import Speech
import Translation

public typealias Say = @convention(c) (UnsafeMutableRawPointer?, Int32, UnsafePointer<CChar>?) -> Void

/// Who is told, for as long as there is someone: nothing is said after `end`, whatever is still under way.
private final class Told: @unchecked Sendable {
    private let lock = NSLock()
    private var say: Say?
    private let who: UnsafeMutableRawPointer?

    init(_ say: Say, _ who: UnsafeMutableRawPointer?) { (self.say, self.who) = (say, who) }

    func callAsFunction(_ kind: Kind, _ words: String = "") {
        lock.lock()
        defer { lock.unlock() }
        words.withCString { say?(who, kind.rawValue, $0) }
    }

    func end() {
        lock.lock()
        say = nil
        lock.unlock()
    }
}

private enum Kind: Int32 {
    /// What it has so far of what is being said, and what is settled.
    case now = 0, done = 1
    /// It hears; it is over; it cannot, and why.
    case began = 2, over = 3, failed = 4
}

private func json(_ of: Any) -> String {
    (try? JSONSerialization.data(withJSONObject: of)).flatMap { String(data: $0, encoding: .utf8) } ?? "[]"
}

/// The words given to be put into another language, the newest that is not settled alone: a slow answer is never waited on by what was said since.
@available(macOS 26, *)
private actor Turner {
    private let session: TranslationSession
    private let told: Told
    private var due: [(String, Bool)] = []
    private var busy = false
    private var idle: [CheckedContinuation<Void, Never>] = []

    init(_ session: TranslationSession, _ told: Told) { (self.session, self.told) = (session, told) }

    func take(_ words: String, done: Bool) {
        due.removeAll { !$0.1 }
        due.append((words, done))
        if !busy {
            busy = true
            Task { await run() }
        }
    }

    private func run() async {
        while !due.isEmpty {
            let (words, done) = due.removeFirst()
            do {
                let there = try await session.translate(words).targetText
                // Said over since: only the words that are settled still count.
                if done || due.isEmpty { told(done ? .done : .now, there) }
            } catch { told(.failed, "translate") }
        }
        busy = false
        idle.forEach { $0.resume() }
        idle = []
    }

    func rest() async {
        if busy { await withCheckedContinuation { idle.append($0) } }
    }
}

@available(macOS 26, *)
private final class Hearing: NSObject, AVCaptureAudioDataOutputSampleBufferDelegate, @unchecked Sendable {
    private let told: Told
    private let queue = DispatchQueue(label: "hear")
    private var capture: AVCaptureSession?
    private var input: AsyncStream<AnalyzerInput>.Continuation?
    private var analyzer: SpeechAnalyzer?
    private var work: Task<Void, Never>?
    private var format: AVAudioFormat?

    init(_ told: Told) { self.told = told }

    func begin(spoken: String, into: String, mic: String, file: String) {
        work = Task { [self] in
            do { try await run(spoken: spoken, into: into, mic: mic, file: file) } catch { if !Task.isCancelled { told(.failed, "\(error)") } }
        }
    }

    private func run(spoken: String, into: String, mic: String, file: String) async throws {
        guard let locale = await SpeechTranscriber.installedLocales.first(where: { $0.identifier(.bcp47) == spoken }) else { return told(.failed, "spoken") }
        var turner: Turner?
        if !into.isEmpty {
            let (from, to) = (locale.language, Locale.Language(identifier: into))
            guard await LanguageAvailability().status(from: from, to: to) == .installed else { return told(.failed, "into") }
            turner = Turner(TranslationSession(installedSource: from, target: to), told)
        }
        let transcriber = SpeechTranscriber(locale: locale, transcriptionOptions: [], reportingOptions: [.volatileResults, .fastResults], attributeOptions: [])
        let analyzer = SpeechAnalyzer(modules: [transcriber])
        self.analyzer = analyzer
        guard let format = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [transcriber]) else { return told(.failed, "sound") }
        self.format = format
        let (stream, input) = AsyncStream<AnalyzerInput>.makeStream()
        self.input = input
        let (told, turns) = (told, turner)
        let results = Task {
            for try await result in transcriber.results {
                let words = String(result.text.characters)
                if let turns { await turns.take(words, done: result.isFinal) } else { told(result.isFinal ? .done : .now, words) }
            }
        }
        try await analyzer.start(inputSequence: stream)
        if Task.isCancelled { return }
        if file.isEmpty {
            guard listen(to: mic, as: format) else { return told(.failed, "microphone") }
            told(.began)
        } else {
            told(.began)
            try read(URL(fileURLWithPath: file), as: format)
            input.finish()
            try await analyzer.finalizeAndFinishThroughEndOfInput()
        }
        try await results.value
        await turner?.rest()
        told(.over)
    }

    /// A sound file given to it in place of the microphone.
    private func read(_ url: URL, as format: AVAudioFormat) throws {
        let file = try AVAudioFile(forReading: url)
        guard let turned = AVAudioConverter(from: file.processingFormat, to: format) else { return told(.failed, "sound") }
        var over = false
        while !over {
            guard let out = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 4096) else { return }
            var wrong: NSError?
            let state = turned.convert(to: out, error: &wrong) { want, how in
                guard let part = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: want), (try? file.read(into: part, frameCount: want)) != nil, part.frameLength > 0 else {
                    how.pointee = .endOfStream
                    return nil
                }
                how.pointee = .haveData
                return part
            }
            if out.frameLength > 0 { input?.yield(AnalyzerInput(buffer: out)) }
            over = state != .haveData
        }
    }

    /// The microphone named, or the system's own. The person has let the app use it before this is asked for.
    private func listen(to mic: String, as format: AVAudioFormat) -> Bool {
        guard AVCaptureDevice.authorizationStatus(for: .audio) == .authorized else { return false }
        let capture = AVCaptureSession()
        guard let device = (mic.isEmpty ? nil : AVCaptureDevice(uniqueID: mic)) ?? AVCaptureDevice.default(for: .audio), let from = try? AVCaptureDeviceInput(device: device), capture.canAddInput(from) else { return false }
        let to = AVCaptureAudioDataOutput()
        to.audioSettings = format.settings
        to.setSampleBufferDelegate(self, queue: queue)
        guard capture.canAddOutput(to) else { return false }
        capture.addInput(from)
        capture.addOutput(to)
        self.capture = capture
        capture.startRunning()
        return capture.isRunning
    }

    func captureOutput(_: AVCaptureOutput, didOutput sample: CMSampleBuffer, from _: AVCaptureConnection) {
        let frames = CMSampleBufferGetNumSamples(sample)
        guard frames > 0, let format, let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(frames)) else { return }
        buffer.frameLength = AVAudioFrameCount(frames)
        guard CMSampleBufferCopyPCMDataIntoAudioBufferList(sample, at: 0, frameCount: Int32(frames), into: buffer.mutableAudioBufferList) == noErr else { return }
        input?.yield(AnalyzerInput(buffer: buffer))
    }

    func end() {
        told.end()
        capture?.stopRunning()
        input?.finish()
        work?.cancel()
        let analyzer = analyzer
        Task { await analyzer?.cancelAndFinishNow() }
    }
}

/// Whether this Mac can write down what is said, by itself.
@_cdecl("fv_hear_ready") public func ready() -> Bool {
    if #available(macOS 26, *) { return SpeechTranscriber.isAvailable }
    return false
}

/// The languages it can be spoken to in: `[[id, whether it is on this Mac]]`, told once.
@_cdecl("fv_hear_spoken") public func spoken(_ say: @escaping Say, _ who: UnsafeMutableRawPointer?) {
    let told = Told(say, who)
    guard #available(macOS 26, *) else { return told(.over, "[]") }
    Task {
        let here = Set(await SpeechTranscriber.installedLocales.map { $0.identifier(.bcp47) })
        let all = await SpeechTranscriber.supportedLocales.map { $0.identifier(.bcp47) }
        told(.over, json(all.map { [$0, here.contains($0)] as [Any] }))
    }
}

/// The languages one can be put into, the same way.
@_cdecl("fv_hear_into") public func into(_ from: UnsafePointer<CChar>, _ say: @escaping Say, _ who: UnsafeMutableRawPointer?) {
    let (told, from) = (Told(say, who), String(cString: from))
    guard #available(macOS 26, *) else { return told(.over, "[]") }
    Task {
        let (all, own) = (LanguageAvailability(), Locale.Language(identifier: from))
        var out: [[Any]] = []
        for language in await all.supportedLanguages {
            let status = await all.status(from: own, to: language)
            if status != .unsupported { out.append([language.minimalIdentifier, status == .installed]) }
        }
        told(.over, json(out))
    }
}

/// Texts put from one language into another, a session kept for as long as the two are the same.
@available(macOS 26, *)
private actor Translator {
    static let own = Translator()
    private var last: (String, String, TranslationSession)?

    func turn(_ texts: [String], from: String, to: String) async throws -> [String]? {
        if last?.0 != from || last?.1 != to {
            let (a, b) = (Locale.Language(identifier: from), Locale.Language(identifier: to))
            guard await LanguageAvailability().status(from: a, to: b) == .installed else { return nil }
            last = (from, to, TranslationSession(installedSource: a, target: b))
        }
        guard let session = last?.2 else { return nil }
        let asked = texts.enumerated().map { TranslationSession.Request(sourceText: $1, clientIdentifier: String($0)) }
        do {
            var out = texts
            for answer in try await session.translations(from: asked) {
                if let n = answer.clientIdentifier.flatMap(Int.init), out.indices.contains(n) { out[n] = answer.targetText }
            }
            return out
        } catch {
            last = nil
            throw error
        }
    }
}

/// Whether this Mac can put words into another language by itself.
@_cdecl("fv_turn_ready") public func turnReady() -> Bool {
    if #available(macOS 26, *) { return true }
    return false
}

/// Texts put into another language: a list of as many, told once, or the word for what is wrong.
@_cdecl("fv_turn") public func turn(_ from: UnsafePointer<CChar>, _ to: UnsafePointer<CChar>, _ texts: UnsafePointer<CChar>, _ say: @escaping Say, _ who: UnsafeMutableRawPointer?) {
    let (told, from, to) = (Told(say, who), String(cString: from), String(cString: to))
    let texts = (try? JSONSerialization.jsonObject(with: Data(String(cString: texts).utf8)) as? [String]) ?? []
    guard #available(macOS 26, *) else { return told(.failed, "\"into\"") }
    Task {
        do {
            if let there = try await Translator.own.turn(texts, from: from, to: to) { told(.over, json(there)) } else { told(.failed, "\"into\"") }
        } catch { told(.failed, "\"translate\"") }
    }
}

/// The language words are in, by its tag, or nothing where it cannot be told. Told before the call is back.
@_cdecl("fv_language_of") public func languageOf(_ words: UnsafePointer<CChar>, _ say: Say, _ who: UnsafeMutableRawPointer?) {
    let own = NLLanguageRecognizer()
    own.processString(String(cString: words))
    withoutActuallyEscaping(say) { Told($0, who)(.over, json([own.dominantLanguage?.rawValue ?? ""])) }
}

/// The microphones there are: `[[id, name]]`. Asking which there are asks the person nothing.
@_cdecl("fv_hear_microphones") public func microphones(_ say: Say, _ who: UnsafeMutableRawPointer?) {
    let all = AVCaptureDevice.DiscoverySession(deviceTypes: [.microphone, .external], mediaType: .audio, position: .unspecified).devices
    Told(say, who)(.over, json(all.map { [$0.uniqueID, $0.localizedName] }))
}

/// Begins to hear, and says what it hears till `fv_hear_end`. `file` is a sound file in place of the microphone.
@_cdecl("fv_hear_begin") public func begin(_ spoken: UnsafePointer<CChar>, _ into: UnsafePointer<CChar>, _ mic: UnsafePointer<CChar>, _ file: UnsafePointer<CChar>, _ say: @escaping Say, _ who: UnsafeMutableRawPointer?) -> UnsafeMutableRawPointer? {
    guard #available(macOS 26, *) else { return nil }
    let hearing = Hearing(Told(say, who))
    hearing.begin(spoken: String(cString: spoken), into: String(cString: into), mic: String(cString: mic), file: String(cString: file))
    return Unmanaged.passRetained(hearing).toOpaque()
}

/// No word is said after this.
@_cdecl("fv_hear_end") public func end(_ hearing: UnsafeMutableRawPointer) {
    guard #available(macOS 26, *) else { return }
    Unmanaged<Hearing>.fromOpaque(hearing).takeRetainedValue().end()
}
