export interface Status {
  studio?: boolean
  exam_judge?: boolean
  portable?: boolean
  csrf?: string
  data_dir?: string
  student_url?: string
  browser_ready?: boolean
}

export async function loadStatus(teacher: boolean): Promise<Status> {
  const response = await fetch(teacher ? '/admin/api/status' : '/api/status', {
    cache: 'no-store', signal: AbortSignal.timeout(5000)
  })
  if (!response.ok) throw new Error('连接失败')
  return response.json()
}
