export interface ToastLike {
  info: (text: string) => void
  ok: (text: string) => void
  err: (text: string) => void
}
