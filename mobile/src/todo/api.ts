import { ApiClient, ServerError } from '../api/client'
import type { PairedServer } from '../servers/store'
import type { Todo, TodoEdit, TodoList } from './model'

const ROOT = '/api/todos'

// A server from before the To do list does not know the address, so its 404 says nothing more.
// A newer one answers 404 too, with a reason, when an item is gone.
async function todos<T>(server: PairedServer, asked: Promise<T>): Promise<T> {
  try {
    return await asked
  } catch (error) {
    if (error instanceof ServerError && error.status === 404 && error.unexplained) {
      throw new ServerError(`Update Yardbell on ${server.machine} to keep a To do list from the phone.`, 404)
    }
    throw error
  }
}

const client = (server: PairedServer, fetchImpl?: typeof fetch) => new ApiClient(server, fetchImpl)

export type NewTodo = { project?: string; title: string; notes: string }

export const readTodos = (server: PairedServer, fetchImpl?: typeof fetch) => todos(server, client(server, fetchImpl).get<TodoList>(ROOT))

export const addTodo = (server: PairedServer, item: NewTodo, fetchImpl?: typeof fetch) =>
  todos(server, client(server, fetchImpl).post<{ item: Todo }>(`${ROOT}/add`, item))

export const editTodo = (server: PairedServer, edit: TodoEdit, fetchImpl?: typeof fetch) =>
  todos(server, client(server, fetchImpl).post<{ item: Todo }>(`${ROOT}/edit`, edit))

// The edit replaces the words in full, so they are read again to keep a change made since the phone last looked.
export async function moveTodo(server: PairedServer, id: number, project: string, fetchImpl?: typeof fetch): Promise<Todo> {
  const now = (await readTodos(server, fetchImpl)).items.find((t) => t.id === id)
  if (!now) throw new Error(`TODO-${id} is not there any more`)
  const { item } = await editTodo(server, { id, title: now.title, notes: now.notes ?? '', project }, fetchImpl)
  return item
}

export const doneTodo = (server: PairedServer, id: number, fetchImpl?: typeof fetch) =>
  todos(server, client(server, fetchImpl).post<{ item: Todo }>(`${ROOT}/done`, { id }))

export const reopenTodo = (server: PairedServer, id: number, fetchImpl?: typeof fetch) =>
  todos(server, client(server, fetchImpl).post<{ item: Todo }>(`${ROOT}/reopen`, { id }))

export const deleteTodo = (server: PairedServer, id: number, fetchImpl?: typeof fetch) =>
  todos(server, client(server, fetchImpl).post<{ deleted: number }>(`${ROOT}/delete`, { id }))
