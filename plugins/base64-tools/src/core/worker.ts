import { decodeToBytes, encodeBytes, type EncodeOptions } from './base64'

type WorkerReq =
  | { id: number; op: 'encode'; bytes: Uint8Array; options: EncodeOptions }
  | { id: number; op: 'decode'; input: string }

self.onmessage = (event: MessageEvent<WorkerReq>) => {
  const msg = event.data
  if (msg.op === 'encode') {
    const output = encodeBytes(msg.bytes, msg.options)
    self.postMessage({ id: msg.id, ok: true, output })
    return
  }
  if (msg.op === 'decode') {
    const res = decodeToBytes(msg.input)
    if (res.ok) {
      // 将底层 ArrayBuffer 转移回主线程，避免大文件二次拷贝
      const copy = res.bytes.slice()
      self.postMessage(
        {
          id: msg.id,
          ok: true,
          bytes: copy,
          cleanBase64: res.cleanBase64,
          variant: res.variant,
          hadPadding: res.hadPadding,
          declaredMime: res.declaredMime,
          strippedWrapper: res.strippedWrapper,
          isPem: res.isPem,
        },
        { transfer: [copy.buffer] },
      )
    } else {
      self.postMessage({
        id: msg.id,
        ok: false,
        error: res.error,
        offset: res.offset,
        char: res.char,
      })
    }
  }
}
