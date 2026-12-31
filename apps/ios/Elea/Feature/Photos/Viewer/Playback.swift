import AVFoundation
import Observation

/// Plays one video, or the motion of a Live Photo, for as long as its photo is on the screen.
@Observable
final class Playback {
    enum Phase {
        case loading, ready, failed
    }

    let player: AVPlayer
    private(set) var phase = Phase.loading
    /// Whether it plays, or will as soon as it can.
    private(set) var isPlaying = false
    /// In seconds.
    private(set) var duration: Double = 0
    private(set) var position: Double = 0
    var isMuted: Bool {
        didSet {
            player.isMuted = isMuted
            hear()
        }
    }

    @ObservationIgnored var onEnd: () -> Void = {}
    @ObservationIgnored private var observations: [NSKeyValueObservation] = []
    @ObservationIgnored private var clock: Any?
    @ObservationIgnored private var end: (any NSObjectProtocol)?
    @ObservationIgnored private var hasEnded = false
    @ObservationIgnored private var isSeeking = false
    @ObservationIgnored private var goesOn = false

    init(address: URL, isMuted: Bool) {
        let item = AVPlayerItem(url: address)
        player = AVPlayer(playerItem: item)
        self.isMuted = isMuted
        player.isMuted = isMuted
        observations = [
            item.observe(\.status) { [weak self] _, _ in Task { @MainActor in self?.look() } },
            player.observe(\.timeControlStatus) { [weak self] _, _ in Task { @MainActor in self?.look() } },
        ]
        let step = CMTime(value: 1, timescale: 20)
        clock = player.addPeriodicTimeObserver(forInterval: step, queue: .main) { [weak self] time in
            MainActor.assumeIsolated { self?.reached(time.seconds) }
        }
        let name = AVPlayerItem.didPlayToEndTimeNotification
        end = NotificationCenter.default.addObserver(forName: name, object: item, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.ended() }
        }
    }

    isolated deinit {
        if let clock { player.removeTimeObserver(clock) }
        if let end { NotificationCenter.default.removeObserver(end) }
    }

    /// Goes on, from the start if it is at its end.
    func play() {
        hear()
        if hasEnded { seek(to: 0) }
        player.play()
    }

    func pause() { player.pause() }

    /// For good; what another app played before may go on.
    func stop() {
        player.pause()
        if !isMuted { try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation) }
    }

    /// Stands still while a finger looks for a place, and then goes on if it did before.
    func scrub(_ isScrubbing: Bool) {
        if isScrubbing {
            goesOn = isPlaying
            pause()
        } else if goesOn {
            player.play()
        }
    }

    /// Shows the video at `position`. While a finger moves on, only the latest place counts.
    func seek(to position: Double) {
        self.position = position
        hasEnded = false
        guard !isSeeking else { return }
        isSeeking = true
        let tolerance = CMTime(value: 1, timescale: 30)
        let time = CMTime(seconds: position, preferredTimescale: 600)
        player.seek(to: time, toleranceBefore: tolerance, toleranceAfter: tolerance) { [weak self] _ in
            Task { @MainActor in self?.sought(position) }
        }
    }

    private func sought(_ reached: Double) {
        isSeeking = false
        if abs(position - reached) > 0.01 { seek(to: position) }
    }

    private func reached(_ seconds: Double) {
        if !isSeeking, seconds.isFinite { position = seconds }
    }

    private func ended() {
        hasEnded = true
        onEnd()
    }

    private func look() {
        isPlaying = player.timeControlStatus != .paused
        switch player.currentItem?.status {
        case .readyToPlay:
            phase = .ready
            if let length = player.currentItem?.duration.seconds, length.isFinite { duration = length }
        case .failed: phase = .failed
        default: break
        }
    }

    /// Who turns the sound on wants to hear it whatever the switch at the side says; without it, other apps play on.
    private func hear() {
        try? AVAudioSession.sharedInstance().setCategory(isMuted ? .ambient : .playback, mode: isMuted ? .default : .moviePlayback)
    }
}
