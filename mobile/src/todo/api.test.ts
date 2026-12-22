import { describe, expect, it, vi } from 'vitest'
import { addTodo, deleteTodo, doneTodo, editTodo, readTodos } from './api'

const server = { id: 's', address: 'http://hp:4000', token: 't', machine: 'hp', deviceId: '1' }
const answer = (status: number, body: string) => {
  const called = vi.fn(async (_url: string, _init: RequestInit) => new Response(body, { status }))
  return { called, fetched: called as unknown as typeof fetch }
}

describe('todos', () => {
  it('reads the list with its projects', async () => {
    const { called, fetched } = answer(200, '{"items":[],"projects":[],"stopped":false}')
    expect(await readTodos(server, fetched)).toEqual({ items: [], projects: [], stopped: false })
    expect(called.mock.calls[0][0]).toBe('http://hp:4000/api/todos')
  })

  it('adds an item to a project, or to none', async () => {
    const { called, fetched } = answer(200, '{"item":{"id":3}}')
    expect(await addTodo(server, { project: 'hp:/p/app', title: 'Fix it', notes: 'Soon' }, fetched)).toEqual({ item: { id: 3 } })
    const [url, init] = called.mock.calls[0]
    expect(url).toBe('http://hp:4000/api/todos/add')
    expect(init).toMatchObject({ method: 'POST', body: '{"project":"hp:/p/app","title":"Fix it","notes":"Soon"}' })
    await addTodo(server, { title: 'Later', notes: '' }, fetched)
    expect(called.mock.calls[1][1]).toMatchObject({ body: '{"title":"Later","notes":""}' })
  })

  it('moves an item to a project, finishes it and deletes it', async () => {
    const { called, fetched } = answer(200, '{"item":{"id":3}}')
    await editTodo(server, { id: 3, title: 'Fix it', notes: '', project: 'hp:/p/app' }, fetched)
    await doneTodo(server, 3, fetched)
    await deleteTodo(server, 3, fetched)
    expect(called.mock.calls.map(([url, init]) => [url, init.body])).toEqual([
      ['http://hp:4000/api/todos/edit', '{"id":3,"title":"Fix it","notes":"","project":"hp:/p/app"}'],
      ['http://hp:4000/api/todos/done', '{"id":3}'],
      ['http://hp:4000/api/todos/delete', '{"id":3}']
    ])
  })

  it('asks for an update when the server keeps no To do list', async () => {
    await expect(readTodos(server, answer(404, '').fetched)).rejects.toThrow('Update Yardbell on hp to keep a To do list from the phone.')
    await expect(doneTodo(server, 3, answer(404, '').fetched)).rejects.toThrow('Update Yardbell on hp')
  })

  it('keeps what the server says about an item that is gone or refused', async () => {
    await expect(doneTodo(server, 9, answer(404, '{"error":"there is no TODO-9"}').fetched)).rejects.toThrow('there is no TODO-9')
    await expect(addTodo(server, { title: '', notes: '' }, answer(400, '{"error":"A title is 1 to 200 characters."}').fetched)).rejects.toThrow('A title is 1 to 200 characters.')
  })
})
