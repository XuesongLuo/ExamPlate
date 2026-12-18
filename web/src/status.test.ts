import { afterEach, expect, it, vi } from 'vitest'
import { loadStatus } from './status'

afterEach(() => { vi.unstubAllGlobals() })

it.each([[true, '/admin/api/status'], [false, '/api/status']] as const)(
  '选择对应入口 %s', async (teacher, path) => {
    const request = vi.fn().mockResolvedValue(Response.json({}))
    vi.stubGlobal('fetch', request)
    await loadStatus(teacher)
    expect(request).toHaveBeenCalledWith(path, expect.anything())
  }
)
it('服务异常时不显示就绪', async () => {
  vi.stubGlobal('fetch', async () => new Response('', { status: 503 }))
  await expect(loadStatus(false)).rejects.toThrow()
})
