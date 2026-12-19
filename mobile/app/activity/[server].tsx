import { useLocalSearchParams } from 'expo-router'
import { ActivityScreen } from '@/activity/ActivityScreen'
import { RouteServer, routeParam } from '@/places/RouteServer'

export default function ActivityRoute() {
  const params = useLocalSearchParams<{ server: string }>()
  return <RouteServer id={routeParam(params.server)}>{(server, count) => <ActivityScreen server={server} multipleServers={count > 1} />}</RouteServer>
}
