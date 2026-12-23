import { useLocalSearchParams } from 'expo-router'
import { RouteServer, routeParam } from '@/places/RouteServer'
import { TodoScreen } from '@/todo/TodoScreen'

export default function TodoRoute() {
  const params = useLocalSearchParams<{ server: string }>()
  return <RouteServer id={routeParam(params.server)}>{(server, count) => <TodoScreen server={server} multipleServers={count > 1} />}</RouteServer>
}
