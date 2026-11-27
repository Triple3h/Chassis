/**
 * kdbxweb 的 UMD 包装在模块初始化时 require('crypto')（Node 实现）。
 * 浏览器里它只在拿不到 crypto.subtle 时才会用到；WebView 一定有 WebCrypto，
 * 所以这里只需要一个不炸的空模块，让 Vite 不再把内置模块标成外部依赖。
 */
export const webcrypto = globalThis.crypto
export default { webcrypto }
