import { computeStats } from './textStats'

interface StatsRequest {
  id: number
  text: string
}

self.onmessage = (event: MessageEvent<StatsRequest>) => {
  const { id, text } = event.data
  self.postMessage({ id, stats: computeStats(text) })
}
