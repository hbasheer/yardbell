/* eslint-disable @typescript-eslint/no-explicit-any */
// A connection can break after the 200, and half an answer must not pass for an empty one.
export async function readReply(res: Response): Promise<any> {
  if (!res.ok) return res.json().catch(() => ({}))
  try {
    const text = await res.text()
    return text ? JSON.parse(text) : {}
  } catch {
    throw new Error('The connection broke before the whole answer arrived')
  }
}
