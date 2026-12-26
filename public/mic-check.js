import { speechAnalyser } from './speech-spectrum.js'

// The test owns its stream. It never creates a Conversation, starts the
// native direct input path or publishes samples to a provider.
export class MicCheck {
  constructor(update, capture = (audio) => navigator.mediaDevices.getUserMedia({ audio }),
    create = () => new AudioContext()) {
    this.update = update
    this.capture = capture
    this.create = create
  }
  stop(message = '', permission = false) {
    const test = this.test
    if (!test) return
    this.test = null
    clearTimeout(test.timeout)
    clearInterval(test.sample)
    test.stream?.getTracks().forEach((track) => track.stop())
    test.meter?.disconnect()
    test.source?.disconnect()
    test.context?.close().catch(() => {})
    this.update({ message, permission, active: false, level: 0 })
  }
  async start(device) {
    if (this.test) return
    const test = (this.test = {})
    this.update({ active: true, message: 'Waiting for microphone access…', level: 0 })
    test.timeout = setTimeout(() => this.stop('No response. Check microphone access and try again.', true), 20000)
    try {
      const stream = await this.capture({
        ...(device ? { deviceId: { exact: device } } : {}),
        channelCount: 1,
        autoGainControl: false,
        noiseSuppression: false,
      })
      if (this.test !== test) {
        stream.getTracks().forEach((track) => track.stop())
        return
      }
      test.stream = stream
      const track = stream.getAudioTracks()[0]
      if (!track || track.readyState === 'ended') return this.stop('Connect a microphone and try again.')
      track.addEventListener('ended', () => {
        if (this.test === test) this.stop('Microphone disconnected. Choose another input.')
      }, { once: true })
      test.context = this.create()
      await test.context.resume()
      if (this.test !== test) return
      test.source = test.context.createMediaStreamSource(stream)
      test.meter = speechAnalyser(test.context, 10)
      test.source.connect(test.meter.node)
      let heard = false,
        peak = 0
      const result = () =>
        heard
          ? 'Sound detected. Microphone test finished.'
          : peak >= 0.008
            ? 'Very quiet input detected. Raise input gain or try Direct input in Voice settings.'
            : 'No sound detected. Check the input volume and mute switch.'
      const read = () => {
        if (this.test !== test) return
        const level = test.meter.level()
        if (level > peak) peak = level
        heard ||= level >= 0.05
        this.update({ active: true, message: heard ? 'Sound detected' : 'Speak into your microphone…', level })
      }
      clearTimeout(test.timeout)
      test.timeout = setTimeout(() => this.stop(result()), 8000)
      test.sample = setInterval(read, 60)
      read()
    } catch (error) {
      if (this.test !== test) return
      const denied = ['NotAllowedError', 'SecurityError'].includes(error.name)
      const missing = ['OverconstrainedError', 'NotFoundError', 'DevicesNotFoundError'].includes(error.name)
      this.stop(denied ? 'Allow microphone access for Hover, then try again.' :
        missing ? 'Microphone unavailable. Choose a different input.' :
          'Could not start the microphone. Check your sound settings.', denied)
    }
  }
}
