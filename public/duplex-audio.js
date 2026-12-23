import { Player, bytes64 } from './playout.js'

// Speech pauses are shorter than this. A longer gap ends a stopped reply.
export const HUSH_MS = 700

// Start collecting candidates locally. Never exchange an offer just to find
// out that this webview cannot use WebRTC. The original offer contains no
// newly gathered local addresses.
export async function offerWithRoute(pc, ms = 1100) {
  let finish
  const route = new Promise((resolve) => {
    finish = resolve
  })
  pc.onicecandidate = ({ candidate }) => finish(!!candidate?.candidate)
  const timer = setTimeout(() => finish(false), ms)
  try {
    const offer = await pc.createOffer()
    await pc.setLocalDescription(offer)
    if (/^a=candidate:/m.test(pc.localDescription.sdp)) return offer.sdp
    return (await route) ? offer.sdp : null
  } finally {
    clearTimeout(timer)
    pc.onicecandidate = null
  }
}

// On restricted webviews, WebAudio supplies PCM. A native clock continuously
// sends silence on mute. The webview has no API key or socket permissions.
export class DirectAudio {
  constructor(peer) {
    this.peer = peer
    this.muted = true
    this.player = new Player(peer.context, true)
  }
  input(kind, value) {
    if (this.closed || !this.active) return
    this.peer.send('voice_input', { id: this.peer.id, kind, value }).catch(() => {
      if (!this.closed) this.peer.fail('Gemini audio channel closed')
    })
  }
  hush(now = performance.now()) {
    this.lastPacket = now
    this.player.stop()
    this.quiet = 0
  }
  push(data, now = performance.now()) {
    // Socket streams may omit silence between replies.
    if (this.quiet !== undefined && now - this.lastPacket >= HUSH_MS) this.quiet = undefined
    this.lastPacket = now
    if (this.quiet === undefined) return this.player.push(data)
    const samples = new Int16Array(Uint8Array.from(atob(data), (c) => c.charCodeAt(0)).buffer)
    for (let i = 0; i < samples.length; i++) {
      this.quiet = Math.abs(samples[i]) < 160 ? this.quiet + 1 : 0
      if (this.quiet < 24 * HUSH_MS) continue
      this.quiet = undefined
      const rest = samples.subarray(i + 1)
      if (rest.length) this.player.push(bytes64(rest))
      return
    }
  }
  async start() {
    const { context, media, id, send } = this.peer
    const [, info] = await Promise.all([
      context.audioWorklet.addModule('./input-worklet.js'),
      send('voice_stream', { id }),
    ])
    if (this.closed) return
    if (info?.transport !== 'socket') throw Error('Voice connection unavailable')
    this.source = context.createMediaStreamSource(media)
    this.node = new AudioWorkletNode(context, 'desktop-input', { numberOfOutputs: 0 })
    this.node.port.onmessage = ({ data }) => {
      if (!this.muted && this.active) this.input('duplex_audio', bytes64(data))
    }
    this.source.connect(this.node)
    this.active = true
    this.pulse = setInterval(() => {
      if (this.muted) this.input('duplex_heartbeat', '')
    }, 650)
  }
  setMuted(muted) {
    this.muted = muted
    this.input('duplex_mute', muted ? '1' : '0')
  }
  end() {
    this.closed = true
    this.active = false
    clearInterval(this.pulse)
    if (this.node) {
      this.node.port.onmessage = null
      this.node.disconnect()
    }
    this.source?.disconnect()
    this.player.stop()
  }
}
